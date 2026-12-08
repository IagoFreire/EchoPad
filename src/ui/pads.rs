//! The sound board: a "now playing" strip and a grid of glassy, backlit pads
//! that glow in their own color and light up fully while playing.

use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align2, Color32, CursorIcon, Mesh, Pos2, Rect, RichText,
    Sense, Shape, Stroke, StrokeKind,
};

use super::{theme, Action, BindTarget};
use crate::audio::Player;
use crate::config::Sound;

const PAD_WIDTH: f32 = 150.0;
const PAD_ASPECT: f32 = 0.79;
const PAD_RADIUS: f32 = 14.0;
const GAP: f32 = 12.0;
const CORNER_SEGMENTS: usize = 8;

const SURFACE: Color32 = Color32::from_rgb(22, 25, 37);

fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn format_time(seconds: f32) -> String {
    let s = seconds.max(0.0).round() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Rounded rectangle filled with a diagonal gradient (top-left → bottom-right).
fn gradient_round_rect(rect: Rect, radius: f32, from: Color32, to: Color32) -> Shape {
    let color_at = |p: Pos2| {
        let t = ((p.x - rect.left()) / rect.width() + (p.y - rect.top()) / rect.height()) * 0.5;
        mix(from, to, t)
    };
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        (rect.right_bottom() + vec2(-r, -r), 0.0f32),
        (rect.left_bottom() + vec2(r, -r), 90.0),
        (rect.left_top() + vec2(r, r), 180.0),
        (rect.right_top() + vec2(-r, r), 270.0),
    ];
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), color_at(rect.center()));
    for (center, start) in corners {
        for i in 0..=CORNER_SEGMENTS {
            let angle = (start + 90.0 * i as f32 / CORNER_SEGMENTS as f32).to_radians();
            let p = center + r * vec2(angle.cos(), angle.sin());
            mesh.colored_vertex(p, color_at(p));
        }
    }
    let n = mesh.vertices.len() as u32;
    for i in 1..n {
        let next = if i + 1 < n { i + 1 } else { 1 };
        mesh.add_triangle(0, i, next);
    }
    Shape::mesh(mesh)
}

fn soft_shadow(rect: Rect, color: Color32, blur: u8, offset_y: i8) -> Shape {
    egui::Shadow { offset: [0, offset_y], blur, spread: 0, color }
        .as_shape(rect, PAD_RADIUS as u8)
        .into()
}

pub fn grid(ui: &mut egui::Ui, sounds: &[Sound], player: &Player, filter: &str) -> Vec<Action> {
    let needle = filter.trim().to_lowercase();
    let visible: Vec<&Sound> = sounds
        .iter()
        .filter(|s| needle.is_empty() || s.name.to_lowercase().contains(&needle))
        .collect();
    let mut actions = Vec::new();
    if visible.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(30.0);
            ui.label(RichText::new("Nenhum som com esse nome").color(theme::MUTED).size(15.0));
        });
        return actions;
    }
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.add_space(6.0); // room for the hover lift and glow
        let avail = ui.available_width() - 12.0;
        let cols = (((avail + GAP) / (PAD_WIDTH + GAP)).floor() as usize).max(1);
        let width = PAD_WIDTH;
        let dragging = dragged_pad(ui.ctx());
        let mut slots = Vec::with_capacity(visible.len());
        for row in visible.chunks(cols) {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.spacing_mut().item_spacing.x = GAP;
                for sound in row {
                    let (pad_actions, slot) = pad(ui, sound, player, width, dragging == Some(sound.id));
                    actions.extend(pad_actions);
                    slots.push((sound.id, slot));
                }
            });
            ui.add_space(GAP - ui.spacing().item_spacing.y);
        }
        if let Some(id) = dragging {
            actions.extend(drop_target(ui, id, &slots));
        }
    });
    actions
}

const DRAG_KEY: &str = "pad_drag";

fn dragged_pad(ctx: &egui::Context) -> Option<u64> {
    ctx.data(|d| d.get_temp(egui::Id::new(DRAG_KEY)))
}

fn set_dragged_pad(ctx: &egui::Context, id: Option<u64>) {
    ctx.data_mut(|d| match id {
        Some(id) => d.insert_temp(egui::Id::new(DRAG_KEY), id),
        None => d.remove::<u64>(egui::Id::new(DRAG_KEY)),
    });
}

/// Highlights the pad under the pointer and, on release, reorders onto it.
fn drop_target(ui: &egui::Ui, id: u64, slots: &[(u64, Rect)]) -> Option<Action> {
    let ctx = ui.ctx();
    ctx.set_cursor_icon(CursorIcon::Grabbing);
    ctx.request_repaint();
    let pointer = ctx.pointer_interact_pos();
    let target = pointer
        .and_then(|p| slots.iter().find(|(_, r)| r.contains(p)))
        .filter(|(t, _)| *t != id);
    if let Some((_, rect)) = target {
        let accent = theme::pad_color(id);
        ui.painter().rect_stroke(rect.expand(4.0), PAD_RADIUS + 4.0, Stroke::new(2.5_f32, accent), StrokeKind::Outside);
    }
    if !ctx.input(|i| i.pointer.any_down()) {
        set_dragged_pad(ctx, None);
        return target.map(|(t, _)| Action::Move(id, *t));
    }
    None
}

/// What the "Tocando agora" strip shows.
pub struct NowPlaying {
    pub id: u64,
    pub name: String,
    pub progress: f32,
    /// Playable length in seconds, once known.
    pub length: Option<f32>,
}

/// Top strip: what is playing (with a stop button) or a ready message.
/// Returns true when the stop button is clicked.
pub fn now_playing_strip(ui: &mut egui::Ui, now: Option<&NowPlaying>, idle_right: &str, only_me: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let accent = now.map(|n| theme::pad_color(n.id)).unwrap_or(theme::ACCENT);
    let painter = ui.painter().clone();
    if now.is_some() {
        painter.add(soft_shadow(rect, with_alpha(accent, 50), 28, 4));
    }
    painter.add(gradient_round_rect(rect, 16.0, theme::CARD, mix(theme::CARD, accent, 0.12)));
    painter.rect_stroke(rect, 16.0, Stroke::new(1.0_f32, Color32::from_white_alpha(14)), StrokeKind::Inside);

    let t = ui.input(|i| i.time) as f32;
    let eq_left = rect.left() + 22.0;
    for i in 0..5 {
        let level = match now {
            Some(_) => 0.35 + 0.65 * (0.5 + 0.5 * (t * 6.5 + i as f32 * 1.3).sin()),
            None => 0.25,
        };
        let h = 26.0 * level;
        let x = eq_left + i as f32 * 6.0;
        let bar = Rect::from_center_size(pos2(x, rect.center().y), vec2(3.5, h));
        painter.rect_filled(bar, 2.0, if now.is_some() { accent } else { theme::BORDER });
    }

    let text_x = eq_left + 44.0;
    let mut stop_clicked = false;
    let (caption, title, right) = match now {
        Some(n) => {
            let time = n
                .length
                .map(|d| format!("{} / {}", format_time(d * n.progress), format_time(d)))
                .unwrap_or_default();
            let caption = if only_me { "TOCANDO SÓ PRA VOCÊ" } else { "TOCANDO AGORA" };
            // Stop button on the right; the time sits to its left.
            let button_rect = Rect::from_center_size(pos2(rect.right() - 62.0, rect.center().y), vec2(96.0, 34.0));
            let stop = egui::Button::new(RichText::new("⏹  Parar").font(theme::bold(13.5)).color(Color32::WHITE))
                .fill(theme::DANGER)
                .corner_radius(10);
            stop_clicked = ui.put(button_rect, stop).clicked();
            (caption, n.name.clone(), time)
        }
        None => {
            let caption = if only_me { "PRONTO  ·  SÓ PRA VOCÊ" } else { "PRONTO" };
            (caption, "Clique num som ou use um atalho".to_string(), idle_right.to_string())
        }
    };
    let right_x = if now.is_some() { rect.right() - 126.0 } else { rect.right() - 22.0 };
    painter.text(pos2(text_x, rect.center().y - 10.0), Align2::LEFT_CENTER, caption, theme::bold(10.5), theme::MUTED);
    painter.text(pos2(text_x, rect.center().y + 9.0), Align2::LEFT_CENTER, title, theme::bold(16.0), theme::TEXT);
    painter.text(pos2(right_x, rect.center().y), Align2::RIGHT_CENTER, right, theme::bold(13.0), theme::MUTED);

    if let Some(n) = now {
        let track = Rect::from_min_max(
            pos2(rect.left() + 16.0, rect.bottom() - 3.0),
            pos2(rect.right() - 16.0, rect.bottom() - 1.0),
        );
        let mut done = track;
        done.set_width(track.width() * n.progress.clamp(0.0, 1.0));
        painter.rect_filled(done, 1.0, accent);
        ui.ctx().request_repaint();
    }
    stop_clicked
}

pub fn empty_state(ui: &mut egui::Ui) -> bool {
    let mut add = false;
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.28);
        ui.label(RichText::new("🎧").size(54.0));
        ui.add_space(6.0);
        ui.label(RichText::new("Sua mesa de sons está vazia").font(theme::bold(22.0)));
        ui.label(
            RichText::new("Arraste arquivos MP3, WAV, OGG ou FLAC para esta janela")
                .color(theme::MUTED)
                .size(15.0),
        );
        ui.add_space(14.0);
        add = ui.add(super::accent_button("+  Adicionar sons")).clicked();
    });
    add
}

struct PadState {
    accent: Color32,
    playing: bool,
    pressed: bool,
    hovered: bool,
    progress: f32,
}

fn pad(
    ui: &mut egui::Ui,
    sound: &Sound,
    player: &Player,
    width: f32,
    dragged: bool,
) -> (Vec<Action>, Rect) {
    let mut actions = Vec::new();
    let (slot, resp) = ui.allocate_exact_size(vec2(width, width * PAD_ASPECT), Sense::click_and_drag());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.drag_started() {
        set_dragged_pad(ui.ctx(), Some(sound.id));
    }
    let progress = player.progress(sound.id);
    let state = PadState {
        accent: theme::pad_color(sound.id),
        playing: progress.is_some(),
        pressed: resp.is_pointer_button_down_on(),
        hovered: resp.hovered(),
        progress: progress.unwrap_or(0.0),
    };
    let rect = if state.pressed {
        slot.shrink(3.0)
    } else if state.hovered {
        slot.translate(vec2(0.0, -3.0))
    } else {
        slot
    };
    if dragged {
        // Leave a dim placeholder; the pad itself follows the pointer.
        ui.painter().rect_stroke(
            slot,
            PAD_RADIUS,
            Stroke::new(1.5_f32, Color32::from_white_alpha(40)),
            StrokeKind::Inside,
        );
        drag_ghost(ui, sound, player, slot, &state);
        return (actions, slot);
    }
    paint_surface(ui, rect, &state);
    paint_content(ui, rect, sound, player, &state);

    if resp.clicked() {
        actions.push(if state.playing { Action::Stop(sound.id) } else { Action::Play(sound.id) });
    }
    resp.context_menu(|ui| context_menu(ui, sound, state.playing, &mut actions));
    (actions, slot)
}

/// Draws the dragged pad under the pointer, above everything else.
fn drag_ghost(ui: &egui::Ui, sound: &Sound, player: &Player, slot: Rect, state: &PadState) {
    let Some(pointer) = ui.ctx().pointer_interact_pos() else { return };
    let size = slot.size();
    egui::Area::new(egui::Id::new("pad_ghost"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .fixed_pos(pointer - size / 2.0)
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let lifted = PadState { hovered: true, pressed: false, ..*state };
            paint_surface(ui, rect, &lifted);
            paint_content(ui, rect, sound, player, &lifted);
        });
}

fn paint_surface(ui: &egui::Ui, rect: Rect, s: &PadState) {
    let painter = ui.painter();
    let t = ui.input(|i| i.time) as f32;
    if s.playing {
        let pulse = 0.8 + 0.2 * (t * 5.0).sin();
        painter.add(soft_shadow(rect, with_alpha(s.accent, (150.0 * pulse) as u8), 36, 6));
    } else {
        let alpha = if s.hovered { 110 } else { 70 };
        painter.add(soft_shadow(rect, Color32::from_black_alpha(alpha), 18, 6));
    }
    let (from, to) = if s.playing {
        (mix(s.accent, Color32::BLACK, 0.25), mix(s.accent, Color32::WHITE, 0.12))
    } else if s.hovered {
        (mix(SURFACE, Color32::WHITE, 0.03), mix(SURFACE, s.accent, 0.32))
    } else {
        (SURFACE, mix(SURFACE, s.accent, 0.20))
    };
    painter.add(gradient_round_rect(rect, PAD_RADIUS, from, to));
}

fn paint_content(ui: &egui::Ui, rect: Rect, sound: &Sound, player: &Player, s: &PadState) {
    let painter = ui.painter();
    let ink = if s.playing { Color32::WHITE } else { theme::TEXT };
    let sub_ink = if s.playing { Color32::from_white_alpha(200) } else { theme::MUTED };

    // Icon chip: play triangle, or a live equalizer while playing.
    let chip = Rect::from_min_size(rect.left_top() + vec2(12.0, 12.0), vec2(28.0, 28.0));
    let chip_fill = if s.playing { Color32::from_white_alpha(46) } else { with_alpha(s.accent, 40) };
    painter.rect_filled(chip, 9.0, chip_fill);
    let c = chip.center();
    if s.playing {
        let t = ui.input(|i| i.time) as f32;
        for k in 0..3 {
            let level = 0.5 + 0.5 * (t * 8.0 + k as f32 * 1.9).sin();
            let h = 6.0 + 10.0 * level;
            let x = c.x - 6.0 + k as f32 * 6.0;
            painter.rect_filled(Rect::from_center_size(pos2(x, c.y), vec2(3.2, h)), 1.6, Color32::WHITE);
        }
    } else {
        painter.add(Shape::convex_polygon(
            vec![c + vec2(-4.0, -6.0), c + vec2(7.0, 0.0), c + vec2(-4.0, 6.0)],
            s.accent,
            Stroke::NONE,
        ));
    }

    if let Some(hk) = &sound.hotkey {
        let galley = ui.fonts(|f| f.layout_no_wrap(hk.label(), theme::bold(10.0), ink));
        let size = galley.size() + vec2(10.0, 6.0);
        let pill = Rect::from_min_size(pos2(rect.right() - 12.0 - size.x, rect.top() + 12.0 + (28.0 - size.y) / 2.0), size);
        painter.rect_filled(pill, 8.0, Color32::from_black_alpha(if s.playing { 60 } else { 90 }));
        painter.galley(pill.center() - galley.size() / 2.0, galley, ink);
    }

    let mut job = LayoutJob::simple(sound.name.clone(), theme::bold(13.5), ink, rect.width() - 24.0);
    job.wrap.max_rows = 2;
    let galley = ui.fonts(|f| f.layout_job(job));
    let status_y = rect.bottom() - 18.0;
    let name_pos = pos2(rect.left() + 12.0, status_y - 9.0 - galley.size().y);
    painter.galley(name_pos, galley, ink);

    let (status, color) = status_line(sound, player, s);
    let status_color = color.unwrap_or(sub_ink);
    painter.text(pos2(rect.left() + 12.0, status_y), Align2::LEFT_CENTER, status, theme::regular(11.0), status_color);

    if s.playing {
        let track = Rect::from_min_max(
            pos2(rect.left() + 14.0, rect.bottom() - 8.0),
            pos2(rect.right() - 14.0, rect.bottom() - 5.0),
        );
        painter.rect_filled(track, 1.5, Color32::from_black_alpha(60));
        let mut done = track;
        done.set_width(track.width() * s.progress.clamp(0.0, 1.0));
        painter.rect_filled(done, 1.5, Color32::WHITE);
    }
}

fn status_line(sound: &Sound, player: &Player, s: &PadState) -> (String, Option<Color32>) {
    if !sound.path.exists() {
        return ("Arquivo não encontrado".into(), Some(theme::DANGER));
    }
    if player.failure(&sound.path).is_some() {
        return ("Formato inválido".into(), Some(theme::DANGER));
    }
    let Some(duration) = player.duration(&sound.path).map(|d| sound.trim.length(d)) else {
        return (String::new(), None);
    };
    let time = if s.playing {
        format!("{} / {}", format_time(duration * s.progress), format_time(duration))
    } else {
        format_time(duration)
    };
    let volume = if (sound.volume - 1.0).abs() > 0.01 {
        format!("  ·  {:.0}%", sound.volume * 100.0)
    } else {
        String::new()
    };
    let cut = if sound.trim.is_set() { "  ·  ✂" } else { "" };
    (format!("{time}{volume}{cut}"), None)
}

fn context_menu(ui: &mut egui::Ui, sound: &Sound, playing: bool, actions: &mut Vec<Action>) {
    ui.set_min_width(220.0);
    ui.label(RichText::new(&sound.name).font(theme::bold(14.0)));
    ui.separator();
    let mut volume = sound.volume;
    ui.label(RichText::new(format!("Volume  {:.0}%", volume * 100.0)).color(theme::MUTED));
    if ui.add(egui::Slider::new(&mut volume, 0.0..=2.0).show_value(false)).changed() {
        actions.push(Action::Volume(sound.id, volume));
    }
    ui.separator();
    if playing && ui.button("⏹  Parar").clicked() {
        actions.push(Action::Stop(sound.id));
        ui.close_menu();
    }
    if ui.button("✏  Renomear").clicked() {
        actions.push(Action::Rename(sound.id));
        ui.close_menu();
    }
    if ui.button("✂  Editar início e fim").clicked() {
        actions.push(Action::Trim(sound.id));
        ui.close_menu();
    }
    if ui.button("⌨  Definir atalho").clicked() {
        actions.push(Action::Bind(BindTarget::Sound(sound.id)));
        ui.close_menu();
    }
    if sound.hotkey.is_some() && ui.button("⌫  Remover atalho").clicked() {
        actions.push(Action::ClearHotkey(BindTarget::Sound(sound.id)));
        ui.close_menu();
    }
    ui.separator();
    let remove = egui::Button::new(RichText::new("🗑  Remover da mesa").color(theme::DANGER));
    if ui.add(remove).clicked() {
        actions.push(Action::Remove(sound.id));
        ui.close_menu();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_minutes_and_seconds() {
        assert_eq!(format_time(0.4), "0:00");
        assert_eq!(format_time(65.2), "1:05");
    }

    #[test]
    fn mix_interpolates_and_clamps() {
        let a = Color32::from_rgb(0, 100, 200);
        let b = Color32::from_rgb(100, 200, 0);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(50, 150, 100));
        assert_eq!(mix(a, b, 2.0), b);
    }

    #[test]
    fn gradient_rect_mesh_is_closed_fan() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 80.0));
        let Shape::Mesh(mesh) = gradient_round_rect(rect, 10.0, Color32::BLACK, Color32::WHITE) else {
            panic!("expected a mesh");
        };
        let perimeter = 4 * (CORNER_SEGMENTS + 1);
        assert_eq!(mesh.vertices.len(), perimeter + 1);
        assert_eq!(mesh.indices.len(), perimeter * 3);
    }
}
