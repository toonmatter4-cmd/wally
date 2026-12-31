//! Sample conversion: raw WASAPI bytes -> f32 -> mono -> 16 kHz -> i16.
//! Ported from `reference/tally/src-tauri/src/audio/convert.rs`.

pub const TARGET_RATE: u32 = 16_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    F32,
    I16,
    I24Packed,
    I32,
}

impl SampleFormat {
    pub fn from_wasapi(bits: u16, is_float: bool) -> Option<Self> {
        match (bits, is_float) {
            (32, true) => Some(Self::F32),
            (16, false) => Some(Self::I16),
            (24, false) => Some(Self::I24Packed),
            (32, false) => Some(Self::I32),
            _ => None,
        }
    }
}

pub fn bytes_to_f32(bytes: &[u8], format: SampleFormat) -> Vec<f32> {
    match format {
        SampleFormat::F32 => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| {
                let v = f32::from_le_bytes(c);
                if v.is_finite() {
                    v
                } else {
                    0.0
                }
            })
            .collect(),
        SampleFormat::I16 => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| f32::from(i16::from_le_bytes(c)) / 32_768.0)
            .collect(),
        SampleFormat::I24Packed => bytes
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| {
                let v = i32::from(c[0]) | (i32::from(c[1]) << 8) | (i32::from(c[2]) << 16);
                let v = (v << 8) >> 8;
                v as f32 / 8_388_608.0
            })
            .collect(),
        SampleFormat::I32 => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| i32::from_le_bytes(c) as f32 / 2_147_483_648.0)
            .collect(),
    }
}

pub fn downmix_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

pub fn f32_to_i16(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * 32_767.0).round() as i16
}

pub struct Resampler {
    step: f64,
    in_index: u64,
    out_count: u64,
    sum: f64,
}

impl Resampler {
    pub fn new(in_rate: u32, out_rate: u32) -> Self {
        Self {
            step: f64::from(in_rate.max(1)) / f64::from(out_rate.max(1)),
            in_index: 0,
            out_count: 0,
            sum: 0.0,
        }
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        for &s in input {
            let mut start = self.in_index as f64;
            let end = start + 1.0;
            loop {
                let boundary = (self.out_count + 1) as f64 * self.step;
                let seg_end = boundary.min(end);
                self.sum += f64::from(s) * (seg_end - start);
                start = seg_end;
                if boundary <= end {
                    out.push((self.sum / self.step) as f32);
                    self.sum = 0.0;
                    self.out_count += 1;
                    if start >= end {
                        break;
                    }
                } else {
                    break;
                }
            }
            self.in_index += 1;
        }
    }
}

pub struct ConvertedBlock {
    pub samples: Vec<i16>,
    pub rms: f32,
    pub frames: usize,
}

pub struct Converter {
    format: SampleFormat,
    channels: usize,
    resampler: Resampler,
}

impl Converter {
    pub fn new(format: SampleFormat, channels: usize, in_rate: u32) -> Self {
        Self {
            format,
            channels: channels.max(1),
            resampler: Resampler::new(in_rate, TARGET_RATE),
        }
    }

    pub fn process(&mut self, bytes: &[u8]) -> ConvertedBlock {
        let interleaved = bytes_to_f32(bytes, self.format);
        let mono = downmix_to_mono(&interleaved, self.channels);
        let rms = super::level::rms(&mono);
        let mut resampled = Vec::with_capacity(mono.len() / 2 + 2);
        self.resampler.process(&mono, &mut resampled);
        ConvertedBlock {
            samples: resampled.into_iter().map(f32_to_i16).collect(),
            rms,
            frames: mono.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, freq: f32, amp: f32, secs: f32) -> Vec<f32> {
        let n = (rate as f32 * secs) as usize;
        (0..n)
            .map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin())
            .collect()
    }

    fn rms_f(v: &[f32]) -> f32 {
        (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
    }

    #[test]
    fn format_mapping() {
        assert_eq!(SampleFormat::from_wasapi(32, true), Some(SampleFormat::F32));
        assert_eq!(
            SampleFormat::from_wasapi(16, false),
            Some(SampleFormat::I16)
        );
        assert_eq!(
            SampleFormat::from_wasapi(24, false),
            Some(SampleFormat::I24Packed)
        );
        assert_eq!(
            SampleFormat::from_wasapi(32, false),
            Some(SampleFormat::I32)
        );
        assert_eq!(SampleFormat::from_wasapi(8, false), None);
    }

    #[test]
    fn bytes_and_downmix_and_resample() {
        let mut bytes = Vec::new();
        for v in [0.5f32, -0.25, f32::NAN, f32::INFINITY] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(
            bytes_to_f32(&bytes, SampleFormat::F32),
            vec![0.5, -0.25, 0.0, 0.0]
        );
        assert_eq!(downmix_to_mono(&[0.5, -0.5, 1.0, 0.0], 2), vec![0.0, 0.5]);
        assert_eq!(f32_to_i16(5.0), 32_767);
        assert_eq!(f32_to_i16(f32::NAN), 0);

        let input = sine(48_000, 440.0, 0.5, 1.0);
        let mut rs = Resampler::new(48_000, 16_000);
        let mut out = Vec::new();
        rs.process(&input, &mut out);
        assert_eq!(out.len(), 16_000);
        let (a, b) = (rms_f(&input), rms_f(&out));
        assert!((a - b).abs() / a < 0.02);
    }

    #[test]
    fn bytes_i16_i24_i32_and_partial_trailing_sample() {
        let mut b16 = Vec::new();
        for v in [0i16, 16_384, -32_768, 32_767] {
            b16.extend_from_slice(&v.to_le_bytes());
        }
        let o16 = bytes_to_f32(&b16, SampleFormat::I16);
        assert_eq!(o16[0], 0.0);
        assert_eq!(o16[1], 0.5);
        assert_eq!(o16[2], -1.0);
        assert!((o16[3] - 0.999_97).abs() < 1e-4);

        let pos = 0x40_0000i32.to_le_bytes();
        let neg = (-0x40_0000i32).to_le_bytes();
        let o24 = bytes_to_f32(
            &[pos[0], pos[1], pos[2], neg[0], neg[1], neg[2]],
            SampleFormat::I24Packed,
        );
        assert!((o24[0] - 0.5).abs() < 1e-6);
        assert!((o24[1] + 0.5).abs() < 1e-6);

        let mut b32 = Vec::new();
        for v in [0i32, 1_073_741_824, i32::MIN] {
            b32.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(bytes_to_f32(&b32, SampleFormat::I32), vec![0.0, 0.5, -1.0]);

        let partial = [0u8, 0, 0x80, 0x3f, 1, 2];
        assert_eq!(bytes_to_f32(&partial, SampleFormat::F32), vec![1.0]);
    }

    #[test]
    fn resample_44k1_chunking_identity_and_upsampling() {
        let input = sine(44_100, 1000.0, 0.5, 1.0);
        let mut out44 = Vec::new();
        Resampler::new(44_100, 16_000).process(&input, &mut out44);
        assert!((15_999..=16_000).contains(&out44.len()));
        let (a, b) = (rms_f(&input), rms_f(&out44));
        assert!((a - b).abs() / a < 0.03);

        let sig = sine(48_000, 300.0, 0.7, 0.5);
        let mut whole = Vec::new();
        Resampler::new(48_000, 16_000).process(&sig, &mut whole);
        let mut chunked = Vec::new();
        let mut rs = Resampler::new(48_000, 16_000);
        let mut i = 0;
        let mut size = 1;
        while i < sig.len() {
            let end = (i + size).min(sig.len());
            rs.process(&sig[i..end], &mut chunked);
            i = end;
            size = size * 7 % 997 + 1;
        }
        assert_eq!(whole, chunked);

        let mut id_out = Vec::new();
        Resampler::new(16_000, 16_000).process(&[0.1, -0.2, 0.3, -0.4], &mut id_out);
        assert_eq!(id_out, vec![0.1, -0.2, 0.3, -0.4]);

        let mut up_out = Vec::new();
        Resampler::new(8_000, 16_000).process(&[0.25, -0.5], &mut up_out);
        assert_eq!(up_out, vec![0.25, 0.25, -0.5, -0.5]);
    }

    #[test]
    fn converter_full_chain_and_opposite_channels_cancel() {
        let tone = sine(48_000, 440.0, 0.5, 1.0);
        let mut bytes = Vec::new();
        for s in &tone {
            bytes.extend_from_slice(&s.to_le_bytes());
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        let mut conv = Converter::new(SampleFormat::F32, 2, 48_000);
        let block = conv.process(&bytes);
        assert_eq!(block.frames, 48_000);
        assert_eq!(block.samples.len(), 16_000);
        assert!((block.rms - 0.3536).abs() < 0.01);

        let mut cancel_bytes = Vec::new();
        for _ in 0..480 {
            cancel_bytes.extend_from_slice(&0.5f32.to_le_bytes());
            cancel_bytes.extend_from_slice(&(-0.5f32).to_le_bytes());
        }
        let mut conv2 = Converter::new(SampleFormat::F32, 2, 48_000);
        let cblock = conv2.process(&cancel_bytes);
        assert!(cblock.samples.iter().all(|&s| s == 0));
        assert!(cblock.rms < 1e-6);
    }
}
