//! Instant replay: keeps the last seconds of PC audio + mic in memory and
//! saves them to a WAV on demand; the last save can be played to everyone.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::Player;

/// Sound id used for replay playback (never collides with library ids).
pub const REPLAY_SOUND_ID: u64 = u64::MAX;

/// Fixed-size history of interleaved samples; oldest samples fall off.
pub struct Ring {
    data: VecDeque<f32>,
    rate: u32,
    cap: usize,
}

pub type SharedRing = Arc<Mutex<Ring>>;

impl Ring {
    pub fn new(rate: u32, channels: usize, seconds: u32) -> Self {
        let cap = rate as usize * channels * seconds as usize;
        Self { data: VecDeque::with_capacity(cap), rate, cap }
    }

    pub fn shared(rate: u32, channels: usize, seconds: u32) -> SharedRing {
        Arc::new(Mutex::new(Self::new(rate, channels, seconds)))
    }

    pub fn push(&mut self, samples: impl Iterator<Item = f32>) {
        for s in samples {
            if self.data.len() == self.cap {
                self.data.pop_front();
            }
            self.data.push_back(s);
        }
    }

    fn snapshot(&self) -> Option<(Vec<f32>, u32)> {
        (!self.data.is_empty()).then(|| (self.data.iter().copied().collect(), self.rate))
    }
}

/// Interleaved stereo audio ready to be written.
#[derive(Debug, PartialEq)]
pub struct Recording {
    pub stereo: Vec<f32>,
    pub rate: u32,
}

/// Mixes PC audio (stereo) with the mic (mono). Both buffers end "now", so
/// they are aligned at the end; the mic is resampled to the PC rate.
pub fn mix(pc: Option<(Vec<f32>, u32)>, mic: Option<(Vec<f32>, u32)>) -> Option<Recording> {
    match (pc, mic) {
        (None, None) => None,
        (None, Some((mic, rate))) => Some(Recording {
            stereo: mic.iter().flat_map(|s| [*s, *s]).collect(),
            rate,
        }),
        (Some((mut stereo, rate)), mic) => {
            if let Some((mic, mic_rate)) = mic {
                let frames = stereo.len() / 2;
                let ratio = mic_rate as f64 / rate as f64;
                for f in 0..frames {
                    let back = ((frames - 1 - f) as f64 * ratio) as usize;
                    let Some(idx) = mic.len().checked_sub(1 + back) else { continue };
                    stereo[2 * f] += mic[idx];
                    stereo[2 * f + 1] += mic[idx];
                }
            }
            stereo.iter_mut().for_each(|s| *s = s.clamp(-1.0, 1.0));
            Some(Recording { stereo, rate })
        }
    }
}

/// 16-bit PCM stereo WAV.
pub fn write_wav(path: &Path, rec: &Recording) -> std::io::Result<()> {
    let data_len = (rec.stereo.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes()); // stereo
    out.extend_from_slice(&rec.rate.to_le_bytes());
    out.extend_from_slice(&(rec.rate * 4).to_le_bytes()); // byte rate
    out.extend_from_slice(&4u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in &rec.stereo {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
    }
    std::fs::File::create(path)?.write_all(&out)
}

#[cfg(windows)]
fn timestamp() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        millis: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    let mut t = SystemTime::default();
    // SAFETY: GetLocalTime only writes a SYSTEMTIME (8 x u16, matching
    // `SystemTime`'s #[repr(C)] layout) into the valid pointer we pass.
    unsafe { GetLocalTime(&mut t) };
    format!(
        "{:04}-{:02}-{:02} {:02}-{:02}-{:02}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

#[cfg(not(windows))]
fn timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    secs.to_string()
}

struct ReplayInner {
    pc: Mutex<Option<SharedRing>>,
    mic: Mutex<Option<SharedRing>>,
    dir: PathBuf,
    last: Mutex<Option<PathBuf>>,
    /// Saved replays, newest first.
    saved: Mutex<Vec<PathBuf>>,
    status: Mutex<Option<(String, bool)>>,
    player: Player,
}

/// Cheap to clone; safe to use from the hotkey handler.
#[derive(Clone)]
pub struct Replay {
    inner: Arc<ReplayInner>,
}

impl Replay {
    pub fn new(dir: PathBuf, player: Player) -> Self {
        let saved = list_wavs(&dir);
        let last = saved.first().cloned();
        Self {
            inner: Arc::new(ReplayInner {
                pc: Mutex::new(None),
                mic: Mutex::new(None),
                dir,
                last: Mutex::new(last),
                saved: Mutex::new(saved),
                status: Mutex::new(None),
                player,
            }),
        }
    }

    pub fn set_sources(&self, pc: Option<SharedRing>, mic: Option<SharedRing>) {
        if let Ok(mut slot) = self.inner.pc.lock() {
            *slot = pc;
        }
        if let Ok(mut slot) = self.inner.mic.lock() {
            *slot = mic;
        }
    }

    pub fn is_recording(&self) -> bool {
        let has = |m: &Mutex<Option<SharedRing>>| m.lock().map(|s| s.is_some()).unwrap_or(false);
        has(&self.inner.pc) || has(&self.inner.mic)
    }

    pub fn dir(&self) -> &Path {
        &self.inner.dir
    }

    pub fn last(&self) -> Option<PathBuf> {
        self.inner.last.lock().ok()?.clone()
    }

    /// Saved replays, newest first.
    pub fn saved(&self) -> Vec<PathBuf> {
        self.inner.saved.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Re-reads the replays folder (files may be deleted or renamed outside the app).
    pub fn refresh(&self) {
        if let Ok(mut slot) = self.inner.saved.lock() {
            *slot = list_wavs(&self.inner.dir);
        }
    }

    /// Moves saved replays to the Recycle Bin. Only files inside the replays
    /// folder are touched. Returns how many were removed.
    pub fn delete(&self, paths: &[PathBuf]) -> Result<usize, String> {
        let ours: Vec<PathBuf> = paths
            .iter()
            .filter(|p| p.parent() == Some(self.inner.dir.as_path()) && p.exists())
            .cloned()
            .collect();
        for path in &ours {
            self.inner.player.forget(path);
        }
        let result = if ours.is_empty() { Ok(()) } else { move_to_recycle_bin(&ours) };
        self.refresh();
        if let Ok(mut last) = self.inner.last.lock() {
            if last.as_ref().is_some_and(|p| !p.exists()) {
                *last = self.saved().first().cloned();
            }
        }
        result.map(|()| ours.len()).map_err(|e| format!("Não consegui apagar: {e}"))
    }

    /// Message for the UI (text, is_error) from the latest save/play.
    pub fn take_status(&self) -> Option<(String, bool)> {
        self.inner.status.lock().ok()?.take()
    }

    fn report(&self, msg: String, is_error: bool) {
        if let Ok(mut slot) = self.inner.status.lock() {
            *slot = Some((msg, is_error));
        }
    }

    fn snapshot(source: &Mutex<Option<SharedRing>>) -> Option<(Vec<f32>, u32)> {
        let ring = source.lock().ok()?.clone()?;
        let guard = ring.lock().ok()?;
        guard.snapshot()
    }

    /// Writes the buffered audio to a new WAV and remembers it as the last replay.
    pub fn save(&self) -> Result<PathBuf, String> {
        let result = self.try_save();
        match &result {
            Ok(path) => {
                let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                self.report(format!("Replay salvo: {name}"), false);
            }
            Err(e) => self.report(e.clone(), true),
        }
        result
    }

    fn try_save(&self) -> Result<PathBuf, String> {
        let pc = Self::snapshot(&self.inner.pc);
        let mic = Self::snapshot(&self.inner.mic);
        let rec = mix(pc, mic).ok_or("Nada gravado ainda: ative o replay e espere alguns segundos")?;
        std::fs::create_dir_all(&self.inner.dir)
            .map_err(|e| format!("Não consegui criar a pasta de replays: {e}"))?;
        let path = self.inner.dir.join(format!("Replay {}.wav", timestamp()));
        write_wav(&path, &rec).map_err(|e| format!("Não consegui salvar o replay: {e}"))?;
        if let Ok(mut slot) = self.inner.last.lock() {
            *slot = Some(path.clone());
        }
        if let Ok(mut slot) = self.inner.saved.lock() {
            slot.insert(0, path.clone());
        }
        Ok(path)
    }

    /// Plays the last saved replay through every output (virtual cable + monitor).
    pub fn play_last(&self) -> Result<(), String> {
        match self.last() {
            Some(path) => self.play(&path),
            None => {
                self.report("Nenhum replay salvo ainda".into(), true);
                Err("Nenhum replay salvo ainda".into())
            }
        }
    }

    /// Plays a saved replay through every output (virtual cable + monitor).
    pub fn play(&self, path: &Path) -> Result<(), String> {
        let result = Some(path)
            .filter(|p| p.exists())
            .ok_or_else(|| "Esse replay não existe mais".to_string())
            .and_then(|path| self.inner.player.play(REPLAY_SOUND_ID, path, 1.0, Default::default()));
        if let Err(e) = &result {
            self.report(e.clone(), true);
        }
        result
    }
}

/// Sends files to the Recycle Bin (recoverable), without Explorer dialogs.
#[cfg(windows)]
fn move_to_recycle_bin(paths: &[PathBuf]) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    struct ShFileOpStruct {
        hwnd: *mut c_void,
        func: u32,
        from: *const u16,
        to: *const u16,
        flags: u16,
        any_aborted: i32,
        name_mappings: *mut c_void,
        progress_title: *const u16,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHFileOperationW(op: *mut ShFileOpStruct) -> i32;
    }
    const FO_DELETE: u32 = 3;
    const FOF_SILENT: u16 = 0x4;
    const FOF_NOCONFIRMATION: u16 = 0x10;
    const FOF_ALLOWUNDO: u16 = 0x40;
    const FOF_NOERRORUI: u16 = 0x400;

    // Double-NUL-terminated list of absolute paths.
    let mut from: Vec<u16> = Vec::new();
    for path in paths {
        let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
        from.extend(absolute.as_os_str().encode_wide());
        from.push(0);
    }
    from.push(0);
    let mut op = ShFileOpStruct {
        hwnd: std::ptr::null_mut(),
        func: FO_DELETE,
        from: from.as_ptr(),
        to: std::ptr::null(),
        flags: FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI,
        any_aborted: 0,
        name_mappings: std::ptr::null_mut(),
        progress_title: std::ptr::null(),
    };
    // SAFETY: `op` matches SHFILEOPSTRUCTW's 64-bit layout; `from` is a valid
    // double-NUL-terminated UTF-16 buffer that outlives the call; other
    // pointers are null, which the API accepts for FO_DELETE.
    let code = unsafe { SHFileOperationW(&mut op) };
    match (code, op.any_aborted) {
        (0, 0) => Ok(()),
        (0, _) => Err("Exclusão cancelada".into()),
        (code, _) => Err(format!("o Windows recusou (código {code})")),
    }
}

#[cfg(not(windows))]
fn move_to_recycle_bin(paths: &[PathBuf]) -> Result<(), String> {
    paths.iter().try_for_each(|p| std::fs::remove_file(p).map_err(|e| e.to_string()))
}

/// WAV files in `dir`, newest first.
fn list_wavs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")))
        .map(|e| (e.metadata().and_then(|m| m.modified()).ok(), e.path()))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_only_the_newest_samples() {
        let mut ring = Ring::new(2, 1, 2); // capacity 4
        ring.push([1.0, 2.0, 3.0, 4.0, 5.0, 6.0].into_iter());
        assert_eq!(ring.snapshot(), Some((vec![3.0, 4.0, 5.0, 6.0], 2)));
        assert_eq!(Ring::new(8, 2, 1).snapshot(), None);
    }

    #[test]
    fn mix_needs_some_audio() {
        assert_eq!(mix(None, None), None);
    }

    #[test]
    fn mic_only_becomes_stereo() {
        let rec = mix(None, Some((vec![0.1, 0.2], 16_000))).unwrap();
        assert_eq!(rec, Recording { stereo: vec![0.1, 0.1, 0.2, 0.2], rate: 16_000 });
    }

    #[test]
    fn mic_is_aligned_to_the_end_of_pc_audio() {
        // 3 PC frames, 2 mic samples at the same rate: mic covers the last 2 frames.
        let pc = vec![0.0; 6];
        let rec = mix(Some((pc, 48_000)), Some((vec![0.25, 0.5], 48_000))).unwrap();
        assert_eq!(rec.stereo, vec![0.0, 0.0, 0.25, 0.25, 0.5, 0.5]);
    }

    #[test]
    fn mix_clamps_and_resamples_mic() {
        let pc = vec![0.9; 8]; // 4 frames @ 48k
        let mic = vec![0.5, 0.5]; // 2 samples @ 24k → covers all 4 frames
        let rec = mix(Some((pc, 48_000)), Some((mic, 24_000))).unwrap();
        assert!(rec.stereo.iter().all(|s| (*s - 1.0).abs() < 1e-6));
    }

    #[test]
    fn delete_moves_only_files_inside_the_replays_folder() {
        let dir = std::env::temp_dir().join("echopad-replay-delete-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let inside = dir.join("Replay a.wav");
        let outside = std::env::temp_dir().join("echopad-outside.wav");
        let rec = Recording { stereo: vec![0.0; 4], rate: 8_000 };
        write_wav(&inside, &rec).unwrap();
        write_wav(&outside, &rec).unwrap();
        let replay = Replay::new(dir.clone(), Player::default());
        assert_eq!(replay.saved(), vec![inside.clone()]);

        let removed = replay.delete(&[inside.clone(), outside.clone()]).unwrap();

        assert_eq!(removed, 1);
        assert!(!inside.exists());
        assert!(outside.exists(), "files outside the folder are never touched");
        assert!(replay.saved().is_empty());
        assert_eq!(replay.last(), None);
        let _ = std::fs::remove_file(outside);
    }

    #[test]
    fn wav_roundtrips_through_the_decoder() {
        let dir = std::env::temp_dir().join("echopad-replay-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.wav");
        let rec = Recording { stereo: vec![0.5; 48_000 * 2 / 10], rate: 48_000 };
        write_wav(&path, &rec).unwrap();
        let decoded = super::super::decode::decode_file(&path, 48_000).unwrap();
        assert_eq!(decoded.len(), rec.stereo.len());
        assert!((decoded[10] - 0.5).abs() < 0.01);
        assert_eq!(list_wavs(&dir).first(), Some(&path));
        assert!(list_wavs(&dir.join("nao-existe")).is_empty());
    }
}
