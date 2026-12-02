//! Finds the face in the camera's picture, so an upright slice can follow it.
//!
//! Detection is SeetaFace's funnel-structured cascade through `rustface`: pure
//! Rust, on the CPU, and entirely local. It runs on a thread of its own on a
//! small grey copy of every few frames, so the encoder never waits for it, and
//! nothing about where a face was is logged or kept.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};

use super::I420;

/// SeetaFace's frontal face model, as shipped in the `rustface` crate.
const MODEL: &[u8] = include_bytes!("../../assets/models/seeta_fd_frontal_v1.0.bin");

/// The width of the grey picture the detector looks at.
const WORK_WIDTH: usize = 256;
/// Every this many frames one goes to the detector.
const EVERY: u32 = 5;
/// Detections without a face in a row before the slice stops following.
const LOST_AFTER: u32 = 4;
/// A face closer than this to where the slice looks, in picture widths, does not move it.
const DEADBAND: f32 = 0.025;
/// How much of the way to the face the slice goes each frame.
const EASE: f32 = 0.12;

/// A grey picture for the detector.
struct Grey {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

/// Where the detector last found a face: the observation's number in the top
/// 16 bits, then whether there was one, then its centre across and down in
/// 65535ths of the picture.
fn pack(number: u16, face: Option<(f32, f32)>) -> u64 {
    let unit = |value: f32| (value.clamp(0.0, 1.0) * 65535.0) as u64;
    let (x, y) = face.map_or((0, 0), |(x, y)| (unit(x), unit(y)));
    u64::from(number) << 48 | u64::from(face.is_some()) << 40 | x << 16 | y
}

fn unpack(bits: u64) -> (u16, Option<(f32, f32)>) {
    let unit = |value: u64| (value & 0xffff) as f32 / 65535.0;
    let face = (bits >> 40 & 1 == 1).then(|| (unit(bits >> 16), unit(bits)));
    ((bits >> 48) as u16, face)
}

/// Follows one face through a camera's frames.
pub struct Tracker {
    frames: u32,
    send: SyncSender<Grey>,
    found: Arc<AtomicU64>,
    number: u16,
    misses: u32,
    target: Option<(f32, f32)>,
    centre: Option<(f32, f32)>,
}

impl Tracker {
    /// Starts the detector's thread, which ends with the tracker.
    pub fn new() -> Self {
        let (send, receive) = mpsc::sync_channel::<Grey>(1);
        let found = Arc::new(AtomicU64::new(0));
        let shared = Arc::clone(&found);
        let spawned = std::thread::Builder::new()
            .name("face-finder".into())
            .spawn(move || {
                let model = match rustface::read_model(MODEL) {
                    Ok(model) => model,
                    Err(error) => {
                        log::warn!("[CALL] the face model did not load: {error}");
                        return;
                    }
                };
                let mut detector = rustface::create_detector_with_model(model);
                detector.set_min_face_size(30);
                detector.set_score_thresh(2.0);
                detector.set_pyramid_scale_factor(0.8);
                detector.set_slide_window_step(4, 4);
                let mut number = 0u16;
                while let Ok(grey) = receive.recv() {
                    let image = rustface::ImageData::new(
                        &grey.pixels,
                        grey.width as u32,
                        grey.height as u32,
                    );
                    // The biggest face is the one being talked to.
                    let face = detector
                        .detect(&image)
                        .into_iter()
                        .max_by_key(|face| face.bbox().width() * face.bbox().height())
                        .map(|face| {
                            let bounds = face.bbox();
                            (
                                (bounds.x() as f32 + bounds.width() as f32 / 2.0)
                                    / grey.width as f32,
                                (bounds.y() as f32 + bounds.height() as f32 / 2.0)
                                    / grey.height as f32,
                            )
                        });
                    number = number.wrapping_add(1);
                    shared.store(pack(number, face), Ordering::Relaxed);
                }
            });
        if let Err(error) = spawned {
            log::warn!("[CALL] the face finder did not start: {error}");
        }
        Self {
            frames: 0,
            send,
            found,
            number: 0,
            misses: 0,
            target: None,
            centre: None,
        }
    }

    /// Takes one more `picture`, and returns where the slice should be
    /// centred, as fractions of the picture, once a face has been found.
    pub fn centre(&mut self, picture: &I420) -> Option<(f32, f32)> {
        if self.frames.is_multiple_of(EVERY) {
            let grey = shrink(picture);
            // A detector still busy with the last one just skips this one.
            if let Err(TrySendError::Disconnected(_)) = self.send.try_send(grey) {
                self.target = None;
            }
        }
        self.frames = self.frames.wrapping_add(1);
        let (number, face) = unpack(self.found.load(Ordering::Relaxed));
        if number != self.number {
            self.number = number;
            match face {
                Some(face) => {
                    self.misses = 0;
                    self.target = Some(face);
                }
                None => self.misses += 1,
            }
        }
        if self.misses >= LOST_AFTER {
            // Nobody there: stay where the slice was.
            self.target = None;
        }
        self.centre = ease(self.centre, self.target);
        self.centre
    }
}

/// One step of the slice's centre towards the `target`: it jumps to the first
/// face, then eases, and a face that barely moved leaves it still.
fn ease(centre: Option<(f32, f32)>, target: Option<(f32, f32)>) -> Option<(f32, f32)> {
    let (Some(target), Some(centre)) = (target, centre) else {
        return centre.or(target);
    };
    let (dx, dy) = (target.0 - centre.0, target.1 - centre.1);
    if dx.abs() < DEADBAND && dy.abs() < DEADBAND {
        return Some(centre);
    }
    Some((centre.0 + dx * EASE, centre.1 + dy * EASE))
}

/// The picture's brightness at `WORK_WIDTH`, nearest sample.
fn shrink(picture: &I420) -> Grey {
    let width = WORK_WIDTH.min(picture.width);
    let height = (picture.height * width / picture.width).max(1);
    let mut pixels = Vec::with_capacity(width * height);
    for row in 0..height {
        let from = &picture.y[row * picture.height / height * picture.width..][..picture.width];
        pixels.extend((0..width).map(|column| from[column * picture.width / width]));
    }
    Grey {
        width,
        height,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_model_loads() {
        assert!(rustface::read_model(MODEL).is_ok());
    }

    #[test]
    fn a_finding_survives_packing() {
        let (number, face) = unpack(pack(7, Some((0.25, 0.75))));
        let (x, y) = face.expect("a face");
        assert_eq!(number, 7);
        assert!((x - 0.25).abs() < 0.001 && (y - 0.75).abs() < 0.001);
        assert_eq!(unpack(pack(9, None)), (9, None));
    }

    #[test]
    fn the_centre_jumps_to_the_first_face_then_eases() {
        let first = ease(None, Some((0.6, 0.4)));
        assert_eq!(first, Some((0.6, 0.4)));
        let next = ease(first, Some((0.8, 0.4))).expect("a centre");
        assert!(next.0 > 0.6 && next.0 < 0.8, "{next:?}");
    }

    #[test]
    fn a_small_move_or_a_lost_face_leaves_the_centre() {
        let still = ease(Some((0.5, 0.5)), Some((0.51, 0.5)));
        assert_eq!(still, Some((0.5, 0.5)));
        assert_eq!(ease(Some((0.5, 0.5)), None), Some((0.5, 0.5)));
    }

    #[test]
    fn the_detector_gets_a_small_grey_copy() {
        let picture = I420 {
            width: 1280,
            height: 720,
            y: vec![90; 1280 * 720],
            u: vec![128; 640 * 360],
            v: vec![128; 640 * 360],
        };
        let grey = shrink(&picture);
        assert_eq!((grey.width, grey.height), (256, 144));
        assert_eq!(grey.pixels.len(), 256 * 144);
    }
}
