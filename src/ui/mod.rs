//! Application shell: state, panels, modals and action handling.

mod pads;
mod replay_list;
mod sidebar;
mod theme;
mod titlebar;
mod trim_editor;

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Stroke};

use crate::audio::{self, Engine, Player, Replay};
use crate::config::{self as cfg, Config, Hotkey};
use crate::hotkeys::{hotkey_from_egui, HotkeyService};
use trim_editor::{TrimEditor, TrimOutcome};

const SAVE_DEBOUNCE: Duration = Duration::from_millis(600);
const TOAST_DURATION: Duration = Duration::from_secs(4);
const METER_DECAY: f32 = 0.85;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BindTarget {
    Sound(u64),
    StopAll,
    ReplaySave,
    ReplayPlay,
}

pub enum Action {
    Play(u64),
    Stop(u64),
    StopAll,
    AddFiles,
    Remove(u64),
    Rename(u64),
    Bind(BindTarget),
    ClearHotkey(BindTarget),
    Volume(u64, f32),
    Trim(u64),
    /// Drag-and-drop reorder: (sound, drop target).
    Move(u64, u64),
    /// Play a file that is not on the board (a saved replay).
    PlayFile(u64, PathBuf),
    AddFile(PathBuf),
    OpenReplays,
    ToggleOnlyMe,
    RefreshDevices,
    /// Ask to confirm, then move these replays to the Recycle Bin.
    DeleteReplays(Vec<PathBuf>),
}

enum Modal {
    None,
    Rename { id: u64, text: String },
    Bind(BindTarget),
    Trim(Box<TrimEditor>),
    ConfirmDelete(Vec<PathBuf>),
}

/// Full-width search field with a clear (✕) button while it has text.
fn search_bar(ui: &mut egui::Ui, search: &mut String, hint: &str) {
    const CLEAR_SIZE: f32 = 26.0;
    let field = egui::TextEdit::singleline(search)
        .hint_text(hint)
        .desired_width(f32::INFINITY)
        .font(theme::regular(15.0))
        .margin(egui::Margin::symmetric(14, 10));
    let resp = ui.add(field);
    if search.is_empty() {
        return;
    }
    let rect = egui::Rect::from_center_size(
        egui::pos2(resp.rect.right() - CLEAR_SIZE / 2.0 - 8.0, resp.rect.center().y),
        egui::vec2(CLEAR_SIZE, CLEAR_SIZE),
    );
    let clear = ui.put(
        rect,
        egui::Button::new(RichText::new("✕").color(theme::MUTED)).frame(false),
    );
    if clear.on_hover_text("Limpar busca").clicked() {
        search.clear();
    }
}

pub fn accent_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).font(theme::bold(14.0)).color(Color32::WHITE))
        .fill(theme::ACCENT)
        .corner_radius(10)
        .min_size(egui::vec2(0.0, 34.0))
}

/// Main area tab.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Board,
    Replays,
}

pub struct EchoPadApp {
    view: View,
    replay_selected: HashSet<PathBuf>,
    config: Config,
    player: Player,
    replay: Replay,
    engine: Engine,
    hotkeys: HotkeyService,
    outputs: Vec<String>,
    inputs: Vec<String>,
    search: String,
    modal: Modal,
    toast: Option<(String, bool, Instant)>,
    meters: (f32, f32),
    dirty_since: Option<Instant>,
}

impl EchoPadApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let (config, load_warning) = Config::load();
        let player = Player::new(config.allow_overlap);
        player.set_only_me(config.audio.only_me);
        let replay_dir = cfg::replays_dir();
        let replay = Replay::new(replay_dir, player.clone());
        let engine = Engine::start(&config.audio, &config.replay, &player, &replay);
        let hotkeys = HotkeyService::new(player.clone(), replay.clone(), cc.egui_ctx.clone());
        let mut app = Self {
            view: View::Board,
            replay_selected: HashSet::new(),
            config,
            player,
            replay,
            engine,
            hotkeys,
            outputs: Vec::new(),
            inputs: Vec::new(),
            search: String::new(),
            modal: Modal::None,
            toast: None,
            meters: (0.0, 0.0),
            dirty_since: None,
        };
        app.sync_hotkeys();
        if let Some(w) = load_warning.or_else(|| app.hotkeys.init_error.clone()) {
            app.notify(w, true);
        }
        app
    }

    /// Picks up the audio thread's report once it has opened the devices.
    fn poll_engine(&mut self) {
        let Some(ready) = self.engine.take_ready() else { return };
        self.outputs = ready.outputs;
        self.inputs = ready.inputs;
        self.player.preload(self.config.sounds.iter().map(|s| s.path.clone()).collect());
        if let Some(p) = ready.problems.into_iter().next() {
            self.notify(p, true);
        }
    }

    fn notify(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some((msg.into(), is_error, Instant::now()));
    }

    fn mark_dirty(&mut self) {
        self.dirty_since.get_or_insert_with(Instant::now);
    }

    fn sync_hotkeys(&mut self) {
        if let Some(problem) = self.hotkeys.sync(&self.config).into_iter().next() {
            self.notify(problem, true);
        }
    }

    fn flush_if_due(&mut self) {
        let due = self.dirty_since.is_some_and(|t| t.elapsed() >= SAVE_DEBOUNCE);
        if due {
            self.dirty_since = None;
            self.sync_hotkeys();
            if let Err(e) = self.config.save() {
                self.notify(format!("Não foi possível salvar: {e}"), true);
            }
        }
    }

    fn rebuild_engine(&mut self) {
        self.engine = Engine::start(&self.config.audio, &self.config.replay, &self.player, &self.replay);
        self.mark_dirty();
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let (ok, skipped): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| audio::is_supported(p));
        let added: Vec<PathBuf> = ok
            .into_iter()
            .filter(|p| self.config.add_sound(p.clone()).is_some())
            .collect();
        if !added.is_empty() {
            self.notify(format!("{} som(ns) adicionado(s)", added.len()), false);
            self.player.preload(added);
            self.mark_dirty();
        }
        if !skipped.is_empty() {
            self.notify(format!("{} arquivo(s) ignorado(s): formato não suportado", skipped.len()), true);
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Play(id) => {
                if let Some(s) = self.config.sounds.iter().find(|s| s.id == id) {
                    if let Err(e) = self.player.play(id, &s.path, s.volume, s.trim) {
                        self.player.take_error();
                        self.notify(e, true);
                    }
                }
            }
            Action::Stop(id) => self.player.stop(id),
            Action::StopAll => {
                self.player.stop_all();
                self.notify("Tudo parado", false);
            }
            Action::RefreshDevices => {
                self.rebuild_engine(); // the new engine reports fresh device lists
                self.replay.refresh();
                self.notify("Procurando dispositivos de áudio…", false);
            }
            Action::ToggleOnlyMe => {
                let on = !self.config.audio.only_me;
                self.config.audio.only_me = on;
                self.player.set_only_me(on);
                self.notify(
                    if on { "Só pra mim: seus amigos não ouvem os sons" } else { "Sons voltaram a ir para o microfone" },
                    false,
                );
                self.mark_dirty();
            }
            Action::AddFiles => {
                let picked = rfd::FileDialog::new()
                    .set_title("Escolha os sons")
                    .add_filter("Áudio", &["mp3", "wav", "ogg", "flac", "m4a", "aac"])
                    .pick_files();
                if let Some(paths) = picked {
                    self.add_paths(paths);
                }
            }
            Action::Remove(id) => {
                if let Some(pos) = self.config.sounds.iter().position(|s| s.id == id) {
                    let removed = self.config.sounds.remove(pos);
                    self.player.stop(id);
                    self.player.forget(&removed.path);
                    self.notify(format!("“{}” removido", removed.name), false);
                    self.mark_dirty();
                }
            }
            Action::Rename(id) => {
                if let Some(s) = self.config.sounds.iter().find(|s| s.id == id) {
                    self.modal = Modal::Rename { id, text: s.name.clone() };
                }
            }
            Action::Bind(target) => self.modal = Modal::Bind(target),
            Action::Trim(id) => self.open_trim_editor(id),
            Action::ClearHotkey(target) => self.set_hotkey(target, None),
            Action::PlayFile(id, path) => {
                if let Err(e) = self.player.play(id, &path, 1.0, Default::default()) {
                    self.player.take_error();
                    self.notify(e, true);
                }
            }
            Action::AddFile(path) => self.add_paths(vec![path]),
            Action::DeleteReplays(paths) => self.modal = Modal::ConfirmDelete(paths),
            Action::OpenReplays => self.replay_command(sidebar::ReplayCmd::OpenFolder),
            Action::Move(id, target) => {
                if self.config.move_sound(id, target) {
                    self.mark_dirty();
                }
            }
            Action::Volume(id, v) => {
                if let Some(s) = self.config.sound_mut(id) {
                    s.volume = v;
                    self.mark_dirty();
                }
            }
        }
    }

    fn open_trim_editor(&mut self, id: u64) {
        let Some(s) = self.config.sounds.iter().find(|s| s.id == id) else { return };
        match self.player.waveform(&s.path, trim_editor::WAVE_BUCKETS) {
            Ok((peaks, total)) => {
                let editor = TrimEditor::new(id, s.name.clone(), s.trim, peaks, total);
                self.modal = Modal::Trim(Box::new(editor));
            }
            Err(e) => self.notify(e, true),
        }
    }

    fn trim_modal(&mut self, ctx: &egui::Context) {
        let Modal::Trim(editor) = &mut self.modal else { return };
        let id = editor.id;
        let outcome = trim_editor::show(ctx, editor, self.player.progress(id));
        let Some(sound) = self.config.sounds.iter().find(|s| s.id == id).cloned() else {
            self.modal = Modal::None;
            return;
        };
        match outcome {
            TrimOutcome::Open => {}
            TrimOutcome::Preview(trim) => {
                if let Err(e) = self.player.play(id, &sound.path, sound.volume, trim) {
                    self.player.take_error();
                    self.notify(e, true);
                }
            }
            TrimOutcome::Stop => self.player.stop(id),
            TrimOutcome::Save(trim) => {
                self.player.stop(id);
                if let Some(s) = self.config.sound_mut(id) {
                    s.trim = trim;
                }
                self.notify(format!("Corte de “{}” salvo", sound.name), false);
                self.mark_dirty();
                self.modal = Modal::None;
            }
            TrimOutcome::Cancel => {
                self.player.stop(id);
                self.modal = Modal::None;
            }
        }
    }

    fn set_hotkey(&mut self, target: BindTarget, hotkey: Option<Hotkey>) {
        // A combination belongs to one action only: steal it from others.
        if let Some(hk) = &hotkey {
            for s in self.config.sounds.iter_mut().filter(|s| s.hotkey.as_ref() == Some(hk)) {
                s.hotkey = None;
            }
            for slot in [
                &mut self.config.stop_hotkey,
                &mut self.config.replay.save_hotkey,
                &mut self.config.replay.play_hotkey,
            ] {
                if slot.as_ref() == Some(hk) {
                    *slot = None;
                }
            }
        }
        match target {
            BindTarget::Sound(id) => {
                if let Some(s) = self.config.sound_mut(id) {
                    s.hotkey = hotkey;
                }
            }
            BindTarget::StopAll => self.config.stop_hotkey = hotkey,
            BindTarget::ReplaySave => self.config.replay.save_hotkey = hotkey,
            BindTarget::ReplayPlay => self.config.replay.play_hotkey = hotkey,
        }
        self.dirty_since = Some(Instant::now() - SAVE_DEBOUNCE); // apply right away
    }

    fn capture_hotkey(&mut self, ctx: &egui::Context) {
        let Modal::Bind(target) = self.modal else { return };
        let pressed = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => {
                    Some((*key, *modifiers))
                }
                _ => None,
            })
        });
        let Some((key, mods)) = pressed else { return };
        match key {
            egui::Key::Escape => self.modal = Modal::None,
            egui::Key::Backspace | egui::Key::Delete => {
                self.set_hotkey(target, None);
                self.modal = Modal::None;
            }
            _ => match hotkey_from_egui(key, mods) {
                Ok(hk) => {
                    self.notify(format!("Atalho {} definido", hk.label()), false);
                    self.set_hotkey(target, Some(hk));
                    self.modal = Modal::None;
                }
                Err(e) => self.notify(e, true),
            },
        }
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.add_paths(dropped);
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
            let screen = ctx.screen_rect();
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha(190));
            let inner = screen.shrink(24.0);
            painter.rect_stroke(inner, 18.0, Stroke::new(2.0_f32, theme::ACCENT), egui::StrokeKind::Inside);
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "Solte para adicionar à mesa",
                theme::bold(26.0),
                theme::TEXT,
            );
        }
    }

    fn bottom_bar(&mut self, ctx: &egui::Context) {
        if let Some(e) = self.player.take_error() {
            self.notify(e, true);
        }
        if let Some((msg, is_err)) = self.replay.take_status() {
            self.notify(msg, is_err);
        }
        egui::TopBottomPanel::bottom("status")
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(20, 8)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(err) = self.engine.runtime_error() {
                        ui.colored_label(theme::DANGER, format!("⚠ {err}"));
                        if ui.small_button("Reconectar").clicked() {
                            self.rebuild_engine();
                        }
                    } else if let Some((msg, is_err, _)) = &self.toast {
                        let color = if *is_err { theme::WARN } else { theme::SUCCESS };
                        ui.colored_label(color, msg);
                    } else {
                        ui.label(RichText::new("Clique com o botão direito num som para mais opções").color(theme::MUTED));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let n = self.config.sounds.len();
                        ui.label(RichText::new(format!("{n} som(ns)")).color(theme::MUTED));
                    });
                });
            });
    }

    fn side_panel(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let label = |hk: &Option<Hotkey>| hk.as_ref().map(Hotkey::label).unwrap_or_else(|| "Nenhum".into());
        let virtual_name = self.engine.virtual_name();
        let info = sidebar::SidebarInfo {
            outputs: &self.outputs,
            inputs: &self.inputs,
            virtual_name: virtual_name.as_deref(),
            mic_active: self.engine.mic_active(),
            starting: self.engine.is_starting(),
            meters: self.meters,
            stop_label: label(&self.config.stop_hotkey),
            replay_recording: self.replay.is_recording(),
            replay_count: self.replay.saved().len(),
            replay_save_label: label(&self.config.replay.save_hotkey),
            replay_play_label: label(&self.config.replay.play_hotkey),
        };
        let mut out = sidebar::SidebarOut::default();
        egui::SidePanel::left("side")
            .resizable(false)
            .exact_width(310.0)
            .frame(
                // Small right margin: the scroll bar lane sits close to the edge.
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin { left: 14, right: 5, top: 14, bottom: 14 }),
            )
            .show(ctx, |ui| out = sidebar::show(ui, &mut self.config, &info));
        if out.rebuild {
            self.rebuild_engine();
        }
        if out.gains {
            self.engine.apply_gains(&self.config.audio);
            self.mark_dirty();
        }
        if out.save {
            self.player.set_allow_overlap(self.config.allow_overlap);
            self.mark_dirty();
        }
        if let Some(target) = out.bind {
            actions.push(Action::Bind(target));
        }
        if let Some(cmd) = out.replay {
            self.replay_command(cmd);
        }
    }

    fn show_replays(&mut self) {
        self.replay.refresh();
        self.player.preload(self.replay.saved());
        self.view = View::Replays;
    }

    /// Saved replays as rows for the "Gravados" tab.
    fn replay_rows(&self) -> Vec<replay_list::Row> {
        self.replay
            .saved()
            .into_iter()
            .map(|path| replay_list::Row {
                id: replay_card_id(&path),
                label: replay_label(&path),
                on_board: self.on_board(&path),
                path,
            })
            .collect()
    }

    /// True when a board pad plays this file (deleting it would break the pad).
    fn on_board(&self, path: &std::path::Path) -> bool {
        self.config.sounds.iter().any(|s| s.path == path)
    }

    fn delete_replays(&mut self, paths: &[PathBuf]) {
        for path in paths {
            self.player.stop(replay_card_id(path));
        }
        match self.replay.delete(paths) {
            Ok(n) => {
                let text = if n == 1 { "1 replay foi para a Lixeira".into() } else { format!("{n} replays foram para a Lixeira") };
                self.notify(text, false);
            }
            Err(e) => self.notify(e, true),
        }
        self.replay_selected.clear();
    }

    fn confirm_delete_modal(&mut self, ctx: &egui::Context) {
        let Modal::ConfirmDelete(paths) = &self.modal else { return };
        let n = paths.len();
        let on_board = paths.iter().filter(|p| self.on_board(p)).count();
        let (mut confirm, mut cancel) = (false, false);
        let resp = theme::modal("confirm_delete").show(ctx, |ui| {
            ui.set_width(360.0);
            let title = if n == 1 { "Apagar 1 replay?".to_string() } else { format!("Apagar {n} replays?") };
            ui.heading(title);
            ui.add_space(8.0);
            ui.label(RichText::new("Eles vão para a Lixeira do Windows; dá para restaurar de lá.").color(theme::MUTED));
            if on_board > 0 {
                ui.add_space(10.0);
                let warn = if on_board == 1 {
                    "⚠  1 deles está na mesa e o botão vai parar de tocar.".to_string()
                } else {
                    format!("⚠  {on_board} deles estão na mesa e os botões vão parar de tocar.")
                };
                ui.label(RichText::new(warn).color(theme::WARN).font(theme::bold(13.0)));
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let delete = egui::Button::new(RichText::new("🗑  Apagar").font(theme::bold(14.0)).color(Color32::WHITE))
                    .fill(theme::DANGER)
                    .corner_radius(10)
                    .min_size(egui::vec2(0.0, 34.0));
                confirm = ui.add(delete).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter));
                cancel = ui.add(theme::secondary_button("Cancelar")).clicked();
            });
        });
        if confirm {
            let paths = paths.clone();
            self.modal = Modal::None;
            self.delete_replays(&paths);
        } else if cancel || resp.should_close() {
            self.modal = Modal::None;
        }
    }

    /// Whatever is playing: a board sound, a replay from the list, or the
    /// replay started by its hotkey.
    fn now_playing(&self) -> Option<pads::NowPlaying> {
        let board = self.config.sounds.iter().find_map(|s| {
            let progress = self.player.progress(s.id)?;
            let length = self.player.duration(&s.path).map(|d| s.trim.length(d));
            Some(pads::NowPlaying { id: s.id, name: s.name.clone(), progress, length })
        });
        let replay_file = |id: u64, path: &std::path::Path| {
            let progress = self.player.progress(id)?;
            let name = format!("Replay {}", replay_label(path));
            Some(pads::NowPlaying { id, name, progress, length: self.player.duration(path) })
        };
        board
            .or_else(|| self.replay.saved().iter().find_map(|p| replay_file(replay_card_id(p), p)))
            .or_else(|| self.replay.last().and_then(|p| replay_file(audio::REPLAY_SOUND_ID, &p)))
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let board = format!("Mesa  {}", self.config.sounds.len());
        let replays = format!("Gravados  {}", self.replay.saved().len());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (view, label) in [(View::Board, board), (View::Replays, replays)] {
                let selected = self.view == view;
                let text = RichText::new(label)
                    .font(theme::bold(13.5))
                    .color(if selected { Color32::WHITE } else { theme::MUTED });
                let button = egui::Button::new(text)
                    .fill(if selected { theme::ACCENT } else { theme::CARD })
                    .stroke(Stroke::NONE)
                    .corner_radius(20)
                    .min_size(egui::vec2(0.0, 32.0));
                if ui.add(button).clicked() && !selected {
                    match view {
                        View::Board => self.view = View::Board,
                        View::Replays => self.show_replays(),
                    }
                }
            }
        });
        ui.add_space(14.0);
    }

    fn replay_command(&mut self, cmd: sidebar::ReplayCmd) {
        use sidebar::ReplayCmd;
        match cmd {
            // Errors and successes come back through Replay::take_status.
            ReplayCmd::Save => {
                let _ = self.replay.save();
            }
            ReplayCmd::ShowList => self.show_replays(),
            ReplayCmd::OpenFolder => {
                self.replay.refresh();
                let dir = self.replay.dir().to_path_buf();
                let opened = std::fs::create_dir_all(&dir)
                    .and_then(|()| std::process::Command::new("explorer").arg(&dir).spawn().map(drop));
                if let Err(e) = opened {
                    self.notify(format!("Não consegui abrir a pasta: {e}"), true);
                }
            }
        }
    }

    fn modals(&mut self, ctx: &egui::Context) {
        self.trim_modal(ctx);
        self.confirm_delete_modal(ctx);
        match &mut self.modal {
            Modal::None | Modal::Trim(_) | Modal::ConfirmDelete(_) => {}
            Modal::Rename { id, text } => {
                let id = *id;
                let mut commit = false;
                let mut cancel = false;
                let resp = theme::modal("rename").show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.heading("Renomear som");
                    ui.add_space(14.0);
                    let field = egui::TextEdit::singleline(text)
                        .desired_width(f32::INFINITY)
                        .font(theme::regular(15.0))
                        .margin(egui::Margin::symmetric(12, 9));
                    let edit = ui.add(field);
                    edit.request_focus();
                    commit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        commit |= ui.add(accent_button("Salvar")).clicked();
                        cancel = ui.add(theme::secondary_button("Cancelar")).clicked();
                    });
                });
                let name = text.trim().to_string();
                if commit && !name.is_empty() {
                    if let Some(s) = self.config.sound_mut(id) {
                        s.name = name;
                    }
                    self.mark_dirty();
                    self.modal = Modal::None;
                } else if cancel || resp.should_close() {
                    self.modal = Modal::None;
                }
            }
            Modal::Bind(target) => {
                let what = match target {
                    BindTarget::StopAll => "Parar tudo".to_string(),
                    BindTarget::ReplaySave => "Salvar replay".to_string(),
                    BindTarget::ReplayPlay => "Tocar replay".to_string(),
                    BindTarget::Sound(id) => self
                        .config
                        .sounds
                        .iter()
                        .find(|s| s.id == *id)
                        .map(|s| s.name.clone())
                        .unwrap_or_default(),
                };
                theme::modal("bind").show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("⌨").size(36.0).color(theme::ACCENT));
                        ui.add_space(6.0);
                        ui.heading("Pressione o atalho");
                        ui.add_space(2.0);
                        ui.label(RichText::new(format!("para “{what}”")).color(theme::MUTED));
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("F1–F24 ou Ctrl/Alt/Shift + tecla\nEsc cancela  ·  Backspace remove")
                                .color(theme::MUTED)
                                .size(12.5),
                        );
                    });
                });
            }
        }
    }

    fn update_meters(&mut self) {
        let (v, m) = self.engine.take_peaks();
        self.meters = (v.max(self.meters.0 * METER_DECAY), m.max(self.meters.1 * METER_DECAY));
        if self.toast.as_ref().is_some_and(|(_, _, t)| t.elapsed() > TOAST_DURATION) {
            self.toast = None;
        }
    }
}

fn count_label(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// Stable play id for a replay card: high bit range, never a board id.
fn replay_card_id(path: &std::path::Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    (1 << 62) | (h.finish() >> 2)
}

/// "Replay 2026-12-07 20-01-33.wav" → "07/12 20:01:33"; other names unchanged.
fn replay_label(path: &std::path::Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let parsed = stem.strip_prefix("Replay ").and_then(|rest| {
        let (date, time) = rest.split_once(' ')?;
        let mut d = date.split('-');
        let (_, month, day) = (d.next()?, d.next()?, d.next()?);
        Some(format!("{day}/{month} {}", time.replace('-', ":")))
    });
    parsed.unwrap_or(stem)
}

impl eframe::App for EchoPadApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_engine();
        self.capture_hotkey(ctx);
        self.update_meters();
        let mut actions = Vec::new();
        let refreshing = self.engine.is_starting();
        titlebar::show(ctx, self.config.audio.only_me, refreshing, &mut actions);
        self.bottom_bar(ctx);
        self.side_panel(ctx, &mut actions);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::same(20)))
            .show(ctx, |ui| {
                titlebar::paint_backdrop(ui, self.player.any_playing());
                self.tabs(ui);
                let now = self.now_playing();
                let idle = match self.view {
                    View::Board => count_label(self.config.sounds.len(), "som", "sons"),
                    View::Replays => count_label(self.replay.saved().len(), "replay", "replays"),
                };
                if pads::now_playing_strip(ui, now.as_ref(), &idle, self.config.audio.only_me) {
                    if let Some(n) = &now {
                        actions.push(Action::Stop(n.id));
                    }
                }
                ui.add_space(16.0);
                let has_items = match self.view {
                    View::Board => !self.config.sounds.is_empty(),
                    View::Replays => !self.replay.saved().is_empty(),
                };
                if has_items {
                    let hint = match self.view {
                        View::Board => "🔍  Buscar sons…",
                        View::Replays => "🔍  Buscar replays…",
                    };
                    search_bar(ui, &mut self.search, hint);
                    ui.add_space(14.0);
                }
                match self.view {
                    View::Board if self.config.sounds.is_empty() => {
                        if pads::empty_state(ui) {
                            actions.push(Action::AddFiles);
                        }
                    }
                    View::Board => {
                        actions.extend(pads::grid(ui, &self.config.sounds, &self.player, &self.search));
                    }
                    View::Replays => {
                        let rows = self.replay_rows();
                        let selected = &mut self.replay_selected;
                        actions.extend(replay_list::show(ui, &rows, &self.player, selected, &self.search));
                    }
                }
            });
        self.modals(ctx);
        self.handle_drops(ctx);
        titlebar::resize_edges(ctx);
        for a in actions {
            self.apply(a);
        }
        self.flush_if_due();

        let live = self.player.any_playing() || self.engine.is_starting() || self.engine.mic_active() || self.meters.0 > 0.01;
        if live || self.dirty_since.is_some() {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if self.toast.is_some() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

impl Drop for EchoPadApp {
    fn drop(&mut self) {
        // Last chance to persist pending edits; nowhere left to report failures.
        let _ = self.config.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_label_is_short_date_and_time() {
        assert_eq!(replay_label(std::path::Path::new("C:/r/Replay 2026-12-07 20-01-33.wav")), "07/12 20:01:33");
        assert_eq!(replay_label(std::path::Path::new("C:/r/meu audio.wav")), "meu audio");
    }
}
