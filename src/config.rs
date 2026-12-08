//! Persistent settings + sound library (JSON in the user's config dir).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// `keyboard_types::Code` name, e.g. "F1", "KeyA", "Digit3".
    pub key: String,
}

impl Hotkey {
    pub fn label(&self) -> String {
        let key = self
            .key
            .strip_prefix("Key")
            .or_else(|| self.key.strip_prefix("Digit"))
            .unwrap_or(&self.key);
        [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")]
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, name)| *name)
            .chain(std::iter::once(key))
            .collect::<Vec<_>>()
            .join("+")
    }
}

/// Part of a file to play, in seconds. `end: None` = until the end.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Trim {
    pub start: f32,
    pub end: Option<f32>,
}

impl Trim {
    /// Smallest piece that can be kept, so a trim never becomes empty.
    pub const MIN_LENGTH: f32 = 0.05;

    pub fn is_set(&self) -> bool {
        self.start > 0.0 || self.end.is_some()
    }

    /// (start, end) in seconds, clamped to a file of `total` seconds.
    pub fn bounds(&self, total: f32) -> (f32, f32) {
        let total = total.max(0.0);
        let end = self.end.unwrap_or(total).clamp(0.0, total);
        let start = self.start.clamp(0.0, (end - Self::MIN_LENGTH).max(0.0));
        (start, end.max(start))
    }

    pub fn length(&self, total: f32) -> f32 {
        let (start, end) = self.bounds(total);
        end - start
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Sound {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    #[serde(default = "one")]
    pub volume: f32,
    #[serde(default)]
    pub hotkey: Option<Hotkey>,
    #[serde(default)]
    pub trim: Trim,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AudioSettings {
    /// None = auto-detect a virtual cable.
    pub virtual_device: Option<String>,
    /// None = system default output.
    pub monitor_device: Option<String>,
    pub monitor_enabled: bool,
    /// None = system default input.
    pub input_device: Option<String>,
    /// Mix your real mic into the virtual cable so the call still hears you.
    pub passthrough: bool,
    /// "Só pra mim": play sounds only on the monitor, not into the mic.
    pub only_me: bool,
    pub virtual_gain: f32,
    pub monitor_gain: f32,
    pub mic_gain: f32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            virtual_device: None,
            monitor_device: None,
            monitor_enabled: true,
            input_device: None,
            passthrough: true,
            only_me: false,
            virtual_gain: 1.0,
            monitor_gain: 0.6,
            mic_gain: 1.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ReplaySettings {
    /// Keep recording the last seconds of audio in memory.
    pub enabled: bool,
    /// Record your mic together with the PC audio.
    pub include_mic: bool,
    /// How many seconds are kept (clamped to `REPLAY_SECONDS_RANGE`).
    pub seconds: u32,
    pub save_hotkey: Option<Hotkey>,
    pub play_hotkey: Option<Hotkey>,
}

impl Default for ReplaySettings {
    fn default() -> Self {
        Self { enabled: true, include_mic: true, seconds: 10, save_hotkey: None, play_hotkey: None }
    }
}

/// Allowed replay lengths, in seconds.
pub const REPLAY_SECONDS_RANGE: std::ops::RangeInclusive<u32> = 5..=120;

impl ReplaySettings {
    /// Recording length, never outside the allowed range (even if the JSON was edited).
    pub fn length(&self) -> u32 {
        self.seconds.clamp(*REPLAY_SECONDS_RANGE.start(), *REPLAY_SECONDS_RANGE.end())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub sounds: Vec<Sound>,
    pub audio: AudioSettings,
    pub replay: ReplaySettings,
    pub allow_overlap: bool,
    pub stop_hotkey: Option<Hotkey>,
    pub next_id: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            sounds: Vec::new(),
            audio: AudioSettings::default(),
            replay: ReplaySettings::default(),
            allow_overlap: true,
            stop_hotkey: Some(Hotkey {
                ctrl: false,
                shift: false,
                alt: false,
                key: "Pause".into(),
            }),
            next_id: 1,
        }
    }
}

fn one() -> f32 {
    1.0
}

/// Folder next to the exe that switches the app to portable mode.
const PORTABLE_DIR: &str = "dados";

/// Portable mode (a `dados` folder beside the exe) keeps everything with the
/// exe; otherwise settings live in %APPDATA%\EchoPad.
pub fn data_dir() -> Option<PathBuf> {
    portable_dir().or_else(|| dirs::config_dir().map(|d| d.join("EchoPad")))
}

fn portable_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(PORTABLE_DIR)))
        .filter(|dir| dir.is_dir())
}

/// Where saved replays go: beside the exe in portable mode, otherwise in
/// Documents\EchoPad\Gravações so they are easy to find.
pub fn replays_dir() -> PathBuf {
    let installed = || dirs::document_dir().map(|d| d.join("EchoPad").join("Gravações"));
    portable_dir()
        .map(|d| d.join("replays"))
        .or_else(installed)
        .or_else(|| data_dir().map(|d| d.join("replays")))
        .unwrap_or_else(|| std::env::temp_dir().join("EchoPad replays"))
}

fn config_path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("config.json"))
}

impl Config {
    /// Loads the config. On a corrupt file, returns defaults plus a warning.
    pub fn load() -> (Self, Option<String>) {
        let Some(path) = config_path() else {
            return (Self::default(), None);
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Self::default(), None),
            Err(e) => (Self::default(), Some(format!("Não consegui ler a configuração: {e}"))),
        }
    }

    fn parse(text: &str) -> (Self, Option<String>) {
        match serde_json::from_str::<Self>(text) {
            Ok(mut cfg) => {
                let max_id = cfg.sounds.iter().map(|s| s.id).max().unwrap_or(0);
                cfg.next_id = cfg.next_id.max(max_id + 1);
                (cfg, None)
            }
            Err(e) => (Self::default(), Some(format!("Configuração inválida, usando padrão: {e}"))),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_path().ok_or("Pasta de configuração indisponível")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    pub fn add_sound(&mut self, path: PathBuf) -> Option<u64> {
        if self.sounds.iter().any(|s| s.path == path) {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().replace(['_', '-'], " "))
            .unwrap_or_else(|| "Som".into());
        self.sounds.push(Sound { id, name, path, volume: 1.0, hotkey: None, trim: Trim::default() });
        Some(id)
    }

    /// Moves sound `id` to where `target` is (after it when moving forward,
    /// before it when moving back). Returns false if either id is unknown.
    pub fn move_sound(&mut self, id: u64, target: u64) -> bool {
        let pos = |cfg: &Self, id| cfg.sounds.iter().position(|s| s.id == id);
        let (Some(from), Some(to)) = (pos(self, id), pos(self, target)) else { return false };
        let sound = self.sounds.remove(from);
        self.sounds.insert(to, sound);
        true
    }

    pub fn sound_mut(&mut self, id: u64) -> Option<&mut Sound> {
        self.sounds.iter_mut().find(|s| s.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_label_strips_prefixes() {
        let hk = Hotkey { ctrl: true, shift: true, alt: false, key: "KeyA".into() };
        assert_eq!(hk.label(), "Ctrl+Shift+A");
        let hk = Hotkey { ctrl: false, shift: false, alt: true, key: "Digit3".into() };
        assert_eq!(hk.label(), "Alt+3");
    }

    #[test]
    fn add_sound_dedupes_and_names_from_file() {
        let mut cfg = Config::default();
        let id = cfg.add_sound(PathBuf::from("C:/sons/bruh_sound-effect.mp3"));
        assert_eq!(id, Some(1));
        assert_eq!(cfg.sounds[0].name, "bruh sound effect");
        assert_eq!(cfg.add_sound(PathBuf::from("C:/sons/bruh_sound-effect.mp3")), None);
    }

    #[test]
    fn roundtrip_and_repairs_next_id() {
        let mut cfg = Config::default();
        cfg.add_sound(PathBuf::from("a.wav"));
        cfg.add_sound(PathBuf::from("b.wav"));
        cfg.next_id = 0;
        let json = serde_json::to_string(&cfg).unwrap();
        let (back, warn) = Config::parse(&json);
        assert!(warn.is_none());
        assert_eq!(back.sounds.len(), 2);
        assert_eq!(back.next_id, 3);
    }

    #[test]
    fn trim_bounds_are_clamped_to_the_file() {
        assert_eq!(Trim::default().bounds(3.0), (0.0, 3.0));
        assert_eq!(Trim { start: 1.0, end: Some(2.0) }.bounds(3.0), (1.0, 2.0));
        assert_eq!(Trim { start: 0.0, end: Some(9.0) }.bounds(3.0), (0.0, 3.0));
        let (start, end) = Trim { start: 2.9, end: Some(1.0) }.bounds(3.0);
        assert!(start < end, "never empty: {start}..{end}");
        assert!((Trim { start: 0.5, end: None }.length(2.0) - 1.5).abs() < 1e-6);
    }

    #[test]
    fn old_sounds_load_without_trim() {
        let (cfg, _) = Config::parse(r#"{"sounds":[{"id":1,"name":"x","path":"x.mp3"}]}"#);
        assert!(!cfg.sounds[0].trim.is_set());
    }

    #[test]
    fn replay_length_defaults_to_10_and_is_clamped() {
        assert_eq!(ReplaySettings::default().length(), 10);
        let (cfg, _) = Config::parse(r#"{"replay":{"seconds":9999}}"#);
        assert_eq!(cfg.replay.length(), 120);
        let (cfg, _) = Config::parse(r#"{"replay":{"seconds":0}}"#);
        assert_eq!(cfg.replay.length(), 5);
    }

    #[test]
    fn move_sound_reorders_both_directions() {
        let mut cfg = Config::default();
        for name in ["a", "b", "c", "d"] {
            cfg.add_sound(PathBuf::from(format!("{name}.wav")));
        }
        let order = |cfg: &Config| cfg.sounds.iter().map(|s| s.id).collect::<Vec<_>>();
        assert!(cfg.move_sound(1, 3)); // forward: lands after "c"
        assert_eq!(order(&cfg), vec![2, 3, 1, 4]);
        assert!(cfg.move_sound(4, 2)); // back: lands before "b"
        assert_eq!(order(&cfg), vec![4, 2, 3, 1]);
        assert!(!cfg.move_sound(4, 99));
    }

    #[test]
    fn corrupt_json_falls_back_to_default() {
        let (cfg, warn) = Config::parse("{ not json");
        assert!(cfg.sounds.is_empty());
        assert!(warn.is_some());
    }

    #[test]
    fn missing_fields_use_defaults() {
        let (cfg, _) = Config::parse(r#"{"sounds":[{"id":5,"name":"x","path":"x.mp3"}]}"#);
        assert_eq!(cfg.sounds[0].volume, 1.0);
        assert!(cfg.audio.passthrough);
        assert_eq!(cfg.next_id, 6);
    }
}
