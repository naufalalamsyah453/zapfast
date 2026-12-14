//! Quick chat: a strip of the call's chat that slides out below the call's
//! own window, once the chat window has gone and the call is all that is left.
//!
//! It extends the window downwards instead of covering the picture: the
//! window grows by the strip's height and the call keeps the size it had, so
//! the strip is as wide as the call is, and its height, changed by the handle
//! at its foot, never touches the call's. It writes in the chat's one
//! composer, so emoji, stickers and GIFs, drafts and sending work as they do
//! in the chat window.

use egui::{Align, CornerRadius, Layout, Margin, Rect, Sense, Stroke, UiBuilder, vec2};

use crate::app::{App, WindowKind};
use crate::i18n::gettext;
use crate::model::{Action, Message, PickerTab};
use crate::theme::{self, Icon};

/// The least the strip is made, and the height it first opens at.
pub(crate) const MIN_HEIGHT: f32 = 120.0;
pub(crate) const FIRST_HEIGHT: f32 = 190.0;
/// How many of the last messages it shows, ours and theirs together.
pub(crate) const MESSAGES: usize = 4;
/// How long it takes to slide open or shut, in seconds.
const SLIDE: f32 = 0.2;
/// The strip along its bottom edge that is dragged to change its height.
const GRIP: f32 = 10.0;
/// The height of the line the message is written on.
const FIELD: f32 = 34.0;
/// The most the strip is made.
pub(crate) const MAX_HEIGHT: f32 = 420.0;
/// How far from the window's bottom edge the handle sits, clear of the edge
/// that resizes the window itself.
const EDGE: f32 = 6.0;

/// Whether the call's window offers quick chat: only the call's own window
/// does, and only for a chat that can open here (not a call link, not a
/// locked chat, not behind the app lock).
pub(crate) fn available(app: &App) -> bool {
    app.window_kind == WindowKind::Call
        && !app.app_lock.is_locked()
        && app.call.as_ref().is_some_and(|call| {
            app.chat(&call.chat)
                .is_some_and(|chat| !chat.locked || app.locked_folder_open())
        })
}

/// The last messages of the call's chat, oldest first.
pub(crate) fn recent<'a>(app: &'a App, chat: &str) -> &'a [Message] {
    let messages = app
        .conversations
        .get(chat)
        .map_or(&[][..], |conversation| &conversation.messages[..]);
    &messages[messages.len().saturating_sub(MESSAGES)..]
}

/// The height the strip is asked for, between its least and most, and not
/// past `room` (what the screen allows below the call).
pub(crate) fn height_in(wanted: f32, room: f32) -> f32 {
    wanted.clamp(MIN_HEIGHT, MAX_HEIGHT.min(room.max(MIN_HEIGHT)))
}

/// How much of the window the strip takes now, sliding towards its height or
/// towards nothing, and the window asked to follow. The call keeps what is
/// left, whatever the strip's height: the window's size is the call's size
/// plus this.
pub(crate) fn extent(ctx: &egui::Context, app: &mut App, window: Rect) -> f32 {
    let usable = available(app);
    if !usable && app.quick_chat_open {
        app.actions.push(Action::ToggleQuickChat);
    }
    // Never taller than the screen has room for beneath the call.
    let monitor = ctx.input(|input| input.viewport().monitor_size.map(|size| size.y));
    let base = app
        .quick_base
        .unwrap_or_else(|| window.height() - app.quick_extent);
    let room = monitor.map_or(MAX_HEIGHT, |height| height * 0.8 - base);
    let target = if app.quick_chat_open && usable {
        height_in(app.quick_chat_height, room)
    } else {
        0.0
    };
    let extent = ctx.animate_value_with_time(egui::Id::unique("quick-chat-slide"), target, SLIDE);
    let moved = (extent - app.quick_extent).abs() > 0.5;
    if moved {
        let base = *app.quick_base.get_or_insert(base);
        let total = vec2(window.width(), base + extent);
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(total));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(
            super::call::PIP_MIN + vec2(0.0, extent),
        ));
        app.quick_extent = extent;
        app.quick_cmd_at = Some(std::time::Instant::now());
        ctx.request_repaint();
    } else if app
        .quick_cmd_at
        .is_none_or(|at| at.elapsed() > std::time::Duration::from_millis(500))
    {
        // At rest: the call is the window less the strip, wherever the reader
        // has dragged the window's edges.
        app.quick_base = Some(window.height() - app.quick_extent);
        app.quick_cmd_at = None;
    } else {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    app.quick_extent
}

/// Draws the strip along the bottom of `window`, in the `extent` the window
/// has been given for it.
pub(crate) fn show(ui: &mut egui::Ui, app: &mut App, window: Rect, extent: f32) {
    if extent < 1.0 || !available(app) {
        return;
    }
    let ctx = ui.ctx().clone();
    let Some(call) = app.call.clone() else {
        return;
    };
    let palette = app.palette;
    let height = height_in(app.quick_chat_height, MAX_HEIGHT);
    let top = window.bottom() - extent;
    // The strip keeps its shape while it slides out: it is uncovered from the
    // top, rather than squeezed.
    let strip = Rect::from_min_size(egui::pos2(window.left(), top), vec2(window.width(), height));
    let clip = Rect::from_min_max(egui::pos2(window.left(), top), window.max);
    let painter = ui.painter().with_clip_rect(clip);
    painter.rect_filled(clip, 0.0, palette.surface);
    painter.line_segment(
        [clip.left_top(), clip.right_top()],
        Stroke::new(1.0, palette.outline),
    );
    // A click on the strip is not the window's.
    ui.interact(
        clip,
        egui::Id::unique("quick-chat-body"),
        Sense::click_and_drag(),
    );
    let inner = Rect::from_min_max(
        strip.min + vec2(10.0, 8.0),
        egui::pos2(
            strip.right() - 10.0,
            strip.top() + extent.max(height) - EDGE - GRIP - 4.0,
        ),
    );
    let field_top = inner.bottom() - FIELD;
    let list = Rect::from_min_max(inner.min, egui::pos2(inner.right(), field_top - 6.0));
    let line = Rect::from_min_max(
        egui::pos2(inner.left(), field_top),
        egui::pos2(inner.right(), field_top + FIELD),
    );
    let mut sent = None;
    ui.scope_builder(UiBuilder::new().max_rect(strip), |ui| {
        ui.set_clip_rect(clip.intersect(ui.clip_rect()));
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            let recent = recent(app, &call.chat).to_vec();
            messages(ui, app, &recent, list.width());
        });
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(line)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| sent = field(ui, app, &call.chat, line.width()),
        );
    });
    if let Some(action) = sent {
        app.actions.push(action);
    }
    // The handle at the foot changes the strip's height, and only its: the
    // window grows with it and the call above keeps its size.
    let grip = Rect::from_min_max(
        egui::pos2(window.left(), window.bottom() - EDGE - GRIP - 4.0),
        egui::pos2(window.right(), window.bottom() - EDGE),
    );
    if (extent - height).abs() < 1.0 {
        let response = ui.interact(grip, egui::Id::unique("quick-chat-grip"), Sense::drag());
        if response.hovered() || response.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if response.dragged() {
            // The pointer is measured in the window, which moves with the
            // strip's foot, so the delta is the change.
            app.quick_chat_height = height_in(height + response.drag_delta().y, MAX_HEIGHT);
        }
    }
    let handle = Rect::from_center_size(
        egui::pos2(window.center().x, window.bottom() - EDGE - GRIP / 2.0 - 2.0),
        vec2(36.0, 4.0),
    );
    painter.rect_filled(handle, CornerRadius::same(2), palette.secondary);
    // The picker draws over the window, and stands in front of the strip.
    crate::ui::picker::show(app, &ctx);
}

/// The last messages, the newest at the bottom, ours to the right.
fn messages(ui: &mut egui::Ui, app: &App, recent: &[Message], width: f32) {
    let palette = app.palette;
    let locale = app.locale;
    egui::ScrollArea::vertical()
        .id_salt("quick-chat-messages")
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if recent.is_empty() {
                let empty = gettext(locale, "No messages yet");
                theme::text(
                    ui,
                    empty.into_owned(),
                    theme::regular(12.0),
                    palette.secondary,
                );
            }
            for message in recent {
                let layout = Layout::top_down(if message.from_me {
                    Align::Max
                } else {
                    Align::Min
                });
                ui.with_layout(layout, |ui| {
                    let fill = if message.from_me {
                        palette.bubble_out
                    } else {
                        palette.surface_active
                    };
                    egui::Frame::new()
                        .fill(fill)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.set_max_width((width * 0.85).max(60.0));
                            let text = message.summary_in(locale);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(text)
                                        .font(theme::regular(13.0))
                                        .color(palette.text),
                                )
                                .wrap(),
                            );
                        });
                });
            }
        });
}

/// The line the message is written on: emoji and stickers, the text, send.
/// Returns what to send when the reader sends it.
fn field(ui: &mut egui::Ui, app: &mut App, chat: &str, width: f32) -> Option<Action> {
    let palette = app.palette;
    let locale = app.locale;
    let mut send = None;
    let id = crate::ui::conversation::composer_id();
    egui::Frame::new()
        .fill(palette.surface_active)
        .corner_radius(CornerRadius::same((FIELD / 2.0) as u8))
        .inner_margin(Margin::symmetric(4, 0))
        .show(ui, |ui| {
            ui.set_width(width - 8.0);
            ui.set_height(FIELD);
            ui.spacing_mut().item_spacing.x = 2.0;
            let smile = theme::icon_button(
                ui,
                Icon::Smile,
                20.0,
                palette.secondary,
                palette.text,
                &gettext(locale, "Emoji, GIFs and stickers"),
            );
            if smile.clicked() {
                app.picker_anchor = Some(smile.rect);
                app.actions.push(Action::TogglePicker(PickerTab::Emoji));
            }
            let ready = !app.composer.trim().is_empty();
            let edge = 20.0 + theme::ICON_BUTTON_PAD;
            let room = (ui.available_width() - edge - 4.0).max(40.0);
            let edit = ui.add(
                egui::TextEdit::singleline(&mut app.composer)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .desired_width(room)
                    .font(theme::regular(14.0))
                    .hint_text(gettext(locale, "Message").into_owned()),
            );
            if std::mem::take(&mut app.focus_composer) {
                edit.request_focus();
            }
            let enter = edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let (color, hover) = if ready {
                (palette.accent, palette.accent_hover)
            } else {
                (palette.secondary, palette.secondary)
            };
            let button =
                theme::icon_button(ui, Icon::Send, 20.0, color, hover, &gettext(locale, "Send"));
            if (enter || button.clicked()) && ready {
                send = Some(Action::SendText {
                    chat: chat.to_owned(),
                    text: std::mem::take(&mut app.composer),
                    quoting: None,
                });
                edit.request_focus();
            }
        });
    send
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_stays_between_its_least_and_most() {
        assert_eq!(height_in(10.0, 1000.0), MIN_HEIGHT);
        assert_eq!(height_in(190.0, 1000.0), 190.0);
        assert_eq!(height_in(900.0, 1000.0), MAX_HEIGHT);
    }

    #[test]
    fn a_short_screen_limits_the_strip_but_not_below_its_least() {
        assert_eq!(height_in(400.0, 250.0), 250.0);
        assert_eq!(height_in(400.0, 50.0), MIN_HEIGHT);
    }
}
