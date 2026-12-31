//! Fixed-capacity rolling buffer of 16 kHz mono i16 samples (memory only).
//! Ported from `reference/tally/src-tauri/src/audio/ring_buffer.rs`.

pub struct RingBuffer {
    data: Vec<i16>,
    write: usize,
    len: usize,
}

impl RingBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            data: vec![0; capacity.max(1)],
            write: 0,
            len: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.data.len()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn push(&mut self, samples: &[i16]) {
        let cap = self.data.len();
        let samples = if samples.len() > cap {
            &samples[samples.len() - cap..]
        } else {
            samples
        };
        for &s in samples {
            self.data[self.write] = s;
            self.write = (self.write + 1) % cap;
        }
        self.len = (self.len + samples.len()).min(cap);
    }

    pub fn push_silence(&mut self, n: usize) {
        let cap = self.data.len();
        let n = n.min(cap);
        for _ in 0..n {
            self.data[self.write] = 0;
            self.write = (self.write + 1) % cap;
        }
        self.len = (self.len + n).min(cap);
    }

    pub fn snapshot(&self) -> Vec<i16> {
        let cap = self.data.len();
        let start = (self.write + cap - self.len) % cap;
        (0..self.len)
            .map(|i| self.data[(start + i) % cap])
            .collect()
    }

    pub fn seconds(&self, rate: u32) -> f32 {
        self.len as f32 / rate as f32
    }

    pub fn clear(&mut self) {
        self.write = 0;
        self.len = 0;
        self.data.iter_mut().for_each(|s| *s = 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_silence_and_clear() {
        let mut rb = RingBuffer::new(4);
        assert!(rb.is_empty());
        rb.push(&[1, 2, 3]);
        rb.push(&[4, 5, 6]);
        assert_eq!(rb.snapshot(), vec![3, 4, 5, 6]);
        rb.push_silence(2);
        assert_eq!(rb.snapshot(), vec![5, 6, 0, 0]);
        rb.clear();
        assert!(rb.is_empty());
        assert!(rb.snapshot().is_empty());
    }

    #[test]
    fn oversize_push_and_silence_and_forty_five_seconds() {
        let mut rb = RingBuffer::new(3);
        rb.push(&[1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(rb.snapshot(), vec![5, 6, 7]);

        rb.push_silence(1_000);
        assert_eq!(rb.snapshot(), vec![0, 0, 0]);

        let cap = 45 * 16_000;
        let mut big = RingBuffer::new(cap);
        for _ in 0..50 {
            big.push(&vec![1; 16_000]);
        }
        assert_eq!(big.len(), cap);
        assert!((big.seconds(16_000) - 45.0).abs() < 1e-3);
    }
}
