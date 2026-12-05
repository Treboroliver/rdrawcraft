//! Modal dialog for generating diagrams from Mermaid flowchart syntax or indented outlines.

use egui::{Context, Id, TextEdit, vec2};
use serde_json::json;

use crate::app::RdrawcraftApp;
use crate::theme::{self, Tokens, size};

/// State of the Text-to-Diagram modal dialog.
#[derive(Clone, Debug)]
pub struct TextToDiagramDialog {
    pub text: String,
    pub error: Option<String>,
}

impl Default for TextToDiagramDialog {
    fn default() -> Self {
        Self {
            text: "flowchart TD\n  A([Start]) --> B[Process]\n  B --> C{Decision?}\n  C -->|Yes| D([Done])\n  C -->|No| B".to_owned(),
            error: None,
        }
    }
}

impl RdrawcraftApp {
    pub(crate) fn open_text_to_diagram(&mut self) {
        if self.ui.text_to_diagram.is_none() {
            self.ui.text_to_diagram = Some(TextToDiagramDialog::default());
        }
    }

    pub(crate) fn text_to_diagram_dialog(&mut self, ctx: &Context, t: Tokens) {
        let Some(mut dialog) = self.ui.text_to_diagram.take() else { return };
        let mut keep_open = true;
        let mut generate = false;

        let modal = egui::Modal::new(Id::new("text_to_diagram_dialog"))
            .backdrop_color(t.scrim)
            .frame(Self::card_frame(&t))
            .show(ctx, |ui| {
                ui.set_min_width(420.0);
                ui.set_max_width(520.0);
                ui.label(egui::RichText::new("Text to Diagram (Mermaid / Outline)").font(theme::font(size::TAB)).color(t.text));
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Paste a Mermaid flowchart (flowchart TD / graph LR) or an indented list (-, *, #):")
                        .font(theme::font(size::LABEL))
                        .color(t.text_dim),
                );
                ui.add_space(6.0);
                ui.add(
                    TextEdit::multiline(&mut dialog.text)
                        .desired_rows(10)
                        .desired_width(f32::INFINITY)
                        .font(egui::TextStyle::Monospace),
                );
                if let Some(err) = &dialog.error {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(err).font(theme::font(size::LABEL)).color(egui::Color32::from_rgb(200, 50, 50)));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new("Generate").min_size(vec2(84.0, 26.0))).clicked() {
                        generate = true;
                    }
                    if ui.add(egui::Button::new("Cancel").min_size(vec2(72.0, 26.0))).clicked() {
                        keep_open = false;
                    }
                });
            });

        if modal.should_close() {
            keep_open = false;
        }
        if generate {
            match self.execute("diagram.from_text", &json!({ "text": dialog.text })) {
                Ok(_) => {
                    keep_open = false;
                }
                Err(e) => {
                    dialog.error = Some(e.to_string());
                }
            }
        }
        if keep_open {
            self.ui.text_to_diagram = Some(dialog);
        }
    }
}
