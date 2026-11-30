//! The camera over the whole window, to take a photo for the open chat. The
//! photo is staged as a pasted picture is, and the cropper opens on it.

use std::time::Instant;

use egui::{Align2, Color32, Rect, Sense, Vec2, pos2, vec2};

use super::call::{PICKER_HEIGHT, Picker};
use crate::app::App;
use crate::model::Action;
use crate::theme::{self, Icon};

/// Room left around the picture, in points, as the cropper leaves.
const MARGIN: f32 = 28.0;
/// Height of the row holding the close button.
const BAR: f32 = 44.0;
/// The round button that takes the photo.
const SHUTTER: f32 = 56.0;
/// The widest a choice under the picture grows, and the space between two.
const CHOICE: f32 = 200.0;
const CHOICE_GAP: f32 = 16.0;
/// The countdowns offered, in seconds.
const COUNTDOWNS: [u8; 3] = [3, 5, 10];

/// The viewfinder's layer.
pub(crate) fn area_id() -> egui::Id {
    egui::Id::new("camera-viewfinder")
}

/// Draws the camera over the whole window while it is open.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(camera) = &app.camera else {
        // The last frame's texture goes with the camera.
        app.camera_texture = None;
        return;
    };
    let error = camera.error();
    let frame = camera.frame();
    let cameras = camera.cameras();
    let left = camera.seconds_left(Instant::now());
    let chosen = app.settings.photo_camera.clone();
    let countdown = app.settings.photo_countdown;
    let palette = app.palette;
    let locale = app.locale;
    let screen = ctx.content_rect();
    // It covers the window, so the pointer meets only the viewfinder.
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
            let top = Rect::from_min_size(room.min, vec2(room.width(), BAR));
            let shutter = Rect::from_center_size(
                pos2(room.center().x, room.max.y - SHUTTER / 2.0),
                Vec2::splat(SHUTTER),
            );
            let width = ((room.width() - CHOICE_GAP) / 2.0).clamp(0.0, CHOICE);
            let choices = Rect::from_center_size(
                pos2(
                    room.center().x,
                    shutter.min.y - MARGIN / 2.0 - PICKER_HEIGHT / 2.0,
                ),
                vec2(2.0 * width + CHOICE_GAP, PICKER_HEIGHT),
            );
            let inner = Rect::from_min_max(
                pos2(room.min.x, top.max.y),
                pos2(room.max.x, choices.min.y - MARGIN / 4.0),
            );
            let note = |ui: &egui::Ui, text: &str| {
                ui.painter().text(
                    inner.center(),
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
                (id, frame.size)
            });
            match (&texture, &error) {
                (_, Some(_)) => note(
                    ui,
                    &crate::i18n::gettext(locale, "The camera could not open"),
                ),
                (Some((texture, [width, height])), None) => {
                    ui.painter().image(
                        *texture,
                        super::call::fit_inside(inner, vec2(*width as f32, *height as f32)),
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
                    .circle_filled(inner.center(), 64.0, Color32::from_black_alpha(150));
                ui.painter().text(
                    inner.center(),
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
            let close = Rect::from_min_size(pos2(top.max.x - BAR, top.min.y), Vec2::splat(BAR));
            let closed = ui
                .scope_builder(egui::UiBuilder::new().max_rect(close), |ui| {
                    theme::icon_button(
                        ui,
                        Icon::X,
                        18.0,
                        palette.secondary,
                        palette.text,
                        &crate::i18n::gettext(locale, "Close (Esc)"),
                    )
                })
                .inner;
            if closed.clicked() {
                app.actions.push(Action::CloseCamera);
            }
            let ready = texture.is_some() && error.is_none();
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
