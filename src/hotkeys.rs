//! System-wide hotkeys: work while you are in-game or in another app.

use std::collections::HashMap;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::audio::{Player, Replay};
use crate::config::{Config, Hotkey, Trim};

#[derive(Clone)]
enum Action {
    Play { id: u64, path: PathBuf, volume: f32, trim: Trim },
    StopAll,
    SaveReplay,
    PlayReplay,
}

pub struct HotkeyService {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    actions: Arc<Mutex<HashMap<u32, Action>>>,
    pub init_error: Option<String>,
}

impl HotkeyService {
    pub fn new(player: Player, replay: Replay, ctx: egui::Context) -> Self {
        let actions: Arc<Mutex<HashMap<u32, Action>>> = Arc::default();
        let (manager, init_error) = match GlobalHotKeyManager::new() {
            Ok(m) => (Some(m), None),
            Err(e) => (None, Some(format!("Atalhos globais indisponíveis: {e}"))),
        };
        let handler_actions = actions.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
            if ev.state != HotKeyState::Pressed {
                return;
            }
            let action = handler_actions.lock().ok().and_then(|m| m.get(&ev.id).cloned());
            match action {
                // Errors are recorded by the player and surfaced in the status bar.
                Some(Action::Play { id, path, volume, trim }) => {
                    let _ = player.play(id, &path, volume, trim);
                }
                Some(Action::StopAll) => player.stop_all(),
                // Writing the WAV takes a moment: keep the event loop free.
                // Results are reported through Replay::take_status.
                Some(Action::SaveReplay) => {
                    let replay = replay.clone();
                    let ctx = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = replay.save();
                        ctx.request_repaint();
                    });
                }
                Some(Action::PlayReplay) => {
                    let _ = replay.play_last();
                }
                None => {}
            }
            ctx.request_repaint();
        }));
        Self { manager, registered: Vec::new(), actions, init_error }
    }

    /// Re-registers every hotkey from the config. Returns human-readable conflicts.
    pub fn sync(&mut self, config: &Config) -> Vec<String> {
        let Some(manager) = &self.manager else {
            return Vec::new();
        };
        for hk in self.registered.drain(..) {
            let _ = manager.unregister(hk); // stale entries are harmless
        }
        let mut map = HashMap::new();
        let mut problems = Vec::new();
        let wanted = config
            .sounds
            .iter()
            .filter_map(|s| {
                let action = Action::Play { id: s.id, path: s.path.clone(), volume: s.volume, trim: s.trim };
                s.hotkey.as_ref().map(|hk| (hk, action))
            })
            .chain(config.stop_hotkey.iter().map(|hk| (hk, Action::StopAll)))
            .chain(config.replay.save_hotkey.iter().map(|hk| (hk, Action::SaveReplay)))
            .chain(config.replay.play_hotkey.iter().map(|hk| (hk, Action::PlayReplay)));
        for (hk, action) in wanted {
            let Some(global) = to_global(hk) else { continue };
            match manager.register(global) {
                Ok(()) => {
                    map.insert(global.id(), action);
                    self.registered.push(global);
                }
                Err(_) => problems.push(format!("Atalho {} já está em uso", hk.label())),
            }
        }
        if let Ok(mut slot) = self.actions.lock() {
            *slot = map;
        }
        problems
    }
}

fn to_global(hk: &Hotkey) -> Option<HotKey> {
    let code = Code::from_str(&hk.key).ok()?;
    let mods = [
        (hk.ctrl, Modifiers::CONTROL),
        (hk.shift, Modifiers::SHIFT),
        (hk.alt, Modifiers::ALT),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .fold(Modifiers::empty(), |acc, (_, m)| acc | *m);
    Some(HotKey::new((!mods.is_empty()).then_some(mods), code))
}

const KEY_TABLE: &[(egui::Key, &str)] = {
    use egui::Key::*;
    &[
        (A, "KeyA"), (B, "KeyB"), (C, "KeyC"), (D, "KeyD"), (E, "KeyE"), (F, "KeyF"),
        (G, "KeyG"), (H, "KeyH"), (I, "KeyI"), (J, "KeyJ"), (K, "KeyK"), (L, "KeyL"),
        (M, "KeyM"), (N, "KeyN"), (O, "KeyO"), (P, "KeyP"), (Q, "KeyQ"), (R, "KeyR"),
        (S, "KeyS"), (T, "KeyT"), (U, "KeyU"), (V, "KeyV"), (W, "KeyW"), (X, "KeyX"),
        (Y, "KeyY"), (Z, "KeyZ"),
        (Num0, "Digit0"), (Num1, "Digit1"), (Num2, "Digit2"), (Num3, "Digit3"),
        (Num4, "Digit4"), (Num5, "Digit5"), (Num6, "Digit6"), (Num7, "Digit7"),
        (Num8, "Digit8"), (Num9, "Digit9"),
        (F1, "F1"), (F2, "F2"), (F3, "F3"), (F4, "F4"), (F5, "F5"), (F6, "F6"),
        (F7, "F7"), (F8, "F8"), (F9, "F9"), (F10, "F10"), (F11, "F11"), (F12, "F12"),
        (F13, "F13"), (F14, "F14"), (F15, "F15"), (F16, "F16"), (F17, "F17"),
        (F18, "F18"), (F19, "F19"), (F20, "F20"), (F21, "F21"), (F22, "F22"),
        (F23, "F23"), (F24, "F24"),
        (Insert, "Insert"), (Home, "Home"), (End, "End"), (PageUp, "PageUp"),
        (PageDown, "PageDown"), (ArrowUp, "ArrowUp"), (ArrowDown, "ArrowDown"),
        (ArrowLeft, "ArrowLeft"), (ArrowRight, "ArrowRight"), (Minus, "Minus"),
        (Equals, "Equal"), (Comma, "Comma"), (Period, "Period"), (Space, "Space"),
    ]
};

/// Converts a key press captured in the UI into a hotkey.
/// Plain letters/digits are rejected: they would hijack typing system-wide.
pub fn hotkey_from_egui(key: egui::Key, mods: egui::Modifiers) -> Result<Hotkey, String> {
    let code = KEY_TABLE
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, c)| *c)
        .ok_or("Essa tecla não pode ser usada como atalho")?;
    let has_mod = mods.ctrl || mods.alt || mods.shift;
    let is_function_key = code.len() <= 3 && code.starts_with('F');
    if !has_mod && !is_function_key {
        return Err("Use F1–F24 ou combine com Ctrl / Alt / Shift".into());
    }
    Ok(Hotkey { ctrl: mods.ctrl, shift: mods.shift, alt: mods.alt, key: code.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn function_keys_need_no_modifier() {
        let hk = hotkey_from_egui(egui::Key::F5, egui::Modifiers::NONE).unwrap();
        assert_eq!(hk.key, "F5");
        assert!(to_global(&hk).is_some());
    }

    #[test]
    fn plain_letter_is_rejected() {
        assert!(hotkey_from_egui(egui::Key::A, egui::Modifiers::NONE).is_err());
    }

    #[test]
    fn letter_with_ctrl_maps_to_code() {
        let hk = hotkey_from_egui(egui::Key::Q, egui::Modifiers::CTRL).unwrap();
        assert_eq!(hk.key, "KeyQ");
        assert!(to_global(&hk).is_some());
    }

    #[test]
    fn every_table_entry_parses_as_code() {
        for (_, code) in KEY_TABLE {
            assert!(Code::from_str(code).is_ok(), "{code}");
        }
        assert!(Code::from_str("Pause").is_ok());
    }
}
