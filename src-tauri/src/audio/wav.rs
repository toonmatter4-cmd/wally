//! Pure-Rust audio helpers for the Listen flow (in-memory only, never disk).
//! Ported from `reference/tally/src-tauri/src/audio/wav.rs`.

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
pub const SILENCE_RMS_THRESHOLD: f32 = 0.008;
pub const MIN_SPEECH_MS: u32 = 700;
const FRAME_MS: u32 = 20;

fn frame_rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = f64::from(s) / 32_768.0;
            v * v
        })
        .sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

pub fn trim_silence(samples: &[i16], sample_rate: u32, threshold: f32) -> &[i16] {
    if samples.is_empty() || sample_rate == 0 {
        return &[];
    }
    let frame_len = ((sample_rate * FRAME_MS) / 1000).max(1) as usize;
    let total_frames = samples.len().div_ceil(frame_len);

    let first_loud = (0..total_frames).find(|&f| {
        let start = f * frame_len;
        let end = (start + frame_len).min(samples.len());
        frame_rms(&samples[start..end]) >= threshold
    });
    let Some(first) = first_loud else {
        return &[];
    };
    let last = (0..total_frames)
        .rev()
        .find(|&f| {
            let start = f * frame_len;
            let end = (start + frame_len).min(samples.len());
            frame_rms(&samples[start..end]) >= threshold
        })
        .unwrap_or(first);

    let start_idx = first * frame_len;
    let end_idx = ((last + 1) * frame_len).min(samples.len());
    &samples[start_idx..end_idx]
}

pub fn has_enough_speech(trimmed: &[i16], sample_rate: u32) -> bool {
    if sample_rate == 0 {
        return false;
    }
    let min_samples = (u64::from(sample_rate) * u64::from(MIN_SPEECH_MS)) / 1000;
    (trimmed.len() as u64) >= min_samples
}

pub fn encode_wav_pcm16_mono(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let byte_rate = sample_rate * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

const JUNK_PHRASES: &[&str] = &[
    "",
    "thanks for watching",
    "thank you for watching",
    "thanks for listening",
    "thank you for listening",
    "please subscribe",
    "subscribe",
    "like and subscribe",
    "subtitles by",
    "subtitles by the amara org community",
    "thank you",
    "thanks",
    "you",
    "bye",
];

fn normalize_whole_transcript(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        } else if ch.is_whitespace() && !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

pub fn is_whisper_hallucination(transcript: &str) -> bool {
    let normalized = normalize_whole_transcript(transcript);
    JUNK_PHRASES.iter().any(|&p| p == normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_wav_trims_silence_and_filters_junk() {
        let sr = TARGET_SAMPLE_RATE;
        let wav = encode_wav_pcm16_mono(&[0, 1000, -1000], sr);
        assert_eq!(wav.len(), 50);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");

        let mut buf = vec![0i16; sr as usize];
        buf.extend(std::iter::repeat_n(4000i16, (sr as usize) * 2));
        buf.extend(std::iter::repeat_n(0i16, sr as usize));
        let trimmed = trim_silence(&buf, sr, SILENCE_RMS_THRESHOLD);
        assert_eq!(trimmed.len(), (sr as usize) * 2);
        assert!(has_enough_speech(trimmed, sr));

        assert!(!has_enough_speech(
            trim_silence(&vec![0i16; sr as usize], sr, SILENCE_RMS_THRESHOLD),
            sr
        ));
        assert!(is_whisper_hallucination("Thanks for watching!"));
        assert!(!is_whisper_hallucination(
            "How do I subscribe to the annual plan?"
        ));

        let short = vec![4000i16; ((sr as usize) * 4) / 10];
        assert!(!has_enough_speech(
            trim_silence(&short, sr, SILENCE_RMS_THRESHOLD),
            sr
        ));
        assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1);
        assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), sr);
        assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16);
    }
}
