//! File decoding into stereo f32 at a target sample rate.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use rodio::source::UniformSourceIterator;
use rodio::Decoder;

pub const CHANNELS: u16 = 2;
/// Hard cap so a huge file can't eat all RAM (10 minutes).
const MAX_SECONDS: usize = 600;

pub const SUPPORTED_EXTENSIONS: &[&str] = &["mp3", "wav", "ogg", "flac", "m4a", "aac"];

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUPPORTED_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn decode_file(path: &Path, rate: u32) -> Result<Vec<f32>, String> {
    let file = File::open(path)
        .map_err(|e| format!("Não foi possível abrir \"{}\": {e}", path.display()))?;
    let decoder = Decoder::new(BufReader::new(file))
        .map_err(|e| format!("Formato não suportado em \"{}\": {e}", path.display()))?;
    let uniform: UniformSourceIterator<_, f32> = UniformSourceIterator::new(decoder, CHANNELS, rate);
    let limit = rate as usize * MAX_SECONDS * CHANNELS as usize;
    // A plain loop: rodio 0.20's channel converter can overflow in `size_hint`,
    // which `collect` would call.
    let mut samples = Vec::new();
    for s in uniform.take(limit) {
        samples.push(s);
    }
    if samples.is_empty() {
        return Err(format!("\"{}\" não contém áudio", path.display()));
    }
    Ok(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_extensions_are_case_insensitive() {
        assert!(is_supported(Path::new("a/b/som.MP3")));
        assert!(is_supported(Path::new("x.wav")));
        assert!(!is_supported(Path::new("x.txt")));
        assert!(!is_supported(Path::new("noext")));
    }

    #[test]
    fn decode_missing_file_errors() {
        let err = decode_file(Path::new("nao-existe.wav"), 48_000).unwrap_err();
        assert!(err.contains("Não foi possível abrir"));
    }

    #[test]
    fn decodes_and_resamples_wav() {
        // Minimal 16-bit mono 8 kHz WAV with 800 samples (0.1 s).
        let dir = std::env::temp_dir().join("echopad-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        let n: u32 = 800;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + n * 2).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
        bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
        bytes.extend_from_slice(&8_000u32.to_le_bytes());
        bytes.extend_from_slice(&16_000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(n * 2).to_le_bytes());
        for i in 0..n {
            let v: i16 = if i % 2 == 0 { 8_000 } else { -8_000 };
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(&path, bytes).unwrap();

        let samples = decode_file(&path, 48_000).unwrap();
        let frames = samples.len() / 2;
        assert!((4_700..=4_900).contains(&frames), "frames = {frames}");
    }
}
