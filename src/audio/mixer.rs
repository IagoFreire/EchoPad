//! Real-time mixing: voices (decoded clips) + optional live microphone passthrough.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Decoded audio, interleaved stereo f32 at the output's sample rate.
pub type Clip = Arc<Vec<f32>>;

/// Max mic latency we tolerate before dropping old samples (seconds = 1 / N).
const MIC_MAX_LATENCY_DIVISOR: usize = 5; // 200 ms
const MIC_TARGET_LATENCY_DIVISOR: usize = 25; // 40 ms

struct Voice {
    sound_id: u64,
    clip: Clip,
    pos: usize,
    start: usize,
    end: usize,
    gain: f32,
}

impl Voice {
    fn finished(&self) -> bool {
        self.pos + 1 >= self.end
    }
}

/// Queue of mono mic samples shared between the input and the virtual output stream.
pub struct MicBuffer {
    queue: VecDeque<f32>,
    rate: u32,
}

impl MicBuffer {
    pub fn new(rate: u32) -> Self {
        Self { queue: VecDeque::with_capacity(rate as usize / 2), rate }
    }

    pub fn push(&mut self, samples: impl Iterator<Item = f32>) {
        self.queue.extend(samples);
        let max = self.rate as usize / MIC_MAX_LATENCY_DIVISOR;
        if self.queue.len() > max {
            let keep = self.rate as usize / MIC_TARGET_LATENCY_DIVISOR;
            let drop = self.queue.len() - keep;
            self.queue.drain(..drop);
        }
    }

    fn pop(&mut self) -> f32 {
        self.queue.pop_front().unwrap_or(0.0)
    }
}

/// State of one output device (virtual mic or monitor). Locked by the audio callback.
pub struct OutputState {
    rate: u32,
    voices: Vec<Voice>,
    pub gain: f32,
    mic: Option<Arc<Mutex<MicBuffer>>>,
    pub mic_gain: f32,
    mic_acc: f64,
    mic_last: f32,
    peak: f32,
}

impl OutputState {
    pub fn new(rate: u32, mic: Option<Arc<Mutex<MicBuffer>>>) -> Self {
        Self {
            rate,
            voices: Vec::new(),
            gain: 1.0,
            mic,
            mic_gain: 1.0,
            mic_acc: 0.0,
            mic_last: 0.0,
            peak: 0.0,
        }
    }

    #[cfg(test)]
    pub fn add_voice(&mut self, sound_id: u64, clip: Clip, gain: f32) {
        let len = clip.len();
        self.add_voice_range(sound_id, clip, gain, 0..len);
    }

    /// Plays `range` (interleaved sample indices, clamped to the clip) of `clip`.
    pub fn add_voice_range(&mut self, sound_id: u64, clip: Clip, gain: f32, range: std::ops::Range<usize>) {
        let end = range.end.min(clip.len());
        let start = range.start.min(end) & !1; // keep stereo frames aligned
        self.voices.push(Voice { sound_id, clip, pos: start, start, end, gain });
    }

    pub fn stop(&mut self, sound_id: u64) {
        self.voices.retain(|v| v.sound_id != sound_id);
    }

    pub fn stop_all(&mut self) {
        self.voices.clear();
    }

    pub fn is_playing(&self) -> bool {
        !self.voices.is_empty()
    }

    /// Progress 0..1 of the most recent voice for `sound_id`.
    pub fn progress(&self, sound_id: u64) -> Option<f32> {
        self.voices
            .iter()
            .rev()
            .find(|v| v.sound_id == sound_id)
            .map(|v| (v.pos - v.start) as f32 / (v.end - v.start).max(1) as f32)
    }

    /// Peak since the last call, then reset.
    pub fn take_peak(&mut self) -> f32 {
        std::mem::take(&mut self.peak)
    }

    /// Fill `out` (interleaved, `channels` per frame) with the mix.
    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        let mic = self.mic.clone();
        let mut mic_guard = mic.as_ref().and_then(|m| m.lock().ok());
        let mic_step = mic_guard
            .as_ref()
            .map(|m| m.rate as f64 / self.rate as f64)
            .unwrap_or(0.0);
        let mut peak = self.peak;

        for frame in out.chunks_mut(channels) {
            let (mut l, mut r) = (0.0f32, 0.0f32);
            for v in self.voices.iter_mut().filter(|v| !v.finished()) {
                l += v.clip[v.pos] * v.gain;
                r += v.clip[v.pos + 1] * v.gain;
                v.pos += 2;
            }
            l *= self.gain;
            r *= self.gain;
            if let Some(buf) = mic_guard.as_mut() {
                self.mic_acc += mic_step;
                while self.mic_acc >= 1.0 {
                    self.mic_last = buf.pop();
                    self.mic_acc -= 1.0;
                }
                let s = self.mic_last * self.mic_gain;
                l += s;
                r += s;
            }
            let (l, r) = (l.clamp(-1.0, 1.0), r.clamp(-1.0, 1.0));
            peak = peak.max(l.abs()).max(r.abs());
            write_frame(frame, l, r);
        }
        self.voices.retain(|v| !v.finished());
        self.peak = peak;
    }
}

fn write_frame(frame: &mut [f32], l: f32, r: f32) {
    match frame.len() {
        1 => frame[0] = (l + r) * 0.5,
        _ => {
            frame[0] = l;
            frame[1] = r;
            for extra in frame.iter_mut().skip(2) {
                *extra = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(frames: usize, value: f32) -> Clip {
        Arc::new(vec![value; frames * 2])
    }

    #[test]
    fn plays_only_the_trimmed_range() {
        let mut st = OutputState::new(48_000, None);
        let clip: Clip = Arc::new(vec![0.1, 0.1, 0.2, 0.2, 0.3, 0.3, 0.4, 0.4]);
        st.add_voice_range(1, clip, 1.0, 2..6);
        assert_eq!(st.progress(1), Some(0.0));
        let mut out = vec![0.0; 6];
        st.render(&mut out, 2);
        assert_eq!(out, vec![0.2, 0.2, 0.3, 0.3, 0.0, 0.0]);
        assert!(!st.is_playing());
    }

    #[test]
    fn renders_voice_with_gain_and_finishes() {
        let mut st = OutputState::new(48_000, None);
        st.add_voice(1, clip(2, 0.5), 0.5);
        let mut out = vec![0.0; 6];
        st.render(&mut out, 2);
        assert_eq!(out, vec![0.25, 0.25, 0.25, 0.25, 0.0, 0.0]);
        assert!(!st.is_playing());
    }

    #[test]
    fn mixes_voices_and_clamps() {
        let mut st = OutputState::new(48_000, None);
        st.add_voice(1, clip(4, 0.8), 1.0);
        st.add_voice(2, clip(4, 0.8), 1.0);
        let mut out = vec![0.0; 2];
        st.render(&mut out, 2);
        assert_eq!(out, vec![1.0, 1.0]);
        assert!((st.take_peak() - 1.0).abs() < f32::EPSILON);
        assert_eq!(st.take_peak(), 0.0);
    }

    #[test]
    fn downmixes_to_mono_device() {
        let mut st = OutputState::new(48_000, None);
        st.add_voice(1, Arc::new(vec![0.2, 0.4]), 1.0);
        let mut out = vec![0.0; 1];
        st.render(&mut out, 1);
        assert!((out[0] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn stop_and_progress() {
        let mut st = OutputState::new(48_000, None);
        st.add_voice(7, clip(4, 0.1), 1.0);
        let mut out = vec![0.0; 4];
        st.render(&mut out, 2);
        assert_eq!(st.progress(7), Some(0.5));
        st.stop(7);
        assert_eq!(st.progress(7), None);
    }

    #[test]
    fn mic_passthrough_is_mixed_in() {
        let mic = Arc::new(Mutex::new(MicBuffer::new(48_000)));
        mic.lock().unwrap().push([0.5, 0.5].into_iter());
        let mut st = OutputState::new(48_000, Some(mic));
        let mut out = vec![0.0; 6];
        st.render(&mut out, 2);
        assert_eq!(&out[..4], &[0.5, 0.5, 0.5, 0.5]);
        assert_eq!(&out[4..], &[0.0, 0.0]); // underrun -> silence
    }

    #[test]
    fn mic_buffer_bounds_latency() {
        let mut buf = MicBuffer::new(1_000);
        buf.push(std::iter::repeat(0.1).take(500));
        assert_eq!(buf.queue.len(), 1_000 / MIC_TARGET_LATENCY_DIVISOR);
    }
}
