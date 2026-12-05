//! Bottom quick color palette bar on the drawing canvas.

use egui::{Color32, CornerRadius, Frame, Margin, Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use serde_json::json;

use crate::app::RdrawcraftApp;
use crate::theme::{self, Tokens, size};

/// Height reserved at the bottom of the canvas for the quick color bar.
pub(crate) const COLOR_BAR_HEIGHT: f32 = 24.0;

const SWATCH_PALETTE: [&str; 36] = [
    "#FFFFFF", "#F2F2F2", "#D9D9D9", "#BFBFBF", "#808080", "#404040", "#000000",
    "#FCE4D6", "#F8CBAD", "#F4B084", "#ED7D31", "#C65911", "#833C0C",
    "#FFF2CC", "#FFE699", "#FFD966", "#FFC000", "#BF8F00", "#806000",
    "#E2EFDA", "#C6E0B4", "#A9D08E", "#70AD47", "#548235", "#375623",
    "#D9E1F2", "#B4C6E7", "#8EA9DB", "#4472C4", "#2F5597", "#203764",
    "#EAD1DC", "#D5A6BD", "#C27BA0", "#A64D79", "#741B47",
];

impl RdrawcraftApp {
    /// Renders the quick color swatch strip at the bottom of `bounds`.
    pub(crate) fn paint_color_bar(&mut self, ui: &mut Ui, t: &Tokens, bounds: Rect) {
        if bounds.height() < COLOR_BAR_HEIGHT + 32.0 || bounds.width() < 120.0 {
            return;
        }
        let bar_rect = Rect::from_min_max(
            egui::pos2(bounds.left(), bounds.bottom() - COLOR_BAR_HEIGHT),
            bounds.max,
        );
        let has_sel = !self.ui.edit.selection().is_empty();
        let shift = ui.input(|i| i.modifiers.shift);

        egui::Area::new(ui.scope_id().with("canvas_bottom_color_bar"))
            .order(egui::Order::Foreground)
            .fixed_pos(bar_rect.min)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(bar_rect.size());
                ui.set_max_size(bar_rect.size());
                Frame::new()
                    .fill(t.panel_fill)
                    .stroke(Stroke::new(1.0, t.panel_header_fill))
                    .inner_margin(Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                            // "No Fill" / "No Line" swatch
                            let (no_rect, no_resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                            ui.painter().rect_filled(no_rect, CornerRadius::same(2), Color32::WHITE);
                            ui.painter().rect_stroke(no_rect, CornerRadius::same(2), Stroke::new(1.0, t.panel_header_fill), StrokeKind::Inside);
                            ui.painter().line_segment(
                                [no_rect.left_bottom(), no_rect.right_top()],
                                Stroke::new(1.5, Color32::from_rgb(200, 48, 48)),
                            );
                            let no_tip = if shift { "No Line (Shift+Click / Right-Click)" } else { "No Fill (Left-Click: Fill, Right-Click / Shift+Click: Line)" };
                            let no_resp = no_resp.on_hover_text(no_tip);
                            if (no_resp.clicked() || no_resp.secondary_clicked()) && has_sel {
                                let key = if shift || no_resp.secondary_clicked() { "line" } else { "fill" };
                                let _ = self.execute("format.shape", &json!({ key: "none" }));
                            }

                            ui.add_space(4.0);

                            for hex in SWATCH_PALETTE {
                                if ui.cursor().left() + 18.0 > bar_rect.right() - 116.0 {
                                    break;
                                }
                                let color = parse_hex_color(hex).unwrap_or(Color32::GRAY);
                                let (rect, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                                ui.painter().rect_filled(rect, CornerRadius::same(2), color);
                                let stroke = if resp.hovered() {
                                    Stroke::new(1.5, t.accent)
                                } else {
                                    Stroke::new(0.75, t.panel_header_fill)
                                };
                                ui.painter().rect_stroke(rect, CornerRadius::same(2), stroke, StrokeKind::Inside);
                                let tip = if has_sel {
                                    format!("{hex} (Left-Click: Fill, Right-Click / Shift+Click: Line)")
                                } else {
                                    format!("{hex} (Select a shape to apply)")
                                };
                                let resp = resp.on_hover_text(tip);
                                if (resp.clicked() || resp.secondary_clicked()) && has_sel {
                                    let key = if shift || resp.secondary_clicked() { "line" } else { "fill" };
                                    let _ = self.execute("format.shape", &json!({ key: hex }));
                                }
                            }

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let label = egui::RichText::new("Text -> Diagram").font(theme::font(size::LABEL)).color(t.text);
                                if ui
                                    .add(egui::Button::new(label).min_size(vec2(102.0, 18.0)))
                                    .on_hover_text("Generate diagram from Mermaid or indented outline")
                                    .clicked()
                                {
                                    self.open_text_to_diagram();
                                }
                            });
                        });
                    });
            });
    }
}

fn parse_hex_color(hex: &str) -> Option<Color32> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(h.get(0..2)?, 16).ok()?;
    let g = u8::from_str_radix(h.get(2..4)?, 16).ok()?;
    let b = u8::from_str_radix(h.get(4..6)?, 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}
