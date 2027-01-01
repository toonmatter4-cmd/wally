//! Production WASAPI loopback capture of the default output (render) device ONLY.
//!
//! - **Never** opens a microphone (`Direction::Render` only).
//! - **Never** saves audio to disk (strictly RAM `RingBuffer`).
//! - `enabled`, `epoch`, and `ring` live under ONE mutex so `stop_and_wipe()` atomically stops
//!   capture, bumps the epoch, and wipes every sample — any in-flight capture write holding an
//!   older epoch is rejected even if Meeting mode is later turned back on.
//! - Shortening `buffer_secs` immediately resizes the ring buffer and drops older audio.
//! - Long silence inserts real-time silence frames via `TimeAligner` so audio older than
//!   `buffer_secs` is evicted naturally.

use super::align::TimeAligner;
use super::convert::{Converter, SampleFormat, TARGET_RATE};
use super::level::{to_meter, LevelMeter};
use super::ring_buffer::RingBuffer;
use serde::Serialize;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use wasapi::{initialize_mta, DeviceEnumerator, Direction, SampleType, StreamMode};

pub const MIN_BUFFER_SECS: u32 = 15;
pub const MAX_BUFFER_SECS: u32 = 120;
pub const DEFAULT_BUFFER_SECS: u32 = 45;
const EVENT_TIMEOUT_MS: u32 = 100;
const DEVICE_POLL: Duration = Duration::from_millis(1000);
const BACKOFF_SECS: [u64; 4] = [1, 2, 4, 5];

const SLEEP_JUMP_MS: u64 = 5_000;

fn now_wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() * 1000 + u64::from(d.subsec_millis()))
        .unwrap_or(0)
}

/// Detects laptop sleep/wake by comparing real wall-clock progress against monotonic time.
pub fn detect_sleep_wake(
    prev_wall_ms: u64,
    prev_mono_ms: u64,
    now_wall_ms: u64,
    now_mono_ms: u64,
) -> bool {
    let wall_delta = now_wall_ms.saturating_sub(prev_wall_ms);
    let mono_delta = now_mono_ms.saturating_sub(prev_mono_ms);
    wall_delta > mono_delta.saturating_add(SLEEP_JUMP_MS)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct AudioBufferState {
    enabled: bool,
    epoch: u64,
    buffer_secs: u32,
    ring: RingBuffer,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingStatus {
    /// `"off"`, `"starting"`, `"capturing"`, `"recovering"`, or `"device_lost"`.
    pub state: String,
    pub buffer_sec: u32,
    pub buffer_cap_sec: u32,
    pub level: f32,
}

pub struct AudioControl {
    buf: Mutex<AudioBufferState>,
    status: Mutex<MeetingStatus>,
}

impl AudioControl {
    pub fn new(buffer_secs: u32) -> Self {
        let clamped = buffer_secs.clamp(MIN_BUFFER_SECS, MAX_BUFFER_SECS);
        let cap = clamped as usize * TARGET_RATE as usize;
        Self {
            buf: Mutex::new(AudioBufferState {
                enabled: false,
                epoch: 0,
                buffer_secs: clamped,
                ring: RingBuffer::new(cap),
            }),
            status: Mutex::new(MeetingStatus {
                state: "off".to_string(),
                buffer_sec: 0,
                buffer_cap_sec: clamped,
                level: 0.0,
            }),
        }
    }

    pub fn is_enabled(&self) -> bool {
        lock(&self.buf).enabled
    }

    pub fn active_epoch(&self) -> Option<u64> {
        let b = lock(&self.buf);
        if b.enabled {
            Some(b.epoch)
        } else {
            None
        }
    }

    /// Starts Meeting mode and returns the new capture epoch.
    pub fn enable(&self) -> u64 {
        let (epoch, cap) = {
            let mut b = lock(&self.buf);
            b.epoch += 1;
            b.enabled = true;
            (b.epoch, b.buffer_secs)
        };
        let mut st = lock(&self.status);
        st.state = "starting".to_string();
        st.buffer_cap_sec = cap;
        epoch
    }

    /// Atomically stops capture, advances the epoch (so any in-flight capture write is rejected),
    /// and wipes every sample in memory. Called directly by Meeting Off AND by `panic_core`.
    pub fn stop_and_wipe(&self) {
        let cap = {
            let mut b = lock(&self.buf);
            b.enabled = false;
            b.epoch += 1;
            b.ring.clear();
            b.buffer_secs
        };
        let mut st = lock(&self.status);
        st.state = "off".to_string();
        st.buffer_sec = 0;
        st.buffer_cap_sec = cap;
        st.level = 0.0;
    }

    /// Changes the Listen length (`15..=120` s). Shortening immediately drops older audio.
    pub fn set_buffer_seconds(&self, secs: u32) {
        let clamped = secs.clamp(MIN_BUFFER_SECS, MAX_BUFFER_SECS);
        let new_cap = clamped as usize * TARGET_RATE as usize;
        let cur_sec = {
            let mut b = lock(&self.buf);
            b.buffer_secs = clamped;
            if b.ring.capacity() != new_cap {
                let existing = b.ring.snapshot();
                let mut next = RingBuffer::new(new_cap);
                next.push(&existing);
                b.ring = next;
            }
            b.ring.seconds(TARGET_RATE).round() as u32
        };
        let mut st = lock(&self.status);
        st.buffer_cap_sec = clamped;
        st.buffer_sec = cur_sec;
    }

    /// Writes captured samples ONLY if capture is still enabled on the exact same epoch.
    pub fn push_if_active(&self, expected_epoch: u64, samples: &[i16]) -> Option<f32> {
        let mut b = lock(&self.buf);
        if !b.enabled || b.epoch != expected_epoch {
            return None;
        }
        b.ring.push(samples);
        Some(b.ring.seconds(TARGET_RATE))
    }

    /// Appends silence frames ONLY if capture is still enabled on the exact same epoch.
    pub fn push_silence_if_active(&self, expected_epoch: u64, n: usize) -> Option<f32> {
        let mut b = lock(&self.buf);
        if !b.enabled || b.epoch != expected_epoch {
            return None;
        }
        if n > 0 {
            b.ring.push_silence(n);
        }
        Some(b.ring.seconds(TARGET_RATE))
    }

    /// Turns Meeting off and wipes every audio sample when a laptop sleep/wake jump occurred.
    /// Returns `true` if Meeting was turned off and wiped.
    pub fn handle_sleep_wake(
        &self,
        prev_wall_ms: u64,
        prev_mono_ms: u64,
        now_wall_ms: u64,
        now_mono_ms: u64,
    ) -> bool {
        if !detect_sleep_wake(prev_wall_ms, prev_mono_ms, now_wall_ms, now_mono_ms) {
            return false;
        }
        if !self.is_enabled() && self.snapshot().is_empty() {
            return false;
        }
        self.stop_and_wipe();
        true
    }

    pub fn snapshot(&self) -> Vec<i16> {
        lock(&self.buf).ring.snapshot()
    }

    pub fn status(&self) -> MeetingStatus {
        lock(&self.status).clone()
    }

    fn set_status_state(&self, state: &str) {
        let mut st = lock(&self.status);
        st.state = state.to_string();
        if state == "off" || state == "device_lost" {
            st.level = 0.0;
        }
    }

    fn update_meter(&self, state: &str, buffer_secs: f32, level: f32) {
        let mut st = lock(&self.status);
        st.state = state.to_string();
        st.buffer_sec = buffer_secs.round() as u32;
        st.level = level;
    }
}

impl Default for AudioControl {
    fn default() -> Self {
        Self::new(DEFAULT_BUFFER_SECS)
    }
}

enum SessionEnd {
    DeviceChanged,
    Disabled,
}

fn es<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub fn spawn<F>(control: Arc<AudioControl>, on_status: F)
where
    F: Fn(MeetingStatus) + Send + 'static,
{
    let _ = thread::Builder::new()
        .name("wally-audio".to_string())
        .spawn(move || supervise(&control, &on_status));
}

fn supervise<F: Fn(MeetingStatus)>(control: &AudioControl, on_status: &F) {
    let _ = initialize_mta();
    let mut attempt = 0usize;
    let mut last_sent: Option<MeetingStatus> = None;

    let emit_if_changed = |st: MeetingStatus, last: &mut Option<MeetingStatus>| {
        let changed = match last {
            Some(prev) => {
                prev.state != st.state
                    || prev.buffer_sec != st.buffer_sec
                    || prev.buffer_cap_sec != st.buffer_cap_sec
            }
            None => true,
        };
        if changed {
            *last = Some(st.clone());
            on_status(st);
        }
    };

    loop {
        let Some(epoch) = control.active_epoch() else {
            emit_if_changed(control.status(), &mut last_sent);
            thread::sleep(Duration::from_millis(120));
            continue;
        };

        let outcome = catch_unwind(AssertUnwindSafe(|| run_session(control, epoch, on_status)));
        match outcome {
            Ok(Ok(SessionEnd::Disabled)) => {
                attempt = 0;
                emit_if_changed(control.status(), &mut last_sent);
            }
            Ok(Ok(SessionEnd::DeviceChanged)) => {
                if control.active_epoch() == Some(epoch) {
                    control.set_status_state("recovering");
                    emit_if_changed(control.status(), &mut last_sent);
                }
                attempt = 0;
            }
            Ok(Err(_)) | Err(_) => {
                if control.active_epoch() == Some(epoch) {
                    control.set_status_state("device_lost");
                    emit_if_changed(control.status(), &mut last_sent);
                    let secs = BACKOFF_SECS[attempt.min(BACKOFF_SECS.len() - 1)];
                    attempt += 1;
                    thread::sleep(Duration::from_secs(secs));
                }
            }
        }
    }
}

fn run_session<F: Fn(MeetingStatus)>(
    control: &AudioControl,
    epoch: u64,
    on_status: &F,
) -> Result<SessionEnd, String> {
    let enumerator = DeviceEnumerator::new().map_err(es)?;
    // ONLY opens the default RENDER (playback/output) device — NEVER a microphone!
    let device = enumerator
        .get_default_device(Direction::Render)
        .map_err(es)?;
    let device_id = device.get_id().map_err(es)?;

    let mut client = device.get_iaudioclient().map_err(es)?;
    let mix = client.get_mixformat().map_err(es)?;
    let channels = usize::from(mix.get_nchannels());
    let rate = mix.get_samplespersec();
    let bits = mix.get_bitspersample();
    let is_float = matches!(mix.get_subformat(), Ok(SampleType::Float));
    let format = SampleFormat::from_wasapi(bits, is_float)
        .ok_or_else(|| format!("unsupported format: {bits}-bit float={is_float}"))?;
    let block_align = mix.get_blockalign() as usize;
    if block_align == 0 || channels == 0 {
        return Err("invalid mix format".to_string());
    }
    let (default_period, _) = client.get_device_period().map_err(es)?;

    // Loopback capture on a render device (still speaker output, NOT microphone).
    client
        .initialize_client(
            &mix,
            Direction::Capture,
            StreamMode::EventsShared {
                autoconvert: false,
                buffer_duration_hns: default_period.max(200_000),
            },
            None,
        )
        .map_err(es)?;
    let event = client.set_get_eventhandle().map_err(es)?;
    let capture = client.get_audiocaptureclient().map_err(es)?;
    client.start_stream().map_err(es)?;

    let clock = Instant::now();
    let mut aligner = TimeAligner::new(TARGET_RATE);
    let mut meter = LevelMeter::new();
    let mut converter = Converter::new(format, channels, rate);
    let mut queue: VecDeque<u8> = VecDeque::with_capacity(block_align * 4096);
    let mut last_poll = Instant::now();
    let mut last_tick = Instant::now();
    let mut last_emit = Instant::now();
    let mut prev_wall_ms = now_wall_ms();
    let mut prev_mono_ms = 0u64;
    let mut last_sent_state = String::new();
    let mut last_sent_sec = u32::MAX;
    let mut last_sent_cap = u32::MAX;

    let outcome = loop {
        if control.active_epoch() != Some(epoch) {
            break Ok(SessionEnd::Disabled);
        }
        let _ = event.wait_for_event(EVENT_TIMEOUT_MS);
        let cur_wall_ms = now_wall_ms();
        let cur_mono_ms = clock.elapsed().as_millis() as u64;
        if control.handle_sleep_wake(prev_wall_ms, prev_mono_ms, cur_wall_ms, cur_mono_ms) {
            break Ok(SessionEnd::Disabled);
        }
        prev_wall_ms = cur_wall_ms;
        prev_mono_ms = cur_mono_ms;
        if control.active_epoch() != Some(epoch) {
            break Ok(SessionEnd::Disabled);
        }

        let now = Instant::now();
        let dt_ms = now.duration_since(last_tick).as_secs_f32() * 1000.0;
        last_tick = now;

        let drained: Result<(), String> = (|| {
            while capture.get_next_packet_size().map_err(es)?.unwrap_or(0) > 0 {
                capture.read_from_device_to_deque(&mut queue).map_err(es)?;
            }
            Ok(())
        })();
        if let Err(e) = drained {
            break Err(e);
        }

        let frames = queue.len() / block_align;
        let buf_secs = if frames > 0 {
            let bytes: Vec<u8> = queue.drain(..frames * block_align).collect();
            let block = converter.process(&bytes);
            aligner.on_data(block.samples.len());
            meter.update(to_meter(block.rms), dt_ms);
            match control.push_if_active(epoch, &block.samples) {
                Some(sec) => sec,
                None => break Ok(SessionEnd::Disabled),
            }
        } else {
            let wall_ms = clock.elapsed().as_millis() as u64;
            let fill = aligner.silence_needed(wall_ms);
            meter.update(0.0, dt_ms);
            match control.push_silence_if_active(epoch, fill) {
                Some(sec) => sec,
                None => break Ok(SessionEnd::Disabled),
            }
        };

        control.update_meter("capturing", buf_secs, meter.value());
        if last_emit.elapsed() >= Duration::from_millis(250) {
            let st = control.status();
            if st.state != last_sent_state
                || st.buffer_sec != last_sent_sec
                || st.buffer_cap_sec != last_sent_cap
            {
                last_sent_state = st.state.clone();
                last_sent_sec = st.buffer_sec;
                last_sent_cap = st.buffer_cap_sec;
                last_emit = Instant::now();
                on_status(st);
            }
        }

        if last_poll.elapsed() >= DEVICE_POLL {
            last_poll = Instant::now();
            match enumerator
                .get_default_device(Direction::Render)
                .and_then(|d| d.get_id())
            {
                Ok(id) if id != device_id => break Ok(SessionEnd::DeviceChanged),
                Ok(_) => {}
                Err(e) => break Err(format!("device poll failed: {e}")),
            }
        }
    };

    let _ = client.stop_stream();
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::wav::{has_enough_speech, trim_silence, SILENCE_RMS_THRESHOLD};

    #[test]
    fn meeting_off_and_panic_wipe_buffer_and_reject_inflight_write() {
        let ctrl = AudioControl::new(15);
        let e1 = ctrl.enable();
        assert!(ctrl.push_if_active(e1, &[1234i16; 1_000]).is_some());
        assert_eq!(ctrl.snapshot().len(), 1_000);

        // Meeting off / Panic stops capture, bumps epoch, and wipes buffer.
        ctrl.stop_and_wipe();
        assert!(!ctrl.is_enabled());
        assert!(ctrl.snapshot().is_empty());

        // Even if capture was mid-write holding e1, writing fails.
        assert!(ctrl.push_if_active(e1, &[9999i16; 500]).is_none());
        assert!(ctrl.push_silence_if_active(e1, 500).is_none());
        assert!(ctrl.snapshot().is_empty());

        // Even after Meeting is turned back ON (e2), stale e1 STILL cannot write!
        let e2 = ctrl.enable();
        assert_ne!(e1, e2);
        assert!(ctrl.push_if_active(e1, &[9999i16; 500]).is_none());
        assert!(ctrl.snapshot().is_empty());
        // Fresh e2 writes work normally.
        assert!(ctrl.push_if_active(e2, &[777i16; 200]).is_some());
        assert_eq!(ctrl.snapshot().len(), 200);
    }

    #[test]
    fn shortening_listen_length_drops_older_audio_immediately() {
        let ctrl = AudioControl::new(30);
        let e = ctrl.enable();
        let fifteen_s = 15 * TARGET_RATE as usize;
        // First 15 s = old samples (1), last 15 s = newer samples (2).
        ctrl.push_if_active(e, &vec![1i16; fifteen_s]).unwrap();
        ctrl.push_if_active(e, &vec![2i16; fifteen_s]).unwrap();
        assert_eq!(ctrl.snapshot().len(), fifteen_s * 2);

        ctrl.set_buffer_seconds(15);
        let snap = ctrl.snapshot();
        assert_eq!(snap.len(), fifteen_s);
        assert!(snap.iter().all(|&s| s == 2));
    }

    #[test]
    fn listen_length_counts_real_time_across_long_silence() {
        let ctrl = AudioControl::new(15);
        let e = ctrl.enable();
        let mut aligner = TimeAligner::new(TARGET_RATE);

        // 5 s of loud audio.
        let loud = vec![4000i16; 5 * TARGET_RATE as usize];
        ctrl.push_if_active(e, &loud).unwrap();
        aligner.on_data(loud.len());

        // 15 s of real wall-clock silence follows (total 20 s elapsed on a 15 s buffer).
        let silence_fill = aligner.silence_needed(20_000);
        assert_eq!(silence_fill, 15 * TARGET_RATE as usize);
        ctrl.push_silence_if_active(e, silence_fill).unwrap();

        let snap = ctrl.snapshot();
        let trimmed = trim_silence(&snap, TARGET_RATE, SILENCE_RMS_THRESHOLD);
        assert!(trimmed.is_empty());
        assert!(!has_enough_speech(trimmed, TARGET_RATE));
    }

    #[test]
    fn sleep_wake_turns_meeting_off_and_wipes_audio() {
        let ctrl = AudioControl::new(30);
        let e1 = ctrl.enable();
        ctrl.push_if_active(e1, &[3000i16; 16_000]).unwrap();
        assert!(ctrl.is_enabled());
        assert_eq!(ctrl.snapshot().len(), 16_000);

        // Normal tick (1 second wall, 1 second monotonic) keeps Meeting on and audio intact.
        assert!(!ctrl.handle_sleep_wake(10_000, 1_000, 11_000, 2_000));
        assert!(ctrl.is_enabled());
        assert_eq!(ctrl.snapshot().len(), 16_000);

        // Sleep jump (30 seconds wall, 1 second monotonic) turns Meeting off and wipes audio.
        assert!(ctrl.handle_sleep_wake(11_000, 2_000, 41_000, 3_000));
        assert!(!ctrl.is_enabled());
        assert_eq!(ctrl.status().state, "off");
        assert!(ctrl.snapshot().is_empty());
        // Stale epoch write from before sleep is rejected.
        assert!(ctrl.push_if_active(e1, &[123i16; 500]).is_none());
        assert!(ctrl.snapshot().is_empty());
    }

    #[test]
    fn loopback_only_opens_render_device_and_never_writes_files() {
        let src = include_str!("loopback.rs");
        let prod_src = src.split("#[cfg(test)]").next().unwrap_or(src);
        let wav_src = include_str!("wav.rs");
        let wav_prod = wav_src.split("#[cfg(test)]").next().unwrap_or(wav_src);
        // Verify production code never requests a microphone input device.
        assert!(!prod_src.contains("get_default_device(Direction::Capture)"));
        assert!(prod_src.contains("get_default_device(Direction::Render)"));
        // Verify production audio code contains no disk writes.
        for forbidden in ["std::fs::write", "File::create", "OpenOptions"] {
            assert!(!prod_src.contains(forbidden));
            assert!(!wav_prod.contains(forbidden));
        }
    }
}
