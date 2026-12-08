//! "Gravados" tab: saved replays as a list with multi-select and delete.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText, Sense, Stroke};

use super::{theme, Action};
use crate::audio::Player;

const ROW_HEIGHT: f32 = 46.0;
const ROW_GAP: f32 = 6.0;
const PLAY_SIZE: f32 = 32.0;
/// Height of the "+ Mesa" button and the "Na mesa" badge.
const MESA_HEIGHT: f32 = 28.0;

/// One saved replay as shown in the list.
pub struct Row {
    pub id: u64,
    pub path: PathBuf,
    pub label: String,
    /// A board pad uses this file.
    pub on_board: bool,
}

pub fn show(
    ui: &mut egui::Ui,
    rows: &[Row],
    player: &Player,
    selected: &mut HashSet<PathBuf>,
    filter: &str,
) -> Vec<Action> {
    let mut actions = Vec::new();
    // Forget selections of files that no longer exist.
    selected.retain(|p| rows.iter().any(|r| &r.path == p));
    let needle = filter.trim().to_lowercase();
    let visible: Vec<&Row> =
        rows.iter().filter(|r| needle.is_empty() || r.label.to_lowercase().contains(&needle)).collect();

    toolbar(ui, &visible, selected, &mut actions);
    ui.add_space(10.0);
    if visible.is_empty() {
        let empty = if rows.is_empty() {
            "Nenhum replay salvo ainda. Use o atalho ou “Salvar agora”."
        } else {
            "Nada com esse nome"
        };
        ui.vertical_centered(|ui| {
            ui.add_space(30.0);
            ui.label(RichText::new(empty).color(theme::MUTED).size(15.0));
        });
        return actions;
    }
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for row in visible {
            row_ui(ui, row, player, selected, &mut actions);
            ui.add_space(ROW_GAP);
        }
    });
    actions
}

fn toolbar(ui: &mut egui::Ui, visible: &[&Row], selected: &mut HashSet<PathBuf>, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        let all = !visible.is_empty() && visible.iter().all(|r| selected.contains(&r.path));
        let mut check = all;
        if theme::checkbox(ui, &mut check, "Selecionar todos").changed() {
            for r in visible {
                if check {
                    selected.insert(r.path.clone());
                } else {
                    selected.remove(&r.path);
                }
            }
        }
        if !selected.is_empty() {
            let n = selected.len();
            let text = if n == 1 { "1 selecionado".to_string() } else { format!("{n} selecionados") };
            ui.label(RichText::new(text).color(theme::MUTED));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let n = selected.len();
            let delete = egui::Button::new(
                RichText::new(format!("🗑  Apagar ({n})")).font(theme::bold(13.0)).color(Color32::WHITE),
            )
            .fill(if n > 0 { theme::DANGER } else { theme::CARD })
            .corner_radius(10)
            .min_size(egui::vec2(0.0, 32.0));
            if ui.add_enabled(n > 0, delete).clicked() {
                let mut paths: Vec<PathBuf> = selected.iter().cloned().collect();
                paths.sort();
                actions.push(Action::DeleteReplays(paths));
            }
            if ui.add(egui::Button::new("📂  Abrir pasta").corner_radius(10).min_size(egui::vec2(0.0, 32.0))).clicked() {
                actions.push(Action::OpenReplays);
            }
        });
    });
}

fn row_ui(ui: &mut egui::Ui, row: &Row, player: &Player, selected: &mut HashSet<PathBuf>, actions: &mut Vec<Action>) {
    let is_selected = selected.contains(&row.path);
    let progress = player.progress(row.id);
    let fill = match (is_selected, progress.is_some()) {
        (_, true) => theme::ACCENT.gamma_multiply(0.22),
        (true, false) => theme::ACCENT.gamma_multiply(0.12),
        (false, false) => theme::CARD,
    };
    let frame = egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, if is_selected { theme::ACCENT } else { Color32::TRANSPARENT }))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(12, 0));
    // Registered before the row's buttons: egui gives clicks to the widget
    // added last, so the play / checkbox / "+ Mesa" buttons must come after.
    let row_rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), ROW_HEIGHT));
    let background = ui.interact(row_rect, ui.id().with(&row.path), Sense::click());
    let inner = frame.show(ui, |ui| {
        // Fixed row height: `horizontal_centered` would grow to fill the list.
        let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
        ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_size(size);
            let mut check = is_selected;
            if theme::checkbox(ui, &mut check, "").changed() {
                toggle(selected, &row.path);
            }
            let hint = if progress.is_some() { "Parar" } else { "Tocar" };
            if round_play(ui, theme::pad_color(row.id), progress.is_some()).on_hover_text(hint).clicked() {
                actions.push(match progress {
                    Some(_) => Action::Stop(row.id),
                    None => Action::PlayFile(row.id, row.path.clone()),
                });
            }
            ui.add_space(6.0);
            ui.label(RichText::new(&row.label).font(theme::bold(14.0)));
            if let Some(d) = player.duration(&row.path) {
                ui.label(RichText::new(format_secs(d)).color(theme::MUTED));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if row.on_board {
                    on_board_badge(ui);
                } else {
                    let add = egui::Button::new("+ Mesa").corner_radius(8).min_size(egui::vec2(0.0, MESA_HEIGHT));
                    if ui.add(add).on_hover_text("Pôr na mesa de sons").clicked() {
                        actions.push(Action::AddFile(row.path.clone()));
                    }
                }
            });
        });
    });
    let rect = inner.response.rect;
    if let Some(p) = progress {
        let mut bar = egui::Rect::from_min_size(rect.left_bottom() - egui::vec2(0.0, 3.0), egui::vec2(rect.width(), 3.0));
        bar.set_width(rect.width() * p.clamp(0.0, 1.0));
        ui.painter().rect_filled(bar, 2.0, theme::pad_color(row.id));
        ui.ctx().request_repaint();
    }
    // Clicking the row background toggles selection.
    if background.clicked() {
        toggle(selected, &row.path);
    }
}

/// "Na mesa" tag: this replay is used by a pad, so think twice before deleting.
fn on_board_badge(ui: &mut egui::Ui) {
    // Same shape and height as the "+ Mesa" button it replaces.
    let badge = egui::Button::new(RichText::new("✓ Na mesa").font(theme::bold(12.5)).color(theme::SUCCESS))
        .fill(theme::SUCCESS.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0_f32, theme::SUCCESS.gamma_multiply(0.5)))
        .corner_radius(8)
        .min_size(egui::vec2(0.0, MESA_HEIGHT))
        .sense(Sense::hover());
    ui.add(badge)
        .on_hover_text("Este replay está na mesa de sons. Se apagar, o botão para de tocar.");
}

/// Circular play/stop button.
fn round_play(ui: &mut egui::Ui, color: Color32, playing: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(PLAY_SIZE, PLAY_SIZE), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    let c = rect.center();
    let r = PLAY_SIZE / 2.0 * theme::press_scale(ui, &resp);
    if resp.hovered() {
        painter.circle_filled(c, r + 3.0, color.gamma_multiply(0.25));
    }
    painter.circle_filled(c, r, color);
    if playing {
        painter.rect_filled(egui::Rect::from_center_size(c, egui::vec2(10.0, 10.0)), 2.0, Color32::WHITE);
    } else {
        // Triangle nudged right so it looks optically centred.
        let points = vec![
            c + egui::vec2(-3.5, -6.0),
            c + egui::vec2(-3.5, 6.0),
            c + egui::vec2(6.5, 0.0),
        ];
        painter.add(egui::Shape::convex_polygon(points, Color32::WHITE, Stroke::NONE));
    }
    resp
}

fn toggle(selected: &mut HashSet<PathBuf>, path: &Path) {
    if !selected.remove(path) {
        selected.insert(path.to_path_buf());
    }
}

fn format_secs(secs: f32) -> String {
    let s = secs.round() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_adds_then_removes() {
        let mut set = HashSet::new();
        toggle(&mut set, Path::new("a.wav"));
        assert!(set.contains(Path::new("a.wav")));
        toggle(&mut set, Path::new("a.wav"));
        assert!(set.is_empty());
    }

    #[test]
    fn formats_minutes_and_seconds() {
        assert_eq!(format_secs(9.6), "0:10");
        assert_eq!(format_secs(75.0), "1:15");
    }
}
