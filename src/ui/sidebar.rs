//! Left panel: routing (virtual mic, your mic, monitor) and playback options.

use eframe::egui::{self, Color32, RichText, Stroke};

use super::{theme, BindTarget};
use crate::config::{Config, REPLAY_SECONDS_RANGE};

pub struct SidebarInfo<'a> {
    pub outputs: &'a [String],
    pub inputs: &'a [String],
    pub virtual_name: Option<&'a str>,
    pub mic_active: bool,
    /// Devices are still being opened in the background.
    pub starting: bool,
    pub meters: (f32, f32),
    pub stop_label: String,
    pub replay_recording: bool,
    pub replay_count: usize,
    pub replay_save_label: String,
    pub replay_play_label: String,
}

#[derive(Clone, Copy)]
pub enum ReplayCmd {
    Save,
    OpenFolder,
    /// Switch the main area to the "Gravados" tab.
    ShowList,
}

#[derive(Default)]
pub struct SidebarOut {
    pub rebuild: bool,
    pub gains: bool,
    pub save: bool,
    pub bind: Option<BindTarget>,
    pub replay: Option<ReplayCmd>,
}

pub fn show(ui: &mut egui::Ui, cfg: &mut Config, info: &SidebarInfo) -> SidebarOut {
    let mut out = SidebarOut::default();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.add_space(4.0);
        virtual_section(ui, cfg, info, &mut out);
        mic_section(ui, cfg, info, &mut out);
        monitor_section(ui, cfg, info, &mut out);
        replay_section(ui, cfg, info, &mut out);
        playback_section(ui, cfg, info, &mut out);
    });
    out
}

fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0_f32, theme::BORDER))
        .corner_radius(12)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title.to_uppercase()).font(theme::bold(11.5)).color(theme::MUTED));
            ui.add_space(2.0);
            add(ui);
        });
    ui.add_space(10.0);
}

fn status_pill(ui: &mut egui::Ui, ok: bool, text: &str) {
    let color = if ok { theme::SUCCESS } else { theme::WARN };
    egui::Frame::new()
        .fill(color.gamma_multiply(0.14))
        .corner_radius(20)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(format!("● {text}")).color(color).font(theme::bold(12.5)));
        });
}

fn device_combo(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut Option<String>,
    names: &[String],
    default_label: &str,
) -> bool {
    let before = value.clone();
    let shown = value.clone().unwrap_or_else(|| default_label.to_string());
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(ui.available_width())
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, default_label);
            for n in names {
                ui.selectable_value(value, Some(n.clone()), n);
            }
        });
    *value != before
}

fn gain_slider(ui: &mut egui::Ui, label: &str, value: &mut f32) -> bool {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(theme::MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("{:.0}%", *value * 100.0)).font(theme::bold(12.5)));
        });
    });
    ui.add(egui::Slider::new(value, 0.0..=2.0).show_value(false)).changed()
}

pub fn meter(ui: &mut egui::Ui, level: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, theme::BG);
    let level = level.clamp(0.0, 1.0);
    let color = match level {
        l if l > 0.95 => theme::DANGER,
        l if l > 0.75 => theme::WARN,
        _ => theme::SUCCESS,
    };
    let mut fill = rect;
    fill.set_width(rect.width() * level);
    painter.rect_filled(fill, 3.0, color);
}

fn virtual_section(ui: &mut egui::Ui, cfg: &mut Config, info: &SidebarInfo, out: &mut SidebarOut) {
    section(ui, "Microfone virtual (Discord)", |ui| {
        match info.virtual_name {
            None if info.starting => status_pill(ui, false, "Iniciando áudio…"),
            Some(_) => status_pill(ui, true, "Cabo virtual ativo"),
            None => {
                status_pill(ui, false, "Cabo virtual não encontrado");
                ui.label(
                    RichText::new(
                        "Instale o VB-Cable (grátis), reinicie o PC e clique em ⟳ no topo.",
                    )
                    .color(theme::MUTED)
                    .size(12.5),
                );
                ui.hyperlink_to("Baixar VB-Cable ↗", "https://vb-audio.com/Cable/");
            }
        }
        ui.add_space(4.0);
        if device_combo(ui, "virtual", &mut cfg.audio.virtual_device, info.outputs, "Detectar automaticamente") {
            out.rebuild = true;
        }
        if gain_slider(ui, "Volume enviado", &mut cfg.audio.virtual_gain) {
            out.gains = true;
        }
        meter(ui, info.meters.0);
        ui.add_space(2.0);
        ui.label(
            RichText::new("No Discord: Configurações → Voz e vídeo → Dispositivo de entrada = CABLE Output")
                .color(theme::MUTED)
                .size(12.0),
        );
    });
}

fn mic_section(ui: &mut egui::Ui, cfg: &mut Config, info: &SidebarInfo, out: &mut SidebarOut) {
    section(ui, "Sua voz", |ui| {
        if theme::checkbox(ui, &mut cfg.audio.passthrough, "Enviar meu microfone junto").changed() {
            out.rebuild = true;
        }
        if cfg.audio.passthrough {
            if device_combo(ui, "input", &mut cfg.audio.input_device, info.inputs, "Microfone padrão") {
                out.rebuild = true;
            }
            if gain_slider(ui, "Volume da voz", &mut cfg.audio.mic_gain) {
                out.gains = true;
            }
            if !info.starting && !info.mic_active && info.virtual_name.is_some() {
                ui.colored_label(theme::WARN, "Microfone não pôde ser aberto");
            }
        } else {
            ui.label(RichText::new("Seus amigos só vão ouvir os sons.").color(theme::MUTED).size(12.5));
        }
    });
}

fn monitor_section(ui: &mut egui::Ui, cfg: &mut Config, info: &SidebarInfo, out: &mut SidebarOut) {
    section(ui, "Monitor (o que você ouve)", |ui| {
        if theme::checkbox(ui, &mut cfg.audio.monitor_enabled, "Ouvir os sons também").changed() {
            out.rebuild = true;
        }
        if cfg.audio.monitor_enabled {
            if device_combo(ui, "monitor", &mut cfg.audio.monitor_device, info.outputs, "Saída padrão") {
                out.rebuild = true;
            }
            if gain_slider(ui, "Volume local", &mut cfg.audio.monitor_gain) {
                out.gains = true;
            }
            meter(ui, info.meters.1);
        }
    });
}

fn playback_section(ui: &mut egui::Ui, cfg: &mut Config, info: &SidebarInfo, out: &mut SidebarOut) {
    section(ui, "Reprodução", |ui| {
        if theme::checkbox(ui, &mut cfg.allow_overlap, "Permitir sons sobrepostos").changed() {
            out.save = true;
        }
        if hotkey_row(ui, "Atalho “Parar tudo”", &info.stop_label) {
            out.bind = Some(BindTarget::StopAll);
        }
        ui.label(
            RichText::new("Atalhos funcionam mesmo com o jogo aberto.")
                .color(Color32::from_gray(120))
                .size(12.0),
        );
    });
}

/// Label + clickable hotkey chip. Returns true when the chip is clicked.
fn hotkey_row(ui: &mut egui::Ui, label: &str, hotkey: &str) -> bool {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(theme::MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let chip = egui::Button::new(RichText::new(hotkey).font(theme::bold(12.5)))
                .fill(theme::BG)
                .stroke(Stroke::new(1.0_f32, theme::BORDER))
                .corner_radius(6);
            ui.add(chip).on_hover_text("Clique para alterar").clicked()
        })
        .inner
    })
    .inner
}

fn replay_section(ui: &mut egui::Ui, cfg: &mut Config, info: &SidebarInfo, out: &mut SidebarOut) {
    section(ui, "Replay", |ui| {
        if theme::checkbox(ui, &mut cfg.replay.enabled, "Gravar continuamente").changed() {
            out.rebuild = true;
        }
        if cfg.replay.enabled {
            recording_controls(ui, cfg, info, out);
        } else {
            ui.label(RichText::new("Ative para poder salvar os últimos segundos.").color(theme::MUTED).size(12.5));
        }
        ui.add_space(8.0);
        saved_list(ui, info, out);
    });
}

fn recording_controls(ui: &mut egui::Ui, cfg: &mut Config, info: &SidebarInfo, out: &mut SidebarOut) {
    if theme::checkbox(ui, &mut cfg.replay.include_mic, "Incluir minha voz").changed() {
        out.rebuild = true;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Tempo gravado").color(theme::MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("{} s", cfg.replay.length())).font(theme::bold(12.5)));
        });
    });
    cfg.replay.seconds = cfg.replay.length();
    let slider = ui.add(egui::Slider::new(&mut cfg.replay.seconds, REPLAY_SECONDS_RANGE).show_value(false));
    // Restarting the capture clears the buffer: only do it when the user lets go.
    if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
        out.rebuild = true;
    }
    if info.starting {
        status_pill(ui, false, "Iniciando…");
    } else if info.replay_recording {
        status_pill(ui, true, &format!("Gravando os últimos {} s", cfg.replay.length()));
    } else {
        status_pill(ui, false, "Não foi possível gravar");
    }
    ui.add_space(4.0);
    if hotkey_row(ui, "Salvar replay", &info.replay_save_label) {
        out.bind = Some(BindTarget::ReplaySave);
    }
    if hotkey_row(ui, "Tocar último replay", &info.replay_play_label) {
        out.bind = Some(BindTarget::ReplayPlay);
    }
    ui.add_space(6.0);
    ui.columns(2, |cols| {
        let full = |ui: &mut egui::Ui, text: &str| {
            ui.add_sized([ui.available_width(), 30.0], egui::Button::new(text).corner_radius(8)).clicked()
        };
        if full(&mut cols[0], "● Salvar agora") {
            out.replay = Some(ReplayCmd::Save);
        }
        if full(&mut cols[1], "Abrir pasta") {
            out.replay = Some(ReplayCmd::OpenFolder);
        }
    });
    ui.label(
        RichText::new("Grava o que você ouve (Discord, jogo) + sua voz.")
            .color(Color32::from_gray(120))
            .size(12.0),
    );
}

fn saved_list(ui: &mut egui::Ui, info: &SidebarInfo, out: &mut SidebarOut) {
    let count = info.replay_count;
    let text = format!("Ver gravados ({count})  →");
    if ui.add_sized([ui.available_width(), 30.0], egui::Button::new(text).corner_radius(8)).clicked() {
        out.replay = Some(ReplayCmd::ShowList);
    }
}
