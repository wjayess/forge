//! The editors' loading cover (Jacob's rule; not the world's loading screen, `loading.rs`):
//! while an editor waits on the database (reading a record, re-reading after an undo, saving),
//! a see-through black layer lies over its content with a bar sweeping back and forth (one
//! query each: there's no progress to show). Nothing under it takes clicks or typing; the
//! window's ✕ and Esc still work. Drawn only past 0.15 s, so quick reads don't flicker, but
//! input is held from the first frame.

use bevy_egui::egui;

/// Show it over `rect` (drawn after the content) while `what` says what's going on.
pub fn cover(ui: &mut egui::Ui, salt: &str, rect: egui::Rect, what: Option<&str>) {
    let id = egui::Id::new(("forge_edit_cover", salt));
    let Some(what) = what else {
        ui.data_mut(|d| d.remove::<f64>(id));
        return;
    };
    let now = ui.input(|i| i.time);
    let since = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    // Registered after the content: on top, so it takes every click, drag and hover there.
    ui.interact(rect, id.with("block"), egui::Sense::click_and_drag());
    // A box being typed in lets go.
    let ctx = ui.ctx().clone();
    if let Some(f) = ctx.memory(|m| m.focused()) {
        if ctx.read_response(f).is_some_and(|r| rect.intersects(r.rect)) {
            ctx.memory_mut(|m| m.surrender_focus(f));
        }
    }
    ctx.request_repaint();
    let t = now - since;
    if t < 0.15 {
        return;
    }
    // Fades in over a fifth of a second.
    let fade = ((t - 0.15) / 0.2).clamp(0.0, 1.0) as f32;
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, egui::Color32::from_black_alpha((160.0 * fade) as u8));
    let w = (rect.width() * 0.4).clamp(160.0, 320.0);
    let bar = egui::Rect::from_center_size(rect.center(), egui::vec2(w, 8.0));
    p.rect_filled(bar, 4.0, egui::Color32::from_white_alpha((40.0 * fade) as u8));
    // A block going back and forth, easing at the ends.
    let k = (t * 0.9) % 2.0;
    let k = (if k > 1.0 { 2.0 - k } else { k }) as f32;
    let k = k * k * (3.0 - 2.0 * k);
    let seg = w * 0.3;
    let block = egui::Rect::from_min_size(
        egui::pos2(bar.left() + (w - seg) * k, bar.top()),
        egui::vec2(seg, bar.height()),
    );
    p.rect_filled(block, 4.0, ui.visuals().selection.bg_fill.gamma_multiply(fade));
    p.text(
        bar.center_top() - egui::vec2(0.0, 10.0),
        egui::Align2::CENTER_BOTTOM,
        what,
        egui::FontId::proportional(15.0),
        egui::Color32::WHITE.gamma_multiply(fade),
    );
}
