//! Floating mini-toolbar above the selected shape(s) on the canvas.

use egui::{CornerRadius, Frame, Margin, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::json;

use super::Cx;
use super::scene::Item;
use crate::app::RdrawcraftApp;
use crate::theme::{self, Tokens, size};

const TOOLBAR_GAP: f32 = 22.0;
const EDGE_PAD: f32 = 6.0;

impl RdrawcraftApp {
    /// Draws the floating mini-toolbar above the current selection when idle (not dragging or editing text).
    pub(crate) fn paint_mini_toolbar(&mut self, ui: &mut Ui, t: &Tokens, cx: &Cx) {
        if self.ui.edit.selection().is_empty()
            || self.ui.edit.gesture.is_some()
            || self.ui.edit.text.is_some()
            || self.autoconnect_flyout().is_some()
        {
            return;
        }
        let Some(sel_rect) = self.selection_screen_rect(cx) else { return };
        let area = cx.area.shrink(EDGE_PAD);
        if area.width() < 120.0 || area.height() < 60.0 {
            return;
        }

        // Estimate toolbar size and place centered above the selection, or below if too close to top.
        let est_w = 340.0_f32.min(area.width());
        let est_h = 30.0_f32;
        let x = (sel_rect.center().x - est_w * 0.5).clamp(area.left(), (area.right() - est_w).max(area.left()));
        let above_y = sel_rect.top() - TOOLBAR_GAP - est_h;
        let y = if above_y >= area.top() {
            above_y
        } else {
            (sel_rect.bottom() + TOOLBAR_GAP).min((area.bottom() - est_h).max(area.top()))
        };

        let anchor = pos2(x, y);
        egui::Area::new(ui.scope_id().with("selection_mini_toolbar"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .constrain_to(area)
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(t.panel_fill)
                    .stroke(Stroke::new(1.0, t.panel_header_fill))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                            if mini_btn(ui, t, "B", "Bold") {
                                let _ = self.execute("format.toggle", &json!({ "what": "bold" }));
                            }
                            if mini_btn(ui, t, "I", "Italic") {
                                let _ = self.execute("format.toggle", &json!({ "what": "italic" }));
                            }
                            if mini_btn(ui, t, "U", "Underline") {
                                let _ = self.execute("format.toggle", &json!({ "what": "underline" }));
                            }
                            ui.separator();
                            if mini_btn(ui, t, "L", "Align Left") {
                                let _ = self.execute("format.text", &json!({ "align": "left" }));
                            }
                            if mini_btn(ui, t, "C", "Center") {
                                let _ = self.execute("format.text", &json!({ "align": "center" }));
                            }
                            if mini_btn(ui, t, "R", "Align Right") {
                                let _ = self.execute("format.text", &json!({ "align": "right" }));
                            }
                            ui.separator();
                            if mini_btn(ui, t, "Brush", "Format Painter") {
                                let _ = self.execute("format.painter", &json!({}));
                            }
                            if mini_btn(ui, t, "Fill", "Fill Color") {
                                let _ = self.execute("window.colorsDialog", &json!({ "target": "fill" }));
                            }
                            if mini_btn(ui, t, "Line", "Line Color") {
                                let _ = self.execute("window.colorsDialog", &json!({ "target": "line" }));
                            }
                            ui.separator();
                            if mini_btn(ui, t, "Front", "Bring to Front") {
                                let _ = self.execute("arrange.order", &json!({ "to": "front" }));
                            }
                            if mini_btn(ui, t, "Back", "Send to Back") {
                                let _ = self.execute("arrange.order", &json!({ "to": "back" }));
                            }
                        });
                    });
            });
    }

    fn selection_screen_rect(&self, cx: &Cx) -> Option<Rect> {
        let scene = self.ui.edit.scene.as_ref().filter(|s| s.page == cx.page)?;
        let mut rect = Rect::NOTHING;
        let ids: Vec<u32> = self.ui.edit.selection().to_vec();
        for id in ids {
            if let Some(item) = scene.get(id) {
                rect = rect.union(item_screen_box(item, cx));
            }
        }
        (rect != Rect::NOTHING).then_some(rect)
    }
}

fn mini_btn(ui: &mut Ui, t: &Tokens, label: &str, tip: &str) -> bool {
    let text = egui::RichText::new(label).font(theme::font(size::LABEL)).color(t.text);
    let resp = ui.add(egui::Button::new(text).min_size(vec2(22.0, 22.0)).sense(Sense::click()));
    resp.on_hover_text(tip).clicked()
}

fn item_screen_box(item: &Item, cx: &Cx) -> Rect {
    let ((x0, y0), (x1, y1)) = item.bounds;
    let a: Pos2 = cx.view.to_screen(cx.area, (x0, y1));
    let b: Pos2 = cx.view.to_screen(cx.area, (x1, y0));
    Rect::from_two_pos(a, b)
}
