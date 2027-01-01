//! Single-owner supervised USB mirroring session with reconnect backoff (1, 2, 4, 5, 5... s).
//! Ported from `reference/sally/src-tauri/src/session.rs` for Step 3A:
//! - Video only (`audio=false`, `control=false` locked off in 3A; 3B adds Control & scrolling).
//! - Monotonic generation guard (`active_gen`) + `running` flag ensure late video frames from
//!   before Stop or Panic are NEVER emitted or drawn, while Start still works afterwards.
//! - Panic calls `panic_stop_async()`, which stops immediately without waiting on `adb`, clears
//!   Freeze and Control, and never auto-reconnects (NO `reconnect_after_panic`).
//! - Never runs `adb kill-server` (only kills Wally's own child process and removes its forward).

use crate::phone::adb::{
    parse_adb_devices, resolve_scrcpy_folder, run_adb, validate_scrcpy_folder, DeviceSelection,
    ScrcpyFolderInfo, PINNED_SCRCPY_VERSION,
};
use crate::phone::status::{msg, ConnectionState, DeviceChoice, StatusSnapshot};
use crate::phone::video::{
    encode_frame_msg, encode_session_msg, parse_header, read_exact_stoppable, read_stream_preamble,
    StreamHeader,
};
use crate::settings_store::{compute_max_size, PhoneSettings};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const SERVER_REMOTE: &str = "/data/local/tmp/scrcpy-server.jar";
const LOCAL_PORT: u16 = 27183;

/// Exact reconnect backoff schedule: 1, 2, 4, then every 5 seconds.
pub fn backoff_secs(attempt: u32) -> u64 {
    match attempt {
        0 => 1,
        1 => 2,
        2 => 4,
        _ => 5,
    }
}

fn now_epoch_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// Computes the next reconnect attempt counter.
/// Resets to `0` once an attempt went live so a later drop starts back at 1 s backoff.
pub fn next_attempt(current: u32, went_live: bool) -> u32 {
    if went_live {
        0
    } else {
        current.saturating_add(1)
    }
}

/// Checks whether the wall clock jumped ahead of the monotonic clock (laptop sleep/wake).
pub fn detect_sleep_wake(
    prev_wall_ms: u64,
    prev_mono_ms: u64,
    now_wall_ms: u64,
    now_mono_ms: u64,
) -> bool {
    let wall_delta = now_wall_ms.saturating_sub(prev_wall_ms);
    let mono_delta = now_mono_ms.saturating_sub(prev_mono_ms);
    wall_delta > mono_delta.saturating_add(5_000)
}

/// Pure frame-acceptance check used before sending any video packet.
pub fn accept_frame_for_gen(my_gen: u64, active_gen: u64, stopped: bool, running: bool) -> bool {
    running && !stopped && my_gen == active_gen
}

/// Owns the single active mirroring loop. Safe to share via `Arc`.
pub struct SessionManager {
    active_gen: Arc<AtomicU64>,
    running: Arc<AtomicBool>,
    stop_flag: Arc<Mutex<Arc<AtomicBool>>>,
    child: Arc<Mutex<Option<Child>>>,
    video_size: Arc<Mutex<(u32, u32)>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    status: Arc<Mutex<StatusSnapshot>>,
    folder_info: Mutex<Option<ScrcpyFolderInfo>>,
    preferred_serial: Mutex<Option<String>>,
    quality_mode: Arc<Mutex<String>>,
    frozen: Arc<AtomicBool>,
    control_on: Arc<AtomicBool>,
    app: Mutex<Option<AppHandle>>,
    app_resource_dir: Mutex<Option<PathBuf>>,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self {
            active_gen: Arc::new(AtomicU64::new(0)),
            running: Arc::new(AtomicBool::new(false)),
            stop_flag: Arc::new(Mutex::new(Arc::new(AtomicBool::new(true)))),
            child: Arc::new(Mutex::new(None)),
            video_size: Arc::new(Mutex::new((720, 1600))),
            worker: Mutex::new(None),
            status: Arc::new(Mutex::new(StatusSnapshot::default())),
            folder_info: Mutex::new(None),
            preferred_serial: Mutex::new(None),
            quality_mode: Arc::new(Mutex::new("balanced".to_string())),
            frozen: Arc::new(AtomicBool::new(false)),
            control_on: Arc::new(AtomicBool::new(false)),
            app: Mutex::new(None),
            app_resource_dir: Mutex::new(None),
        }
    }
}

impl SessionManager {
    pub fn attach_app(&self, app: AppHandle, resource_dir: Option<PathBuf>) {
        *self.app.lock().unwrap_or_else(|e| e.into_inner()) = Some(app);
        *self
            .app_resource_dir
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = resource_dir;
    }

    pub fn current_status(&self) -> StatusSnapshot {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn active_generation(&self) -> u64 {
        self.active_gen.load(Ordering::SeqCst)
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen.load(Ordering::SeqCst)
    }

    pub fn is_control_on(&self) -> bool {
        self.control_on.load(Ordering::SeqCst)
    }

    /// Returns `true` only if frames from `my_gen` are still allowed to be emitted.
    pub fn should_emit_frame(&self, my_gen: u64) -> bool {
        let stopped = self
            .stop_flag
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .load(Ordering::SeqCst);
        accept_frame_for_gen(
            my_gen,
            self.active_gen.load(Ordering::SeqCst),
            stopped,
            self.running.load(Ordering::SeqCst),
        )
    }

    /// Validates Wally's own `resources/scrcpy` folder and updates status.
    pub fn check_bundled_resources(&self) -> Result<ScrcpyFolderInfo, String> {
        let res_dir = self
            .app_resource_dir
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let folder = resolve_scrcpy_folder(res_dir.as_deref())
            .ok_or_else(|| msg::RESOURCES_MISSING.to_string())?;
        match validate_scrcpy_folder(&folder) {
            Ok(info) => {
                *self.folder_info.lock().unwrap_or_else(|e| e.into_inner()) = Some(info.clone());
                let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
                s.adb_version = info.adb_version.clone();
                if !self.running.load(Ordering::SeqCst) {
                    s.state = ConnectionState::Idle;
                    s.message = "Ready".to_string();
                }
                drop(s);
                self.emit_status();
                Ok(info)
            }
            Err(err) => {
                *self.folder_info.lock().unwrap_or_else(|e| e.into_inner()) = None;
                let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
                s.state = ConnectionState::Disconnected;
                s.message = err.clone();
                drop(s);
                self.emit_status();
                Err(err)
            }
        }
    }

    pub fn folder_info(&self) -> Option<ScrcpyFolderInfo> {
        self.folder_info
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn apply_phone_settings(&self, phone: &PhoneSettings) -> bool {
        *self
            .preferred_serial
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = phone.preferred_serial.clone();
        let quality_changed = {
            let mut q = self.quality_mode.lock().unwrap_or_else(|e| e.into_inner());
            let changed = *q != phone.quality_mode;
            *q = phone.quality_mode.clone();
            changed
        };
        {
            let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
            s.quality_mode = phone.quality_mode.clone();
        }
        self.emit_status();
        quality_changed
    }

    /// Forces an immediate stream reconnect when quality changes while mirroring is running.
    /// Runs child cleanup on a background thread so Settings responds immediately.
    pub fn force_reconnect(&self) {
        if !self.is_running() {
            return;
        }
        let child_arc = Arc::clone(&self.child);
        let adb_path = self.folder_info().map(|i| i.adb_path).unwrap_or_default();
        let _ = thread::Builder::new()
            .name("wally-phone-quality-restart".to_string())
            .spawn(move || {
                cleanup_process(&child_arc, &adb_path);
            });
    }

    pub fn set_preferred_serial(&self, serial: Option<String>) {
        *self
            .preferred_serial
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = serial;
    }

    pub fn toggle_freeze(&self) -> bool {
        let next = !self.frozen.load(Ordering::SeqCst);
        self.frozen.store(next, Ordering::SeqCst);
        {
            let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
            s.frozen = next;
        }
        self.emit_status();
        next
    }

    pub fn report_decoder_unsupported(&self) {
        self.running.store(false, Ordering::SeqCst);
        {
            let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
            s.state = ConnectionState::Disconnected;
            s.message = msg::DECODER_NOT_SUPPORTED.to_string();
            s.running = false;
        }
        self.emit_status();
    }

    fn emit_status(&self) {
        let snap = self.current_status();
        if let Some(app) = self.app.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = app.emit("phone_status", snap);
        }
    }

    fn update_status<F: FnOnce(&mut StatusSnapshot)>(&self, app: &AppHandle, f: F) {
        let snap = {
            let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut s);
            s.clone()
        };
        let _ = app.emit("phone_status", snap);
    }

    /// Test helper: opens a generation as if Start was clicked, without spawning `adb`.
    #[cfg(test)]
    pub fn begin_test_session(&self) -> u64 {
        let my_gen = self.active_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let mut slot = self.stop_flag.lock().unwrap_or_else(|e| e.into_inner());
        slot.store(true, Ordering::SeqCst);
        *slot = Arc::new(AtomicBool::new(false));
        self.running.store(true, Ordering::SeqCst);
        let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
        s.running = true;
        s.stream_gen = my_gen;
        s.state = ConnectionState::Live;
        s.message = "Live".to_string();
        my_gen
    }

    /// Stops any existing loop cleanly and starts a single new supervised loop.
    pub fn start(
        self: &Arc<Self>,
        app: AppHandle,
        channel: Channel<InvokeResponseBody>,
    ) -> Result<u64, String> {
        let info = match self.folder_info() {
            Some(i) => i,
            None => self.check_bundled_resources()?,
        };

        // Bump generation and stop any previous worker so two loops can never run at once.
        let my_gen = self.active_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let my_stop = Arc::new(AtomicBool::new(false));
        {
            let mut slot = self.stop_flag.lock().unwrap_or_else(|e| e.into_inner());
            slot.store(true, Ordering::SeqCst);
            *slot = Arc::clone(&my_stop);
        }
        self.running.store(true, Ordering::SeqCst);
        // Control phone is always off at every start.
        self.control_on.store(false, Ordering::SeqCst);
        {
            let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
            s.running = true;
            s.control_on = false;
            s.stream_gen = my_gen;
        }

        cleanup_process(&self.child, &info.adb_path);
        if let Some(handle) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }

        let this = Arc::clone(self);
        let handle = thread::Builder::new()
            .name(format!("wally-phone-{my_gen}"))
            .spawn(move || {
                this.run_loop(my_gen, &app, &info, &channel, &my_stop);
            })
            .map_err(|e| format!("failed to spawn phone session thread: {e}"))?;

        *self.worker.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
        Ok(my_gen)
    }

    /// Stops mirroring cleanly and blocks late frames from the previous generation.
    pub fn stop(&self) {
        let next_gen = self.active_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.running.store(false, Ordering::SeqCst);
        self.control_on.store(false, Ordering::SeqCst);
        {
            let slot = self.stop_flag.lock().unwrap_or_else(|e| e.into_inner());
            slot.store(true, Ordering::SeqCst);
        }
        let adb_path = self.folder_info().map(|i| i.adb_path).unwrap_or_default();
        cleanup_process(&self.child, &adb_path);
        if let Some(handle) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
        {
            let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
            s.state = ConnectionState::Idle;
            s.message = "Stopped".to_string();
            s.attempt = 0;
            s.running = false;
            s.control_on = false;
            s.stream_gen = next_gen;
        }
        self.emit_status();
    }

    /// Immediate Panic stop called inside `panic_core()`.
    /// - Bumps generation and clears `running`, `frozen`, `control_on` right away.
    /// - Spawns background cleanup of Wally's child process and `adb forward` rule so Panic
    ///   NEVER blocks or waits on `adb` or the phone.
    /// - Never restarts or reconnects automatically.
    pub fn panic_stop_async(&self) -> StatusSnapshot {
        let next_gen = self.active_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.running.store(false, Ordering::SeqCst);
        self.frozen.store(false, Ordering::SeqCst);
        self.control_on.store(false, Ordering::SeqCst);
        {
            let slot = self.stop_flag.lock().unwrap_or_else(|e| e.into_inner());
            slot.store(true, Ordering::SeqCst);
        }
        let child_arc = Arc::clone(&self.child);
        let adb_path = self.folder_info().map(|i| i.adb_path).unwrap_or_default();
        let _ = thread::Builder::new()
            .name("wally-phone-panic-cleanup".to_string())
            .spawn(move || {
                cleanup_process(&child_arc, &adb_path);
            });
        // Detach worker join handle so Panic never blocks on a slow socket read.
        let _ = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        let snap = {
            let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
            s.state = ConnectionState::Idle;
            s.message = "Stopped".to_string();
            s.attempt = 0;
            s.running = false;
            s.frozen = false;
            s.control_on = false;
            s.stream_gen = next_gen;
            s.devices.clear();
            s.clone()
        };
        snap
    }

    /// Cleans up Wally's own child process and forward rule on Quit (never runs `adb kill-server`).
    pub fn cleanup_on_exit(&self) {
        self.active_gen.fetch_add(1, Ordering::SeqCst);
        self.running.store(false, Ordering::SeqCst);
        {
            let slot = self.stop_flag.lock().unwrap_or_else(|e| e.into_inner());
            slot.store(true, Ordering::SeqCst);
        }
        let adb_path = self.folder_info().map(|i| i.adb_path).unwrap_or_default();
        cleanup_process(&self.child, &adb_path);
    }

    fn is_cancelled(&self, my_gen: u64, stop: &AtomicBool) -> bool {
        stop.load(Ordering::SeqCst)
            || !self.running.load(Ordering::SeqCst)
            || self.active_gen.load(Ordering::SeqCst) != my_gen
    }

    fn run_loop(
        &self,
        my_gen: u64,
        app: &AppHandle,
        info: &ScrcpyFolderInfo,
        channel: &Channel<InvokeResponseBody>,
        stop: &AtomicBool,
    ) {
        let adb_path = info.adb_path.as_path();
        let server_path = info.server_path.as_path();
        let mut attempt: u32 = 0;

        while !self.is_cancelled(my_gen, stop) {
            let state = if attempt == 0 {
                ConnectionState::Connecting
            } else {
                ConnectionState::Reconnecting
            };
            self.update_status(app, |s| {
                s.state = state;
                s.message = if attempt == 0 {
                    "Connecting…".to_string()
                } else {
                    "Reconnecting…".to_string()
                };
                s.attempt = attempt;
            });

            let mut went_live = false;
            match self.run_one_attempt(
                my_gen,
                app,
                adb_path,
                server_path,
                channel,
                stop,
                &mut went_live,
            ) {
                Ok(()) => break,
                Err(SessionError::Stop) => break,
                Err(SessionError::WaitChoice(devices)) => {
                    self.update_status(app, |s| {
                        s.state = ConnectionState::Disconnected;
                        s.message = msg::SEVERAL_PHONES.to_string();
                        s.devices = devices;
                    });
                    sleep_stoppable(Duration::from_secs(2), my_gen, &self.active_gen, stop);
                    continue;
                }
                Err(SessionError::Retry(reason)) => {
                    if self.is_cancelled(my_gen, stop) {
                        break;
                    }
                    if went_live {
                        attempt = 0;
                    }
                    self.update_status(app, |s| {
                        s.state = ConnectionState::Reconnecting;
                        s.message = reason;
                        s.devices.clear();
                        s.attempt = attempt;
                    });
                }
            }

            cleanup_process(&self.child, adb_path);
            let wait = Duration::from_secs(backoff_secs(attempt));
            attempt = next_attempt(attempt, false);
            sleep_stoppable(wait, my_gen, &self.active_gen, stop);
        }

        cleanup_process(&self.child, adb_path);
    }

    #[allow(clippy::too_many_arguments)]
    fn run_one_attempt(
        &self,
        my_gen: u64,
        app: &AppHandle,
        adb_path: &Path,
        server_path: &Path,
        channel: &Channel<InvokeResponseBody>,
        stop: &AtomicBool,
        went_live: &mut bool,
    ) -> Result<(), SessionError> {
        let raw_devs = run_adb(adb_path, &["devices", "-l"]).map_err(SessionError::Retry)?;
        let pref = self
            .preferred_serial
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();

        let (serial, label) = match parse_adb_devices(&raw_devs, pref.as_deref()) {
            DeviceSelection::Ready { serial, label } => (serial, label),
            DeviceSelection::Unauthorized => {
                return Err(SessionError::Retry(msg::TAP_ALLOW.to_string()));
            }
            DeviceSelection::NoneFound => {
                return Err(SessionError::Retry(msg::NO_PHONE_FOUND.to_string()));
            }
            DeviceSelection::Multiple(list) => {
                return Err(SessionError::WaitChoice(list));
            }
        };

        if self.is_cancelled(my_gen, stop) {
            return Err(SessionError::Stop);
        }

        let server_str = server_path.to_string_lossy().to_string();
        run_adb(
            adb_path,
            &["-s", &serial, "push", &server_str, SERVER_REMOTE],
        )
        .map_err(SessionError::Retry)?;

        let scid = format!("{:08x}", (now_epoch_ms() as u32) & 0x7fff_ffff);
        let port_spec = format!("tcp:{LOCAL_PORT}");
        let socket_spec = format!("localabstract:scrcpy_{scid}");
        run_adb(
            adb_path,
            &["-s", &serial, "forward", &port_spec, &socket_spec],
        )
        .map_err(SessionError::Retry)?;

        let mode = self
            .quality_mode
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let (short_side, max_fps, bitrate) = crate::settings_store::quality_params(&mode);
        let (vw, vh) = *self.video_size.lock().unwrap_or_else(|e| e.into_inner());
        let max_size = compute_max_size(short_side, vw, vh);
        // Step 3A: video=true, audio=false, control=false (Control phone arrives in Step 3B).
        let cmd_str = format!(
            "CLASSPATH={SERVER_REMOTE} app_process / com.genymobile.scrcpy.Server {PINNED_SCRCPY_VERSION} \
             scid={scid} log_level=info video=true audio=false control=false \
             video_codec=h264 max_size={max_size} video_bit_rate={bitrate} max_fps={max_fps} \
             stay_awake=true clipboard_autosync=false tunnel_forward=true"
        );
        let mut cmd = Command::new(adb_path);
        cmd.args(["-s", &serial, "shell", &cmd_str])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let child = cmd
            .spawn()
            .map_err(|e| SessionError::Retry(format!("could not start server: {e}")))?;
        *self.child.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);

        let mut stream = connect_with_dummy_byte(LOCAL_PORT, my_gen, &self.active_gen, stop)
            .map_err(SessionError::Retry)?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(1000)));

        let device_name = read_stream_preamble(&mut stream, stop).map_err(SessionError::Retry)?;
        if self.is_cancelled(my_gen, stop) {
            return Err(SessionError::Stop);
        }

        let display_name = if device_name.is_empty() {
            label
        } else {
            device_name
        };

        *went_live = true;
        self.update_status(app, |s| {
            s.state = ConnectionState::Live;
            s.message = "Live".to_string();
            s.device_name = display_name;
            s.devices.clear();
            s.attempt = 0;
            s.stream_gen = my_gen;
        });

        let mut hdr = [0u8; 12];
        let mut payload = Vec::<u8>::with_capacity(256 * 1024);

        while !self.is_cancelled(my_gen, stop) {
            if !read_exact_stoppable(&mut stream, &mut hdr, stop).map_err(SessionError::Retry)? {
                return Err(SessionError::Stop);
            }
            match parse_header(&hdr).map_err(SessionError::Retry)? {
                StreamHeader::Session { width, height, .. } => {
                    if !self.should_emit_frame(my_gen) {
                        return Err(SessionError::Stop);
                    }
                    *self.video_size.lock().unwrap_or_else(|e| e.into_inner()) = (width, height);
                    self.update_status(app, |s| {
                        s.video_size = [width, height];
                    });
                    let msg = encode_session_msg(my_gen, width, height);
                    if channel.send(InvokeResponseBody::Raw(msg)).is_err() {
                        return Ok(());
                    }
                }
                StreamHeader::Frame {
                    pts_us,
                    config,
                    key_frame,
                    size,
                } => {
                    payload.resize(size as usize, 0);
                    if !read_exact_stoppable(&mut stream, &mut payload, stop)
                        .map_err(SessionError::Retry)?
                    {
                        return Err(SessionError::Stop);
                    }
                    if !self.should_emit_frame(my_gen) {
                        return Err(SessionError::Stop);
                    }
                    let recv_ms = now_epoch_ms();
                    let msg =
                        encode_frame_msg(my_gen, config, key_frame, pts_us, recv_ms, &payload);
                    if channel.send(InvokeResponseBody::Raw(msg)).is_err() {
                        return Ok(());
                    }
                }
            }
        }
        Err(SessionError::Stop)
    }
}

enum SessionError {
    Stop,
    WaitChoice(Vec<DeviceChoice>),
    Retry(String),
}

fn connect_with_dummy_byte(
    port: u16,
    my_gen: u64,
    active_gen: &AtomicU64,
    stop: &AtomicBool,
) -> Result<TcpStream, String> {
    use std::io::Read;
    for _ in 0..40 {
        if stop.load(Ordering::SeqCst) || active_gen.load(Ordering::SeqCst) != my_gen {
            return Err("stopped".to_string());
        }
        if let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) {
            let _ = s.set_nodelay(true);
            let _ = s.set_read_timeout(Some(Duration::from_millis(400)));
            let mut dummy = [0u8; 1];
            if s.read_exact(&mut dummy).is_ok() {
                return Ok(s);
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("Timed out connecting to scrcpy-server".to_string())
}

fn sleep_stoppable(dur: Duration, my_gen: u64, active_gen: &AtomicU64, stop: &AtomicBool) {
    let steps = (dur.as_millis() / 100).max(1);
    for _ in 0..steps {
        if stop.load(Ordering::SeqCst) || active_gen.load(Ordering::SeqCst) != my_gen {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn cleanup_process(child_slot: &Arc<Mutex<Option<Child>>>, adb_path: &Path) {
    if let Some(mut c) = child_slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    if !adb_path.as_os_str().is_empty() && adb_path.is_file() {
        let port_spec = format!("tcp:{LOCAL_PORT}");
        let _ = run_adb(adb_path, &["forward", "--remove", &port_spec]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_backoff_matches_spec_schedule() {
        assert_eq!(backoff_secs(0), 1);
        assert_eq!(backoff_secs(1), 2);
        assert_eq!(backoff_secs(2), 4);
        assert_eq!(backoff_secs(3), 5);
        assert_eq!(backoff_secs(4), 5);
        assert_eq!(backoff_secs(99), 5);
    }

    #[test]
    fn reconnect_attempt_resets_after_live() {
        assert_eq!(next_attempt(0, false), 1);
        assert_eq!(next_attempt(1, false), 2);
        assert_eq!(next_attempt(4, false), 5);
        assert_eq!(next_attempt(5, true), 0);
        assert_eq!(backoff_secs(next_attempt(5, true)), 1);
        assert_eq!(next_attempt(u32::MAX, false), u32::MAX);
    }

    #[test]
    fn sleep_wake_detects_wall_clock_jump() {
        assert!(!detect_sleep_wake(1000, 1000, 2000, 2000));
        assert!(detect_sleep_wake(1000, 1000, 20_000, 2000));
    }

    #[test]
    fn generation_bump_prevents_duplicate_loops() {
        let mgr = SessionManager::default();
        assert_eq!(mgr.active_generation(), 0);
        mgr.stop();
        assert_eq!(mgr.active_generation(), 1);
        mgr.stop();
        assert_eq!(mgr.active_generation(), 2);
    }

    #[test]
    fn stop_blocks_late_frames_and_start_works_afterwards() {
        let mgr = SessionManager::default();
        let g1 = mgr.begin_test_session();
        assert!(mgr.should_emit_frame(g1));

        mgr.stop();
        assert!(!mgr.is_running());
        assert!(!mgr.should_emit_frame(g1));

        let g2 = mgr.begin_test_session();
        assert!(g2 > g1);
        assert!(!mgr.should_emit_frame(g1));
        assert!(mgr.should_emit_frame(g2));
    }

    #[test]
    fn apply_phone_settings_detects_quality_change() {
        let mgr = SessionManager::default();
        let mut p = PhoneSettings::default();
        assert!(!mgr.apply_phone_settings(&p));
        p.quality_mode = "clear".to_string();
        assert!(mgr.apply_phone_settings(&p));
        assert_eq!(mgr.current_status().quality_mode, "clear");
        assert!(!mgr.apply_phone_settings(&p));
    }
}
