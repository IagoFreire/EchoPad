//! Device discovery and cpal stream construction.

use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig, SupportedStreamConfig,
};

use super::mixer::{MicBuffer, OutputState};
use super::replay::{Ring, SharedRing};

/// Last runtime error reported by any audio stream (e.g. device unplugged).
pub type ErrorSink = Arc<Mutex<Option<String>>>;

/// Name fragments of common virtual audio cables, in order of preference.
const VIRTUAL_CABLE_PATTERNS: &[&str] = &[
    "cable input",
    "voicemeeter input",
    "voicemeeter aux input",
    "vb-audio",
];

pub fn output_names() -> Vec<String> {
    cpal::default_host()
        .output_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

/// Real microphones only: virtual cable outputs would loop the board into itself.
pub fn input_names() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|it| {
            it.filter_map(|d| d.name().ok())
                .filter(|n| !is_virtual_cable_output(n))
                .collect()
        })
        .unwrap_or_default()
}

pub fn default_input_name() -> Option<String> {
    cpal::default_host().default_input_device().and_then(|d| d.name().ok())
}

pub fn is_virtual_cable_output(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["cable output", "voicemeeter output", "voicemeeter aux output"]
        .iter()
        .any(|p| lower.contains(p))
}

pub fn default_output_name() -> Option<String> {
    cpal::default_host().default_output_device().and_then(|d| d.name().ok())
}

pub fn guess_virtual_cable(names: &[String]) -> Option<String> {
    VIRTUAL_CABLE_PATTERNS.iter().find_map(|pattern| {
        names.iter().find(|n| n.to_lowercase().contains(pattern)).cloned()
    })
}

pub fn find_output(name: Option<&str>) -> Option<Device> {
    let host = cpal::default_host();
    match name {
        Some(n) => host
            .output_devices()
            .ok()?
            .find(|d| d.name().map(|x| x == n).unwrap_or(false)),
        None => host.default_output_device(),
    }
}

pub fn find_input(name: Option<&str>) -> Option<Device> {
    let host = cpal::default_host();
    match name {
        Some(n) => host
            .input_devices()
            .ok()?
            .find(|d| d.name().map(|x| x == n).unwrap_or(false)),
        None => host.default_input_device(),
    }
}

pub fn output_config(device: &Device) -> Result<SupportedStreamConfig, String> {
    device
        .default_output_config()
        .map_err(|e| format!("Configuração de saída indisponível: {e}"))
}

fn error_callback(sink: ErrorSink) -> impl FnMut(cpal::StreamError) + Send + 'static {
    move |err| {
        if let Ok(mut slot) = sink.lock() {
            *slot = Some(format!("Erro no dispositivo de áudio: {err}"));
        }
    }
}

pub fn start_output(
    device: &Device,
    supported: &SupportedStreamConfig,
    state: Arc<Mutex<OutputState>>,
    errors: ErrorSink,
) -> Result<Stream, String> {
    let config = supported.config();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_output::<f32>(device, &config, state, errors),
        SampleFormat::I16 => build_output::<i16>(device, &config, state, errors),
        SampleFormat::U16 => build_output::<u16>(device, &config, state, errors),
        SampleFormat::I32 => build_output::<i32>(device, &config, state, errors),
        other => Err(format!("Formato de amostra não suportado: {other:?}")),
    }?;
    stream.play().map_err(|e| format!("Falha ao iniciar saída: {e}"))?;
    Ok(stream)
}

fn build_output<T>(
    device: &Device,
    config: &StreamConfig,
    state: Arc<Mutex<OutputState>>,
    errors: ErrorSink,
) -> Result<Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                scratch.resize(data.len(), 0.0);
                match state.lock() {
                    Ok(mut st) => st.render(&mut scratch, channels),
                    Err(_) => scratch.fill(0.0),
                }
                for (dst, src) in data.iter_mut().zip(scratch.iter()) {
                    *dst = T::from_sample(*src);
                }
            },
            error_callback(errors),
            None,
        )
        .map_err(|e| format!("Falha ao abrir saída: {e}"))
}

/// What an open microphone feeds: the live passthrough buffer and, when the
/// replay is on, a rolling history (mono, mic sample rate).
pub struct MicFeeds {
    pub live: Arc<Mutex<MicBuffer>>,
    pub history: Option<SharedRing>,
}

/// Opens the microphone and returns the stream plus the buffers it feeds.
pub fn start_input(
    device: &Device,
    errors: ErrorSink,
    history_seconds: Option<u32>,
) -> Result<(Stream, MicFeeds), String> {
    let supported = device
        .default_input_config()
        .map_err(|e| format!("Configuração do microfone indisponível: {e}"))?;
    let config = supported.config();
    let rate = config.sample_rate.0;
    let feeds = MicFeeds {
        live: Arc::new(Mutex::new(MicBuffer::new(rate))),
        history: history_seconds.map(|s| Ring::shared(rate, 1, s)),
    };
    let (live, history) = (feeds.live.clone(), feeds.history.clone());
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_input::<f32>(device, &config, live, history, errors),
        SampleFormat::I16 => build_input::<i16>(device, &config, live, history, errors),
        SampleFormat::U16 => build_input::<u16>(device, &config, live, history, errors),
        SampleFormat::I32 => build_input::<i32>(device, &config, live, history, errors),
        other => Err(format!("Formato do microfone não suportado: {other:?}")),
    }?;
    stream.play().map_err(|e| format!("Falha ao iniciar microfone: {e}"))?;
    Ok((stream, feeds))
}

fn build_input<T>(
    device: &Device,
    config: &StreamConfig,
    live: Arc<Mutex<MicBuffer>>,
    history: Option<SharedRing>,
    errors: ErrorSink,
) -> Result<Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = (config.channels as usize).max(1);
    let mono = move |data: &[T]| {
        data.chunks(channels)
            .map(|frame| frame.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / channels as f32)
            .collect::<Vec<f32>>()
    };
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let samples = mono(data);
                if let Ok(mut buf) = live.lock() {
                    buf.push(samples.iter().copied());
                }
                if let Some(Ok(mut ring)) = history.as_ref().map(|h| h.lock()) {
                    ring.push(samples.iter().copied());
                }
            },
            error_callback(errors),
            None,
        )
        .map_err(|e| format!("Falha ao abrir microfone: {e}"))
}

/// Records what an output device is playing (WASAPI loopback) into a stereo history.
pub fn start_loopback(
    device: &Device,
    seconds: u32,
    errors: ErrorSink,
) -> Result<(Stream, SharedRing), String> {
    let supported = output_config(device)?;
    let config = supported.config();
    let ring = Ring::shared(config.sample_rate.0, 2, seconds);
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_loopback::<f32>(device, &config, ring.clone(), errors),
        SampleFormat::I16 => build_loopback::<i16>(device, &config, ring.clone(), errors),
        SampleFormat::U16 => build_loopback::<u16>(device, &config, ring.clone(), errors),
        SampleFormat::I32 => build_loopback::<i32>(device, &config, ring.clone(), errors),
        other => Err(format!("Formato de áudio não suportado: {other:?}")),
    }?;
    stream.play().map_err(|e| format!("Falha ao gravar o áudio do PC: {e}"))?;
    Ok((stream, ring))
}

fn build_loopback<T>(
    device: &Device,
    config: &StreamConfig,
    ring: SharedRing,
    errors: ErrorSink,
) -> Result<Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = (config.channels as usize).max(1);
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                if let Ok(mut ring) = ring.lock() {
                    ring.push(data.chunks(channels).flat_map(|frame| {
                        let left = f32::from_sample(frame[0]);
                        let right = frame.get(1).map(|s| f32::from_sample(*s)).unwrap_or(left);
                        [left, right]
                    }));
                }
            },
            error_callback(errors),
            None,
        )
        .map_err(|e| format!("Falha ao gravar o áudio do PC: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_vb_cable_before_others() {
        let names = vec![
            "Alto-falantes (Realtek)".to_string(),
            "VoiceMeeter Input (VB-Audio VoiceMeeter VAIO)".to_string(),
            "CABLE Input (VB-Audio Virtual Cable)".to_string(),
        ];
        assert_eq!(
            guess_virtual_cable(&names).as_deref(),
            Some("CABLE Input (VB-Audio Virtual Cable)")
        );
    }

    #[test]
    fn detects_cable_outputs_as_not_a_real_mic() {
        assert!(is_virtual_cable_output("CABLE Output (VB-Audio Virtual Cable)"));
        assert!(!is_virtual_cable_output("Microfone do Headset (CORSAIR VIRTUOSO)"));
    }

    #[test]
    fn no_cable_found() {
        let names = vec!["Fones de ouvido".to_string()];
        assert_eq!(guess_virtual_cable(&names), None);
    }
}
