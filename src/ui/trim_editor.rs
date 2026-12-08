//! "Editar início e fim": waveform with two draggable markers.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke};

use super::{accent_button, theme};
use crate::config::Trim;

/// Number of waveform columns drawn.
pub const WAVE_BUCKETS: usize = 320;
const WAVE_HEIGHT: f32 = 150.0;
const EDITOR_WIDTH: f32 = 600.0;
const HANDLE_GRAB: f32 = 14.0;

#[derive(Clone, Copy, PartialEq)]
enum Marker {
    Start,
    End,
}

pub struct TrimEditor {
    pub id: u64,
    name: String,
    /// (start, end) in seconds being edited.
    start: f32,
    end: f32,
    total: f32,
    peaks: Vec<f32>,
    dragging: Option<Marker>,
}

pub enum TrimOutcome {
    Open,
    Preview(Trim),
    Stop,
    Save(Trim),
    Cancel,
}

impl TrimEditor {
    pub fn new(id: u64, name: String, trim: Trim, peaks: Vec<f32>, total: f32) -> Self {
        let (start, end) = trim.bounds(total);
        Self { id, name, start, end, total, peaks, dragging: None }
    }

    fn trim(&self) -> Trim {
        // Ending (almost) at the file's end is stored as "until the end".
        let end = (self.end < self.total - 0.005).then_some(self.end);
        Trim { start: self.start.max(0.0), end }
    }

    fn set(&mut self, marker: Marker, secs: f32) {
        match marker {
            Marker::Start => self.start = secs.min(self.end - Trim::MIN_LENGTH).max(0.0),
            Marker::End => self.end = secs.max(self.start + Trim::MIN_LENGTH).min(self.total),
        }
    }
}

pub fn show(ctx: &egui::Context, ed: &mut TrimEditor, progress: Option<f32>) -> TrimOutcome {
    let mut outcome = TrimOutcome::Open;
    let resp = theme::modal("trim").show(ctx, |ui| {
        ui.set_width(EDITOR_WIDTH);
        ui.label(RichText::new("EDITAR INÍCIO E FIM").font(theme::bold(11.5)).color(theme::MUTED));
        ui.add(egui::Label::new(RichText::new(&ed.name).font(theme::bold(18.0))).truncate());
        ui.add_space(14.0);
        waveform(ui, ed, progress);
        ui.add_space(14.0);
        time_fields(ui, ed);
        ui.add_space(18.0);
        outcome = buttons(ui, ed, progress.is_some());
    });
    if resp.should_close() && matches!(outcome, TrimOutcome::Open) {
        outcome = TrimOutcome::Cancel;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Space)) && matches!(outcome, TrimOutcome::Open) {
        outcome = if progress.is_some() { TrimOutcome::Stop } else { TrimOutcome::Preview(ed.trim()) };
    }
    outcome
}

fn waveform(ui: &mut egui::Ui, ed: &mut TrimEditor, progress: Option<f32>) {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), WAVE_HEIGHT), Sense::click_and_drag());
    let total = ed.total.max(Trim::MIN_LENGTH);
    let to_x = |secs: f32| rect.left() + secs / total * rect.width();
    let to_secs = |x: f32| ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) * total;

    // Interaction: drag the nearest marker, or click to move it there.
    if let Some(pos) = resp.interact_pointer_pos() {
        let nearest = if (pos.x - to_x(ed.start)).abs() <= (pos.x - to_x(ed.end)).abs() {
            Marker::Start
        } else {
            Marker::End
        };
        if resp.drag_started() || resp.clicked() {
            ed.dragging = Some(nearest);
        }
        if let Some(marker) = ed.dragging {
            ed.set(marker, to_secs(pos.x));
        }
    }
    if resp.drag_stopped() || resp.clicked() {
        ed.dragging = None;
    }
    let hover_marker = resp.hover_pos().is_some_and(|p| {
        (p.x - to_x(ed.start)).abs() < HANDLE_GRAB || (p.x - to_x(ed.end)).abs() < HANDLE_GRAB
    });
    if hover_marker || ed.dragging.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 10.0, theme::BG);
    let (x0, x1) = (to_x(ed.start), to_x(ed.end));
    let selected = Rect::from_x_y_ranges(x0..=x1, rect.y_range());
    painter.rect_filled(selected, 0.0, theme::ACCENT.gamma_multiply(0.12));

    let mid = rect.center().y;
    let bar_w = rect.width() / ed.peaks.len().max(1) as f32;
    for (i, peak) in ed.peaks.iter().enumerate() {
        let x = rect.left() + (i as f32 + 0.5) * bar_w;
        let inside = (x0..=x1).contains(&x);
        let color = if inside { theme::ACCENT } else { Color32::from_gray(70) };
        let h = (peak * (WAVE_HEIGHT * 0.5 - 10.0)).max(1.0);
        painter.line_segment(
            [Pos2::new(x, mid - h), Pos2::new(x, mid + h)],
            Stroke::new((bar_w * 0.7).max(1.0), color),
        );
    }

    for (x, label) in [(x0, "INÍCIO"), (x1, "FIM")] {
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.0_f32, Color32::WHITE));
        let tab = Rect::from_center_size(Pos2::new(x, rect.top() + 9.0), egui::vec2(12.0, 18.0));
        painter.rect_filled(tab, 4.0, Color32::WHITE);
        let align = if label == "FIM" { egui::Align2::RIGHT_BOTTOM } else { egui::Align2::LEFT_BOTTOM };
        let offset = if label == "FIM" { -8.0 } else { 8.0 };
        painter.text(Pos2::new(x + offset, rect.bottom() - 6.0), align, label, theme::bold(10.5), theme::MUTED);
    }

    if let Some(p) = progress {
        let x = to_x(ed.start + p * (ed.end - ed.start));
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.0_f32, theme::SUCCESS));
        ui.ctx().request_repaint();
    }
}

fn time_fields(ui: &mut egui::Ui, ed: &mut TrimEditor) {
    ui.horizontal(|ui| {
        let mut start = ed.start;
        let mut end = ed.end;
        ui.label(RichText::new("Início").color(theme::MUTED));
        if ui.add(seconds_field(&mut start, ed.total)).changed() {
            ed.set(Marker::Start, start);
        }
        ui.add_space(12.0);
        ui.label(RichText::new("Fim").color(theme::MUTED));
        if ui.add(seconds_field(&mut end, ed.total)).changed() {
            ed.set(Marker::End, end);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("Duração {:.2} s  de  {:.2} s", ed.end - ed.start, ed.total))
                    .font(theme::bold(12.5)),
            );
        });
    });
}

fn seconds_field(value: &mut f32, total: f32) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
        .range(0.0..=total)
        .speed(0.01)
        .fixed_decimals(2)
        .suffix(" s")
}

fn buttons(ui: &mut egui::Ui, ed: &mut TrimEditor, playing: bool) -> TrimOutcome {
    let mut outcome = TrimOutcome::Open;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let preview = if playing { "⏹  Parar" } else { "▶  Ouvir trecho" };
        if ui.add(egui::Button::new(preview).min_size(egui::vec2(130.0, 34.0)).corner_radius(10)).clicked() {
            outcome = if playing { TrimOutcome::Stop } else { TrimOutcome::Preview(ed.trim()) };
        }
        if ui.add(theme::secondary_button("Restaurar")).clicked() {
            ed.start = 0.0;
            ed.end = ed.total;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(accent_button("Salvar")).clicked() {
                outcome = TrimOutcome::Save(ed.trim());
            }
            if ui.add(theme::secondary_button("Cancelar")).clicked() {
                outcome = TrimOutcome::Cancel;
            }
        });
    });
    ui.label(
        RichText::new("Arraste as marcas brancas ou clique na onda  ·  Espaço ouve o trecho")
            .color(theme::MUTED)
            .size(12.0),
    );
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(trim: Trim) -> TrimEditor {
        TrimEditor::new(1, "x".into(), trim, vec![0.5; 4], 4.0)
    }

    #[test]
    fn full_length_is_saved_as_until_the_end() {
        assert_eq!(editor(Trim::default()).trim(), Trim::default());
    }

    #[test]
    fn markers_cannot_cross() {
        let mut ed = editor(Trim { start: 1.0, end: Some(2.0) });
        ed.set(Marker::Start, 3.5);
        assert!(ed.start < ed.end);
        ed.set(Marker::End, 0.0);
        assert!(ed.end > ed.start);
        ed.set(Marker::End, 99.0);
        assert_eq!(ed.trim().end, None);
    }
}
