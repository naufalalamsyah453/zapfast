//! The camera over the whole window, to take a photo for the open chat. The
//! photo is staged as a pasted picture is, and the cropper opens on it.

use std::time::Instant;

use egui::{Align, Align2, Color32, Layout, Rect, Sense, Vec2, pos2, vec2};

use super::call::{PICKER_HEIGHT, Picker};
use crate::app::App;
use crate::model::Action;
use crate::theme::{self, Icon};

/// Room left around everything, in points, as the cropper leaves.
pub(crate) const MARGIN: f32 = 28.0;
/// The round button that takes the photo. The row above the picture, with
/// the close button, is as tall, so the picture sits centred between them.
pub(crate) const SHUTTER: f32 = 56.0;
/// Between the picture and the rows above and below it.
pub(crate) const GAP: f32 = 12.0;
/// The widest a choice above the picture grows, and the space between two.
const CHOICE: f32 = 200.0;
const CHOICE_GAP: f32 = 16.0;
/// The countdowns offered, in seconds.
const COUNTDOWNS: [u8; 3] = [3, 5, 10];

/// The viewfinder's layer.
pub(crate) fn area_id() -> egui::Id {
    egui::Id::unique("camera-viewfinder")
}

/// Where the viewfinder puts the picture of `size` in a window of `screen`:
/// as large as fits between the two rows, centred.
pub(crate) fn picture_rect(screen: Rect, size: Vec2) -> Rect {
    let room = screen.shrink(MARGIN);
    let inner = Rect::from_min_max(
        pos2(room.min.x, room.min.y + SHUTTER + GAP),
        pos2(room.max.x, room.max.y - SHUTTER - GAP),
    );
    super::call::fit_inside(inner, size)
}

/// Draws the camera over the whole window while it is open.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(camera) = &app.camera else {
        // The last frame's texture goes with the camera.
        app.camera_texture = None;
        return;
    };
    let error = camera.error();
    let frame = camera.preview();
    let cameras = camera.cameras();
    let left = camera.seconds_left(Instant::now());
    let chosen = app.settings.photo_camera.clone();
    let countdown = app.settings.photo_countdown;
    let palette = app.palette;
    let locale = app.locale;
    let screen = ctx.content_rect();
    // It covers the window, so the pointer and Tab meet only the viewfinder.
    ctx.memory_mut(|memory| {
        memory.set_modal_layer(egui::LayerId::new(egui::Order::Foreground, area_id()));
    });
    egui::Area::new(area_id())
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
            ui.painter().rect_filled(rect, 0.0, palette.window);
            let room = rect.shrink(MARGIN);
            let top = Rect::from_min_size(room.min, vec2(room.width(), SHUTTER));
            let bottom = Rect::from_min_size(
                pos2(room.min.x, room.max.y - SHUTTER),
                vec2(room.width(), SHUTTER),
            );
            let note = |ui: &egui::Ui, text: &str| {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    text,
                    theme::regular(15.0),
                    palette.secondary,
                );
            };
            let texture = frame.as_ref().map(|frame| {
                let id = super::call::call_texture(
                    ui,
                    &mut app.camera_texture,
                    "camera-viewfinder",
                    frame,
                );
                (id, frame.resolution())
            });
            match (&texture, &error) {
                (_, Some(_)) => note(
                    ui,
                    &crate::i18n::gettext(locale, "The camera could not open"),
                ),
                (Some((texture, [width, height])), None) => {
                    let picture = picture_rect(rect, vec2(*width as f32, *height as f32));
                    ui.painter().image(
                        *texture,
                        picture,
                        // Mirrored, as a mirror shows you, and the photo
                        // is taken as shown.
                        Rect::from_min_max(pos2(1.0, 0.0), pos2(0.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                (None, None) => note(ui, &crate::i18n::gettext(locale, "Opening the camera…")),
            }
            if let Some(left) = left
                && error.is_none()
            {
                ui.painter()
                    .circle_filled(rect.center(), 64.0, Color32::from_black_alpha(150));
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    left.to_string(),
                    theme::medium(72.0),
                    Color32::WHITE,
                );
                // The number changes without a new frame from the camera.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
            let mut actions = Vec::new();
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(top)
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| {
                    if theme::icon_button(
                        ui,
                        Icon::X,
                        18.0,
                        palette.secondary,
                        palette.text,
                        &crate::i18n::gettext(locale, "Close (Esc)"),
                    )
                    .clicked()
                    {
                        app.actions.push(Action::CloseCamera);
                    }
                },
            );
            // The camera and the countdown sit in the top row, left of the
            // close button.
            let width = ((room.width() - SHUTTER - 2.0 * CHOICE_GAP) / 2.0).clamp(0.0, CHOICE);
            let choices = Rect::from_center_size(
                pos2(room.min.x + width + CHOICE_GAP / 2.0, top.center().y),
                vec2(2.0 * width + CHOICE_GAP, PICKER_HEIGHT),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(choices)
                    .layout(egui::Layout::left_to_right(egui::Align::Min)),
                |ui| {
                    // In the light theme a box in the usual fill would vanish
                    // into the window behind it.
                    ui.visuals_mut().widgets.inactive.weak_bg_fill = palette.surface_active;
                    Picker {
                        salt: "viewfinder-camera",
                        icon: Icon::Video,
                        title: &crate::i18n::gettext(locale, "Camera"),
                        default_label: &crate::i18n::gettext(locale, "First camera"),
                        current: chosen.as_deref(),
                        devices: &cameras,
                        palette: &palette,
                        width,
                    }
                    .show(ui, &mut actions, Action::SetPhotoCamera);
                    ui.add_space(CHOICE_GAP - ui.spacing().item_spacing.x);
                    let seconds = COUNTDOWNS.map(|seconds| {
                        let label = crate::i18n::gettext(locale, "{seconds} s")
                            .replace("{seconds}", &seconds.to_string());
                        (seconds.to_string(), label)
                    });
                    let current = (countdown > 0).then(|| countdown.to_string());
                    Picker {
                        salt: "viewfinder-countdown",
                        icon: Icon::Clock,
                        title: &crate::i18n::gettext(locale, "Countdown"),
                        default_label: &crate::i18n::gettext(locale, "Off"),
                        current: current.as_deref(),
                        devices: &seconds,
                        palette: &palette,
                        width,
                    }
                    .show(ui, &mut actions, |seconds| {
                        Action::SetPhotoCountdown(
                            seconds
                                .and_then(|seconds| seconds.parse().ok())
                                .unwrap_or(0),
                        )
                    });
                },
            );
            app.actions.extend(actions);
            let ready = texture.is_some() && error.is_none();
            let shutter = Rect::from_center_size(bottom.center(), Vec2::splat(SHUTTER));
            let taken = ui
                .scope_builder(egui::UiBuilder::new().max_rect(shutter), |ui| {
                    ui.add_enabled_ui(ready, |ui| {
                        let (icon, name) = if left.is_some() {
                            (
                                Icon::X,
                                crate::i18n::gettext(locale, "Cancel countdown (Esc)"),
                            )
                        } else {
                            (
                                Icon::Camera,
                                crate::i18n::gettext(locale, "Take photo (Enter)"),
                            )
                        };
                        theme::circle_button(
                            ui,
                            icon,
                            SHUTTER,
                            palette.accent,
                            palette.accent_hover,
                            palette.on_accent,
                            &name,
                        )
                    })
                    .inner
                })
                .inner;
            if taken.clicked() {
                app.actions.push(Action::TakePhoto);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picture keeps the window's margin on its sides and sits as far
    /// from the top as from the bottom.
    #[test]
    fn the_picture_is_centred_between_equal_margins() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 780.0));
        let square = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 1200.0));
        let wide = picture_rect(square, vec2(1920.0, 1080.0));
        assert!((wide.min.x - MARGIN).abs() < 0.5);
        assert!((square.max.x - wide.max.x - MARGIN).abs() < 0.5);
        let tall = picture_rect(screen, vec2(1080.0, 1920.0));
        let above = tall.min.y;
        let below = screen.max.y - tall.max.y;
        assert!((above - below).abs() < 0.5);
        assert!((above - (MARGIN + SHUTTER + GAP)).abs() < 0.5);
        assert!((tall.center().x - screen.center().x).abs() < 0.5);
    }
}
