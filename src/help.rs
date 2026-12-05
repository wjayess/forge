//! The ? beside every field (Jacob's rule): a field's explanation lives in one place, a small
//! ? after its name, opened by a click (a click anywhere else or Esc closes it). Fields carry no
//! hover text and no explaining text beside their boxes; what stays beside a box is its value
//! (the picked id's name, "none", units, Unusual / Suggest, warnings).

use bevy_egui::egui;

/// The ?'s size (a circle with a ? in it).
const SIZE: f32 = 14.0;

/// How wide an opened explanation gets before it wraps.
const WIDTH: f32 = 340.0;

/// A small ? that opens `text` on a click. Nothing is drawn for an empty `text`.
pub fn mark(ui: &mut egui::Ui, text: &str) {
    if text.is_empty() {
        return;
    }
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(SIZE, SIZE), egui::Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        let color = if open || resp.hovered() {
            v.strong_text_color()
        } else {
            v.weak_text_color()
        };
        let c = rect.center();
        ui.painter().circle_stroke(c, SIZE / 2.0 - 1.0, egui::Stroke::new(1.0_f32, color));
        ui.painter().text(
            c + egui::vec2(0.0, 0.5),
            egui::Align2::CENTER_CENTER,
            "?",
            egui::FontId::proportional(10.0),
            color,
        );
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    egui::Popup::from_toggle_button_response(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_max_width(WIDTH);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            ui.label(text);
        });
}

/// A field's name with its ? after it.
pub fn label(ui: &mut egui::Ui, name: &str, text: &str) -> egui::Response {
    ui.horizontal(|ui| {
        let r = ui.label(name);
        mark(ui, text);
        r
    })
    .inner
}

/// A field's name (weak, as list box and table headings are) with its ? after it.
pub fn heading(ui: &mut egui::Ui, name: &str, text: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(name).weak());
        mark(ui, text);
    });
}

/// A table's column heading (strong, as the list editor's tables have them) with its ? after it.
pub fn strong(ui: &mut egui::Ui, name: &str, text: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(name).strong());
        mark(ui, text);
    });
}

/// A section title (large, strong) with its ? after it.
pub fn title(ui: &mut egui::Ui, name: &str, text: &str) {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(name).strong().size(15.0));
        mark(ui, text);
    });
    ui.add_space(2.0);
}
