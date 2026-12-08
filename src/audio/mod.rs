//! Audio engine: a thread-safe `Player` (used by the UI and global hotkeys)
//! and an `Engine` that owns the cpal streams (UI thread only).

mod decode;
mod devices;
mod mixer;
mod replay;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

pub use decode::is_supported;
use devices::ErrorSink;
pub use devices::{default_output_name, input_names, output_names};
use devices::MicFeeds;
use mixer::{Clip, MicBuffer, OutputState};
pub use replay::{Replay, REPLAY_SOUND_ID};
use replay::SharedRing;

use crate::config::{AudioSettings, ReplaySettings, Trim};

#[derive(Clone)]
struct OutputHandle {
    state: Arc<Mutex<OutputState>>,
    rate: u32,
    /// The virtual cable (what the voice app hears), as opposed to your monitor.
    is_virtual: bool,
}

#[derive(Default)]
struct PlayerInner {
    outputs: Mutex<Vec<OutputHandle>>,
    cache: Mutex<HashMap<(PathBuf, u32), Clip>>,
    durations: Mutex<HashMap<PathBuf, f32>>,
    failed: Mutex<HashMap<PathBuf, String>>,
    allow_overlap: AtomicBool,
    /// "Só pra mim": sounds skip the virtual cable.
    only_me: AtomicBool,
    last_error: Mutex<Option<String>>,
}

/// Cheap to clone; safe to call from any thread.
#[derive(Clone, Default)]
pub struct Player {
    inner: Arc<PlayerInner>,
}

impl Player {
    pub fn new(allow_overlap: bool) -> Self {
        let player = Self::default();
        player.set_allow_overlap(allow_overlap);
        player
    }

    pub fn set_allow_overlap(&self, allow: bool) {
        self.inner.allow_overlap.store(allow, Ordering::Relaxed);
    }

    pub fn only_me(&self) -> bool {
        self.inner.only_me.load(Ordering::Relaxed)
    }

    /// Turning it on also silences what is already playing for your friends.
    pub fn set_only_me(&self, on: bool) {
        self.inner.only_me.store(on, Ordering::Relaxed);
        if on {
            for o in self.outputs().iter().filter(|o| o.is_virtual) {
                if let Ok(mut st) = o.state.lock() {
                    st.stop_all();
                }
            }
        }
    }

    fn outputs(&self) -> Vec<OutputHandle> {
        self.inner.outputs.lock().map(|o| o.clone()).unwrap_or_default()
    }

    /// Swaps in a new set of outputs. The old ones are silenced first: if a
    /// driver is slow to close them they would otherwise keep playing out of
    /// reach of "Parar tudo".
    fn set_outputs(&self, outputs: Vec<OutputHandle>) {
        let old = match self.inner.outputs.lock() {
            Ok(mut slot) => std::mem::replace(&mut *slot, outputs),
            Err(_) => return,
        };
        silence(&old);
    }

    /// Plays a sound on every output. Restarts it if it is already playing.
    pub fn play(&self, sound_id: u64, path: &Path, volume: f32, trim: Trim) -> Result<(), String> {
        let result = self.try_play(sound_id, path, volume, trim);
        if let Err(e) = &result {
            self.report_error(e.clone());
        }
        result
    }

    fn try_play(&self, sound_id: u64, path: &Path, volume: f32, trim: Trim) -> Result<(), String> {
        let only_me = self.only_me();
        let outputs: Vec<OutputHandle> =
            self.outputs().into_iter().filter(|o| !(only_me && o.is_virtual)).collect();
        if outputs.is_empty() {
            return Err(if only_me {
                "“Só pra mim” está ligado: ative o Monitor para ouvir os sons".into()
            } else {
                "Nenhum dispositivo de saída ativo".into()
            });
        }
        let clips = outputs
            .iter()
            .map(|o| self.clip(path, o.rate))
            .collect::<Result<Vec<_>, _>>()?;
        let overlap = self.inner.allow_overlap.load(Ordering::Relaxed);
        for (out, clip) in outputs.iter().zip(clips) {
            let mut st = out.state.lock().map_err(|_| "Mixer indisponível".to_string())?;
            if overlap {
                st.stop(sound_id);
            } else {
                st.stop_all();
            }
            let range = trim_range(trim, out.rate, clip.len());
            st.add_voice_range(sound_id, clip, volume, range);
        }
        Ok(())
    }

    pub fn stop(&self, sound_id: u64) {
        for o in self.outputs() {
            if let Ok(mut st) = o.state.lock() {
                st.stop(sound_id);
            }
        }
    }

    pub fn stop_all(&self) {
        silence(&self.outputs());
    }

    pub fn progress(&self, sound_id: u64) -> Option<f32> {
        self.outputs()
            .iter()
            .find_map(|o| o.state.lock().ok().and_then(|st| st.progress(sound_id)))
    }

    pub fn any_playing(&self) -> bool {
        self.outputs()
            .iter()
            .any(|o| o.state.lock().map(|s| s.is_playing()).unwrap_or(false))
    }

    pub fn duration(&self, path: &Path) -> Option<f32> {
        self.inner.durations.lock().ok()?.get(path).copied()
    }

    pub fn failure(&self, path: &Path) -> Option<String> {
        self.inner.failed.lock().ok()?.get(path).cloned()
    }

    pub fn take_error(&self) -> Option<String> {
        self.inner.last_error.lock().ok()?.take()
    }

    fn report_error(&self, msg: String) {
        if let Ok(mut slot) = self.inner.last_error.lock() {
            *slot = Some(msg);
        }
    }

    fn record_failure(&self, path: &Path, error: Option<String>) {
        if let Ok(mut f) = self.inner.failed.lock() {
            match error {
                Some(e) => f.insert(path.to_path_buf(), e),
                None => f.remove(path),
            };
        }
    }

    /// Decoded clip for `path` at `rate`, from cache or freshly decoded.
    fn clip(&self, path: &Path, rate: u32) -> Result<Clip, String> {
        let key = (path.to_path_buf(), rate);
        if let Some(clip) = self.inner.cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
            return Ok(clip);
        }
        let samples = decode::decode_file(path, rate).inspect_err(|e| {
            self.record_failure(path, Some(e.clone()));
        })?;
        let seconds = samples.len() as f32 / decode::CHANNELS as f32 / rate as f32;
        let clip: Clip = Arc::new(samples);
        if let Ok(mut c) = self.inner.cache.lock() {
            c.insert(key, clip.clone());
        }
        if let Ok(mut d) = self.inner.durations.lock() {
            d.insert(path.to_path_buf(), seconds);
        }
        self.record_failure(path, None);
        Ok(clip)
    }

    /// Peak level of `buckets` equal slices of the file (0..=1), plus its length
    /// in seconds. Used to draw the trim editor's waveform.
    pub fn waveform(&self, path: &Path, buckets: usize) -> Result<(Vec<f32>, f32), String> {
        let rate = self.outputs().first().map(|o| o.rate).unwrap_or(48_000);
        let clip = self.clip(path, rate)?;
        let seconds = clip.len() as f32 / decode::CHANNELS as f32 / rate as f32;
        Ok((peaks(&clip, buckets), seconds))
    }

    /// Drops cached audio for a file (after removing it from the library).
    pub fn forget(&self, path: &Path) {
        if let Ok(mut c) = self.inner.cache.lock() {
            c.retain(|(p, _), _| p != path);
        }
    }

    /// Decodes files in the background so the first play is instant.
    pub fn preload(&self, paths: Vec<PathBuf>) {
        let player = self.clone();
        std::thread::spawn(move || {
            let rates: Vec<u32> = player.outputs().iter().map(|o| o.rate).collect();
            for path in &paths {
                for &rate in &rates {
                    // Failures are recorded in `failed` and shown on the pad.
                    let _ = player.clip(path, rate);
                }
            }
        });
    }
}

/// Mixers of the open outputs, shared with the UI for gains and meters.
#[derive(Default)]
struct Started {
    virtual_state: Option<Arc<Mutex<OutputState>>>,
    monitor_state: Option<Arc<Mutex<OutputState>>>,
    virtual_name: Option<String>,
    mic_active: bool,
}

impl Started {
    fn apply_gains(&self, settings: &AudioSettings) {
        if let Some(Ok(mut st)) = self.virtual_state.as_ref().map(|s| s.lock()) {
            st.gain = settings.virtual_gain;
            st.mic_gain = settings.mic_gain;
        }
        if let Some(Ok(mut st)) = self.monitor_state.as_ref().map(|s| s.lock()) {
            st.gain = settings.monitor_gain;
        }
    }
}

/// Everything `open_devices` produced. Streams are not `Send`: they stay on
/// the audio thread that created them.
struct Opened {
    streams: Vec<cpal::Stream>,
    captures: Vec<StreamThread>,
    handles: Vec<OutputHandle>,
    pc_history: Option<SharedRing>,
    mic_history: Option<SharedRing>,
    state: Started,
    problems: Vec<String>,
}

/// Reported once when the audio thread has finished opening devices.
pub struct EngineReady {
    pub problems: Vec<String>,
    pub outputs: Vec<String>,
    pub inputs: Vec<String>,
}

/// Stops every voice on these outputs.
fn silence(outputs: &[OutputHandle]) {
    for o in outputs {
        if let Ok(mut st) = o.state.lock() {
            st.stop_all();
        }
    }
}

/// Opens every device on a dedicated thread that also owns the streams, so a
/// hung Windows audio driver can never freeze the window.
pub struct Engine {
    _stop: mpsc::Sender<()>,
    started: Arc<Mutex<Option<Started>>>,
    ready: Arc<Mutex<Option<EngineReady>>>,
    runtime_error: ErrorSink,
}

impl Engine {
    pub fn start(
        settings: &AudioSettings,
        replay_settings: &ReplaySettings,
        player: &Player,
        replay: &Replay,
    ) -> Self {
        let runtime_error: ErrorSink = Arc::default();
        let started: Arc<Mutex<Option<Started>>> = Arc::default();
        let ready: Arc<Mutex<Option<EngineReady>>> = Arc::default();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (settings, replay_settings) = (settings.clone(), replay_settings.clone());
        let (player, replay) = (player.clone(), replay.clone());
        let (errors, started_slot, ready_slot) = (runtime_error.clone(), started.clone(), ready.clone());
        std::thread::spawn(move || {
            let opened = open_devices(&settings, &replay_settings, &errors);
            // Replaced while opening: a newer engine owns the player now.
            if let Err(mpsc::TryRecvError::Disconnected) = stop_rx.try_recv() {
                return;
            }
            opened.state.apply_gains(&settings);
            let retired = opened.handles.clone();
            player.set_outputs(opened.handles);
            replay.set_sources(opened.pc_history, opened.mic_history);
            let report = EngineReady { problems: opened.problems, outputs: output_names(), inputs: input_names() };
            if let Ok(mut slot) = started_slot.lock() {
                *slot = Some(opened.state);
            }
            if let Ok(mut slot) = ready_slot.lock() {
                *slot = Some(report);
            }
            let _ = stop_rx.recv(); // until the Engine is dropped
            // Mute before closing: some drivers take seconds (or hang) to close.
            silence(&retired);
            drop(opened.captures);
            drop(opened.streams);
        });
        Self { _stop: stop_tx, started, ready, runtime_error }
    }

    /// The startup report, once (None while still opening devices).
    pub fn take_ready(&self) -> Option<EngineReady> {
        self.ready.lock().ok()?.take()
    }

    fn with_started<R>(&self, f: impl FnOnce(&Started) -> R) -> Option<R> {
        self.started.lock().ok()?.as_ref().map(f)
    }

    pub fn is_starting(&self) -> bool {
        self.with_started(|_| ()).is_none()
    }

    pub fn virtual_name(&self) -> Option<String> {
        self.with_started(|s| s.virtual_name.clone()).flatten()
    }

    pub fn mic_active(&self) -> bool {
        self.with_started(|s| s.mic_active).unwrap_or(false)
    }

    pub fn apply_gains(&self, settings: &AudioSettings) {
        self.with_started(|s| s.apply_gains(settings));
    }

    /// (virtual mic peak, monitor peak) since the last call.
    pub fn take_peaks(&self) -> (f32, f32) {
        let peak = |s: &Option<Arc<Mutex<OutputState>>>| {
            s.as_ref()
                .and_then(|s| s.lock().ok().map(|mut s| s.take_peak()))
                .unwrap_or(0.0)
        };
        self.with_started(|s| (peak(&s.virtual_state), peak(&s.monitor_state))).unwrap_or((0.0, 0.0))
    }

    pub fn runtime_error(&self) -> Option<String> {
        self.runtime_error.lock().ok()?.clone()
    }
}

fn open_devices(settings: &AudioSettings, replay_settings: &ReplaySettings, runtime_error: &ErrorSink) -> Opened {
    {
        let runtime_error = runtime_error.clone();
        let mut problems = Vec::new();
        let mut streams = Vec::new();
        let mut captures = Vec::new();
        let mut handles = Vec::new();

        let names = output_names();
        let wanted_virtual = settings
            .virtual_device
            .clone()
            .filter(|n| names.contains(n))
            .or_else(|| devices::guess_virtual_cable(&names));

        // What you hear: the monitor device, or the system default output.
        let listening_device = settings
            .monitor_device
            .clone()
            .filter(|n| names.contains(n))
            .or_else(default_output_name);
        // Start the PC-audio capture now so it opens while we wait for the mic.
        let pending_loopback = replay_settings
            .enabled
            .then(|| open_loopback(listening_device.clone(), replay_settings.length(), &runtime_error));

        let replay_mic = replay_settings.enabled && replay_settings.include_mic;
        let mut mic_active = false;
        let mut mic_live = None;
        let mut mic_history = None;
        if (settings.passthrough && wanted_virtual.is_some()) || replay_mic {
            let history = replay_mic.then_some(replay_settings.length());
            match open_mic(settings.input_device.clone(), &runtime_error, history).and_then(Pending::wait) {
                Ok((capture, feeds)) => {
                    captures.push(capture);
                    mic_active = true;
                    mic_live = Some(feeds.live);
                    mic_history = feeds.history;
                }
                Err(e) => problems.push(format!("Seu microfone: {e}")),
            }
        }

        let mut virtual_state = None;
        let mut virtual_name = None;
        if let Some(name) = wanted_virtual {
            let mic = mic_live.filter(|_| settings.passthrough);
            match open_output(Some(&name), mic, true, &runtime_error) {
                Ok((stream, handle)) => {
                    streams.push(stream);
                    virtual_state = Some(handle.state.clone());
                    virtual_name = Some(name);
                    handles.push(handle);
                }
                Err(e) => problems.push(format!("Microfone virtual: {e}")),
            }
        }

        let mut monitor_state = None;
        if settings.monitor_enabled {
            let wanted = listening_device.clone();
            if wanted.is_some() && wanted == virtual_name {
                problems.push("O monitor não pode ser o mesmo cabo virtual".into());
            } else {
                match open_output(wanted.as_deref(), None, false, &runtime_error) {
                    Ok((stream, handle)) => {
                        streams.push(stream);
                        monitor_state = Some(handle.state.clone());
                        handles.push(handle);
                    }
                    Err(e) => problems.push(format!("Monitor: {e}")),
                }
            }
        }

        let mut pc_history = None;
        if let Some(pending) = pending_loopback {
            match pending.wait() {
                Ok((capture, ring)) => {
                    captures.push(capture);
                    pc_history = Some(ring);
                }
                Err(e) => problems.push(format!("Replay: {e}")),
            }
        }
        Opened {
            streams,
            captures,
            handles,
            pc_history,
            mic_history,
            state: Started { virtual_state, monitor_state, virtual_name, mic_active },
            problems,
        }
    }
}

/// Sample range of an interleaved stereo clip at `rate` covered by `trim`.
fn trim_range(trim: Trim, rate: u32, len: usize) -> std::ops::Range<usize> {
    let channels = decode::CHANNELS as usize;
    let total = len as f32 / channels as f32 / rate as f32;
    let (start, end) = trim.bounds(total);
    let to_index = |secs: f32| ((secs * rate as f32) as usize * channels).min(len);
    to_index(start)..to_index(end)
}

/// Max absolute sample per bucket.
fn peaks(samples: &[f32], buckets: usize) -> Vec<f32> {
    let size = samples.len().div_ceil(buckets.max(1)).max(1);
    samples
        .chunks(size)
        .map(|c| c.iter().fold(0.0f32, |m, s| m.max(s.abs())).min(1.0))
        .collect()
}

/// Keeps a capture stream alive on its own thread; dropping it stops the stream.
struct StreamThread {
    _stop: mpsc::Sender<()>,
}

/// How long we wait for a capture device before giving up on it.
const STREAM_OPEN_TIMEOUT: Duration = Duration::from_secs(3);

/// A capture stream being opened on its own thread.
struct Pending<T> {
    ready: mpsc::Receiver<Result<T, String>>,
    stop: mpsc::Sender<()>,
    timeout_message: &'static str,
}

impl<T> Pending<T> {
    /// Waits (bounded) for the stream to open.
    fn wait(self) -> Result<(StreamThread, T), String> {
        match self.ready.recv_timeout(STREAM_OPEN_TIMEOUT) {
            Ok(Ok(value)) => Ok((StreamThread { _stop: self.stop }, value)),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(self.timeout_message.to_string()),
        }
    }
}

/// Opens a capture stream on a dedicated thread. Some Windows drivers block
/// forever while being opened; `Pending::wait` times out instead of freezing.
fn open_on_thread<T: Send + 'static>(
    open: impl FnOnce() -> Result<(cpal::Stream, T), String> + Send + 'static,
    timeout_message: &'static str,
) -> Pending<T> {
    let (ready_tx, ready_rx) = mpsc::channel();
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    std::thread::spawn(move || match open() {
        Ok((stream, value)) => {
            if ready_tx.send(Ok(value)).is_ok() {
                // Blocks until the engine drops its StreamThread.
                let _ = stop_rx.recv();
            }
            drop(stream);
        }
        Err(e) => {
            let _ = ready_tx.send(Err(e)); // receiver may have timed out
        }
    });
    Pending { ready: ready_rx, stop: stop_tx, timeout_message }
}

fn open_mic(
    name: Option<String>,
    errors: &ErrorSink,
    history_seconds: Option<u32>,
) -> Result<Pending<MicFeeds>, String> {
    let effective = name.clone().or_else(devices::default_input_name);
    if effective.as_deref().is_some_and(devices::is_virtual_cable_output) {
        return Err("o cabo virtual não pode ser seu microfone. Escolha o microfone real".into());
    }
    let errors = errors.clone();
    Ok(open_on_thread(
        move || {
            let device = devices::find_input(name.as_deref()).ok_or("dispositivo não encontrado")?;
            devices::start_input(&device, errors, history_seconds)
        },
        "o microfone não respondeu. Reconecte o headset, escolha outro microfone ou reinicie o PC",
    ))
}

fn open_loopback(name: Option<String>, seconds: u32, errors: &ErrorSink) -> Pending<SharedRing> {
    let errors = errors.clone();
    open_on_thread(
        move || {
            let device = devices::find_output(name.as_deref()).ok_or("dispositivo não encontrado")?;
            devices::start_loopback(&device, seconds, errors)
        },
        "o áudio do PC não respondeu",
    )
}

fn open_output(
    name: Option<&str>,
    mic: Option<Arc<Mutex<MicBuffer>>>,
    is_virtual: bool,
    errors: &ErrorSink,
) -> Result<(cpal::Stream, OutputHandle), String> {
    let device = devices::find_output(name).ok_or("dispositivo não encontrado")?;
    let supported = devices::output_config(&device)?;
    let rate = supported.sample_rate().0;
    let state = Arc::new(Mutex::new(OutputState::new(rate, mic)));
    let stream = devices::start_output(&device, &supported, state.clone(), errors.clone())?;
    Ok((stream, OutputHandle { state, rate, is_virtual }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle(is_virtual: bool) -> OutputHandle {
        OutputHandle { state: Arc::new(Mutex::new(OutputState::new(8_000, None))), rate: 8_000, is_virtual }
    }

    #[test]
    fn only_me_keeps_sounds_off_the_virtual_cable() {
        let path = std::env::temp_dir().join("echopad-only-me.wav");
        replay::write_wav(&path, &replay::Recording { stereo: vec![0.5; 8_000], rate: 8_000 }).unwrap();
        let (cable, monitor) = (handle(true), handle(false));
        let player = Player::new(true);
        player.set_outputs(vec![cable.clone(), monitor.clone()]);

        player.play(1, &path, 1.0, Trim::default()).unwrap();
        assert!(cable.state.lock().unwrap().is_playing(), "normal mode reaches the virtual cable");

        player.set_only_me(true);
        assert!(!cable.state.lock().unwrap().is_playing(), "switching on silences the cable");
        player.play(2, &path, 1.0, Trim::default()).unwrap();
        assert_eq!(cable.state.lock().unwrap().progress(2), None);
        assert!(monitor.state.lock().unwrap().progress(2).is_some());
        assert!(player.progress(2).is_some(), "progress is read from any output");
    }

    #[test]
    fn stop_all_silences_every_output_including_replaced_ones() {
        let path = std::env::temp_dir().join("echopad-stop-all.wav");
        replay::write_wav(&path, &replay::Recording { stereo: vec![0.5; 8_000], rate: 8_000 }).unwrap();
        let (old_cable, old_monitor) = (handle(true), handle(false));
        let player = Player::new(true);
        player.set_outputs(vec![old_cable.clone(), old_monitor.clone()]);
        player.play(1, &path, 1.0, Trim::default()).unwrap();
        player.play(2, &path, 1.0, Trim::default()).unwrap();

        // Devices reopened: the old streams may linger, but must be silent.
        let (cable, monitor) = (handle(true), handle(false));
        player.set_outputs(vec![cable.clone(), monitor.clone()]);
        assert!(!old_cable.state.lock().unwrap().is_playing());
        assert!(!old_monitor.state.lock().unwrap().is_playing());

        player.play(3, &path, 1.0, Trim::default()).unwrap();
        assert!(player.any_playing());
        player.stop_all();
        assert!(!player.any_playing());
        assert!(!cable.state.lock().unwrap().is_playing());
        assert!(!monitor.state.lock().unwrap().is_playing());
    }

    #[test]
    fn trim_range_converts_seconds_to_stereo_indices() {
        // 2 s of stereo at 10 Hz = 40 samples.
        let trim = Trim { start: 0.5, end: Some(1.5) };
        assert_eq!(trim_range(trim, 10, 40), 10..30);
        assert_eq!(trim_range(Trim::default(), 10, 40), 0..40);
    }

    #[test]
    fn peaks_take_the_loudest_sample_per_bucket() {
        let samples = [0.1, -0.5, 0.2, 0.3, -0.9, 0.0];
        assert_eq!(peaks(&samples, 3), vec![0.5, 0.3, 0.9]);
    }
}
