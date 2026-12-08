//! Custom window chrome: draggable title bar with app actions and
//! hand-drawn window controls, edge resizing, and the ambient backdrop.

use eframe::egui::{
    self, pos2, vec2, Color32, CursorIcon, Rect, ResizeDirection, RichText, Sense, Stroke,
    StrokeKind, ViewportCommand,
};

use super::{accent_button, theme, Action};

const BAR_HEIGHT: f32 = 58.0;
const RESIZE_MARGIN: f32 = 6.0;

#[derive(Clone, Copy)]
enum Control {
    Minimize,
    Maximize,
    Close,
}

pub fn show(ctx: &egui::Context, only_me: bool, refreshing: bool, actions: &mut Vec<Action>) {
    egui::TopBottomPanel::top("titlebar")
        .exact_height(BAR_HEIGHT)
        .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: 16, right: 8, top: 0, bottom: 0 }))
        .show(ctx, |ui| {
            let bar = ui.max_rect();
            // Registered first so every widget drawn later sits on top of it.
            let drag = ui.interact(bar, egui::Id::new("titlebar-drag"), Sense::click_and_drag());
            if drag.double_clicked() {
                toggle_maximize(ctx);
            } else if drag.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0_f32, theme::BORDER));

            ui.horizontal_centered(|ui| {
                logo(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for control in [Control::Close, Control::Maximize, Control::Minimize] {
                        if window_button(ui, control).clicked() {
                            run(ctx, control);
                        }
                    }
                    ui.add_space(12.0);
                    divider(ui);
                    ui.add_space(12.0);
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let stop = egui::Button::new(
                        RichText::new("⏹  Parar tudo").font(theme::bold(14.0)).color(theme::DANGER),
                    )
                    .fill(theme::DANGER.gamma_multiply(0.12))
                    .stroke(Stroke::new(1.0_f32, theme::DANGER.gamma_multiply(0.5)))
                    .corner_radius(10)
                    .min_size(vec2(0.0, 34.0));
                    if ui.add(stop).clicked() {
                        actions.push(Action::StopAll);
                    }
                    let hint = if refreshing {
                        "Procurando dispositivos…"
                    } else {
                        "Atualizar dispositivos: procura de novo microfones, fones e o cabo virtual"
                    };
                    if refresh_button(ui, refreshing).on_hover_text(hint).clicked() {
                        actions.push(Action::RefreshDevices);
                    }
                    let (color, fill) = if only_me {
                        (Color32::WHITE, theme::WARN.gamma_multiply(0.85))
                    } else {
                        (theme::MUTED, theme::CARD)
                    };
                    let private = egui::Button::new(RichText::new("🎧  Só pra mim").font(theme::bold(14.0)).color(color))
                        .fill(fill)
                        .stroke(Stroke::NONE)
                        .corner_radius(10)
                        .min_size(vec2(0.0, 34.0));
                    let hint = if only_me {
                        "Ligado: só você ouve os sons. Clique para voltar a enviar ao microfone."
                    } else {
                        "Tocar os sons só no seu fone, sem enviar ao microfone"
                    };
                    if ui.add(private).on_hover_text(hint).clicked() {
                        actions.push(Action::ToggleOnlyMe);
                    }

                    if ui.add(accent_button("+  Adicionar sons")).clicked() {
                        actions.push(Action::AddFiles);
                    }
                });
            });
        });
}

const REFRESH_SIZE: f32 = 34.0;

/// ⟳ button with the shared click animation; tinted while devices reopen.
fn refresh_button(ui: &mut egui::Ui, busy: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(REFRESH_SIZE, REFRESH_SIZE), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.15);
    let scale = theme::press_scale(ui, &resp);
    let fill = if busy { theme::ACCENT.gamma_multiply(0.22) } else { theme::CARD.lerp_to_gamma(theme::CARD_HOVER, hover) };
    let color = if busy { theme::ACCENT } else { theme::MUTED.lerp_to_gamma(theme::TEXT, hover) };
    let painter = ui.painter();
    painter.rect_filled(Rect::from_center_size(rect.center(), rect.size() * scale), 10.0, fill);
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, "⟳", theme::bold(17.0 * scale), color);
    resp
}

fn logo(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect.expand(3.0), 11.0, theme::ACCENT.gamma_multiply(0.18));
    painter.rect_filled(rect, 9.0, theme::ACCENT);
    let t = ui.input(|i| i.time) as f32;
    let heights = [0.30f32, 0.55, 0.80, 0.55, 0.30];
    for (i, h) in heights.iter().enumerate() {
        let wobble = 0.85 + 0.15 * (t * 2.2 + i as f32).sin();
        let height = rect.height() * h * wobble * 0.75;
        let x = rect.left() + 7.0 + i as f32 * 4.0;
        let bar = Rect::from_center_size(pos2(x, rect.center().y), vec2(2.4, height));
        painter.rect_filled(bar, 1.2, Color32::WHITE);
    }
    ui.add_space(4.0);
    ui.label(RichText::new("EchoPad").font(theme::bold(18.0)));
}

fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 26.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::BORDER);
}

fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

fn toggle_maximize(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ctx)));
}

fn run(ctx: &egui::Context, control: Control) {
    match control {
        Control::Minimize => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
        Control::Maximize => toggle_maximize(ctx),
        Control::Close => ctx.send_viewport_cmd(ViewportCommand::Close),
    }
}

fn window_button(ui: &mut egui::Ui, control: Control) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(42.0, 34.0), Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let scale = theme::press_scale(ui, &resp);
    let painter = ui.painter();
    let (bg, fg) = match (control, hovered) {
        (Control::Close, true) => (theme::DANGER, Color32::WHITE),
        (_, true) => (theme::CARD_HOVER, theme::TEXT),
        _ => (Color32::TRANSPARENT, theme::MUTED),
    };
    let bg = if pressed { bg.gamma_multiply(0.8) } else { bg };
    let bg_rect = rect.shrink2(vec2(2.0, 2.0));
    painter.rect_filled(Rect::from_center_size(bg_rect.center(), bg_rect.size() * scale), 9.0, bg);
    let c = rect.center();
    let stroke = Stroke::new(1.4_f32, fg);
    match control {
        Control::Minimize => {
            painter.line_segment([c + vec2(-5.0, 0.5), c + vec2(5.0, 0.5)], stroke);
        }
        Control::Maximize if is_maximized(ui.ctx()) => {
            let back = Rect::from_center_size(c + vec2(1.5, -1.5), vec2(8.0, 8.0));
            let front = Rect::from_center_size(c + vec2(-1.5, 1.5), vec2(8.0, 8.0));
            painter.rect_stroke(back, 2.0, stroke, StrokeKind::Middle);
            painter.rect_filled(front, 2.0, if hovered { bg } else { theme::BG });
            painter.rect_stroke(front, 2.0, stroke, StrokeKind::Middle);
        }
        Control::Maximize => {
            let square = Rect::from_center_size(c, vec2(10.0, 10.0));
            painter.rect_stroke(square, 2.5, stroke, StrokeKind::Middle);
        }
        Control::Close => {
            painter.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], stroke);
            painter.line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], stroke);
        }
    }
    let tip = match control {
        Control::Minimize => "Minimizar",
        Control::Maximize => "Maximizar",
        Control::Close => "Fechar",
    };
    resp.on_hover_text(tip)
}

/// Frameless windows have no native borders, so we resize from the edges.
pub fn resize_edges(ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("frame")));
    painter.rect_stroke(screen, 0.0, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
    if is_maximized(ctx) {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let left = pos.x < screen.left() + RESIZE_MARGIN;
    let right = pos.x > screen.right() - RESIZE_MARGIN;
    let top = pos.y < screen.top() + RESIZE_MARGIN;
    let bottom = pos.y > screen.bottom() - RESIZE_MARGIN;
    let (dir, cursor) = match (left, right, top, bottom) {
        (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        (_, true, true, _) => (ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        (true, _, _, true) => (ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
        (true, ..) => (ResizeDirection::West, CursorIcon::ResizeWest),
        (_, true, ..) => (ResizeDirection::East, CursorIcon::ResizeEast),
        (_, _, true, _) => (ResizeDirection::North, CursorIcon::ResizeNorth),
        (_, _, _, true) => (ResizeDirection::South, CursorIcon::ResizeSouth),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

/// Soft colored light behind the board; breathes while something plays.
pub fn paint_backdrop(ui: &egui::Ui, playing: bool) {
    let rect = ui.max_rect();
    let painter = ui.painter();
    let t = ui.input(|i| i.time) as f32;
    let pulse = if playing { 1.0 + 0.35 * (t * 3.0).sin().abs() } else { 1.0 };
    let glows = [
        (rect.right_top() + vec2(-80.0, 40.0), 360.0, theme::ACCENT),
        (rect.left_bottom() + vec2(120.0, -40.0), 300.0, theme::PAD_COLORS[1]),
    ];
    for (center, radius, color) in glows {
        let alpha = (16.0 * pulse) as u8;
        let core = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
        painter.add(radial_gradient(center, radius, core));
    }
}

/// Smooth radial fade from `core` at the center to transparent at `radius`.
fn radial_gradient(center: egui::Pos2, radius: f32, core: Color32) -> egui::Shape {
    const SEGMENTS: u32 = 64;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, core);
    for i in 0..=SEGMENTS {
        let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(center + radius * vec2(angle.cos(), angle.sin()), Color32::TRANSPARENT);
    }
    for i in 1..=SEGMENTS {
        mesh.add_triangle(0, i, i + 1);
    }
    egui::Shape::mesh(mesh)
}
