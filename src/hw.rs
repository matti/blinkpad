//! Linux hardware backend for ThinkPad LEDs (`/sys/class/leds`, `/proc/acpi/ibm/led`,
//! `/proc/acpi/call`, and `fprintd-verify`).

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcCommand, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::led::{
    AcpiLedMode, DEFAULT_EC_PATH, KNOWN_LEDS, LedId, RestorePolicy, format_acpi_led_cmd,
    normalize_acpi_ec_path,
};
use crate::pwm::{Effect, PwmConfig, PwmScheduler};

const SYS_LEDS: &str = "/sys/class/leds";
const IBM_LED_PATH: &str = "/proc/acpi/ibm/led";
const ACPI_CALL_PATH: &str = "/proc/acpi/call";

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_stop_signal(_sig: libc::c_int) {
    STOP_REQUESTED.store(true, Ordering::SeqCst);
}

pub fn install_signal_handlers() {
    STOP_REQUESTED.store(false, Ordering::SeqCst);
    unsafe {
        libc::signal(
            libc::SIGINT,
            handle_stop_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            handle_stop_signal as *const () as libc::sighandler_t,
        );
    }
}

pub fn stop_requested() -> bool {
    STOP_REQUESTED.load(Ordering::SeqCst)
}

pub fn clear_stop_request() {
    STOP_REQUESTED.store(false, Ordering::SeqCst);
}

/// Discovered LED backend on the local machine.
#[derive(Debug, Clone)]
pub enum ResolvedBackend {
    Sysfs {
        dir: PathBuf,
        max_brightness: u32,
        ibm_index: Option<u8>,
    },
    AcpiCall {
        ec_path: String,
        index: u8,
    },
}

/// Snapshot of a detected LED for `blinkpad list`.
#[derive(Debug, Clone)]
pub struct LedStatus {
    pub id: LedId,
    pub available: bool,
    pub backend_label: String,
    pub state_label: String,
    pub color: &'static str,
    pub supports_pwm: bool,
}

/// Hardware environment probed once at startup.
#[derive(Debug, Clone)]
pub struct Hardware {
    pub ec_path: String,
    pub has_ibm_led: bool,
    pub has_acpi_call: bool,
    pub cam_led_dir: Option<PathBuf>,
    pub caps_led_dir: Option<PathBuf>,
}

impl Hardware {
    pub fn probe() -> Self {
        let ec_path = discover_ec_path().unwrap_or_else(|| DEFAULT_EC_PATH.to_string());
        let has_ibm_led = Path::new(IBM_LED_PATH).exists();
        let has_acpi_call = Path::new(ACPI_CALL_PATH).exists();
        let cam_led_dir = discover_privacy_led();
        let caps_led_dir = discover_capslock_led();
        Self {
            ec_path,
            has_ibm_led,
            has_acpi_call,
            cam_led_dir,
            caps_led_dir,
        }
    }

    pub fn resolve(&self, id: LedId) -> Option<ResolvedBackend> {
        match id {
            LedId::Power => sysfs_backend("tpacpi::power", Some(0)),
            LedId::Lid => sysfs_backend("tpacpi::lid_logo_dot", Some(10)),
            LedId::Mute => sysfs_backend("platform::mute", None),
            LedId::Mic => sysfs_backend("platform::micmute", None),
            LedId::Kbd => sysfs_backend("tpacpi::kbd_backlight", None),
            LedId::Cam => self.cam_led_dir.as_ref().map(|dir| ResolvedBackend::Sysfs {
                dir: dir.clone(),
                max_brightness: read_u32(&dir.join("max_brightness")).unwrap_or(1),
                ibm_index: None,
            }),
            LedId::Caps => self
                .caps_led_dir
                .as_ref()
                .map(|dir| ResolvedBackend::Sysfs {
                    dir: dir.clone(),
                    max_brightness: read_u32(&dir.join("max_brightness")).unwrap_or(1),
                    ibm_index: None,
                }),
            LedId::Esc => self.acpi_backend(6),
            LedId::SideOrange => self.acpi_backend(1),
            LedId::SideWhite => self.acpi_backend(2),
            LedId::AcpiEc(idx) => self.acpi_backend(idx),
        }
    }

    fn acpi_backend(&self, index: u8) -> Option<ResolvedBackend> {
        if self.has_acpi_call {
            Some(ResolvedBackend::AcpiCall {
                ec_path: self.ec_path.clone(),
                index,
            })
        } else {
            None
        }
    }

    pub fn list_status(&self) -> Vec<LedStatus> {
        KNOWN_LEDS
            .iter()
            .copied()
            .map(|id| {
                let spec = id.spec();
                match self.resolve(id) {
                    Some(ResolvedBackend::Sysfs {
                        dir,
                        max_brightness,
                        ..
                    }) => {
                        let name = dir
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("sysfs")
                            .to_string();
                        let br = read_u32(&dir.join("brightness")).unwrap_or(0);
                        let trig = read_active_trigger(&dir).unwrap_or_else(|| "none".to_string());
                        LedStatus {
                            id,
                            available: true,
                            backend_label: name,
                            state_label: format!("{br}/{max_brightness} [{trig}]"),
                            color: spec.color,
                            supports_pwm: spec.supports_pwm,
                        }
                    }
                    Some(ResolvedBackend::AcpiCall { index, .. }) => LedStatus {
                        id,
                        available: true,
                        backend_label: format!("acpi_call LED {index}"),
                        state_label: "ready".to_string(),
                        color: spec.color,
                        supports_pwm: spec.supports_pwm,
                    },
                    None => {
                        let hint = if spec.ec_index.is_some() && !self.has_acpi_call {
                            "needs acpi_call".to_string()
                        } else {
                            "not found".to_string()
                        };
                        LedStatus {
                            id,
                            available: false,
                            backend_label: hint,
                            state_label: "-".to_string(),
                            color: spec.color,
                            supports_pwm: spec.supports_pwm,
                        }
                    }
                }
            })
            .collect()
    }

    pub fn set_on(&self, id: LedId) -> io::Result<()> {
        let backend = self.require_backend(id)?;
        match backend {
            ResolvedBackend::Sysfs {
                dir,
                max_brightness,
                ibm_index,
            } => {
                if let Some(idx) = ibm_index
                    && self.has_ibm_led
                {
                    return write_ibm_led(idx, "on");
                }
                let _ = write_trigger(&dir, "none");
                write_sysfs_brightness(&dir, max_brightness)
            }
            ResolvedBackend::AcpiCall { ec_path, index } => {
                write_acpi_led(&ec_path, index, AcpiLedMode::On)
            }
        }
    }

    pub fn set_off(&self, id: LedId) -> io::Result<()> {
        let backend = self.require_backend(id)?;
        match backend {
            ResolvedBackend::Sysfs { dir, ibm_index, .. } => {
                if let Some(idx) = ibm_index
                    && self.has_ibm_led
                {
                    return write_ibm_led(idx, "off");
                }
                let _ = write_trigger(&dir, "none");
                write_sysfs_brightness(&dir, 0)
            }
            ResolvedBackend::AcpiCall { ec_path, index } => {
                write_acpi_led(&ec_path, index, AcpiLedMode::Off)
            }
        }
    }

    pub fn set_level(&self, id: LedId, level: u32) -> io::Result<()> {
        let backend = self.require_backend(id)?;
        match backend {
            ResolvedBackend::Sysfs {
                dir,
                max_brightness,
                ..
            } => {
                if level > max_brightness {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("level {level} exceeds max_brightness ({max_brightness})"),
                    ));
                }
                let _ = write_trigger(&dir, "none");
                write_sysfs_brightness(&dir, level)
            }
            ResolvedBackend::AcpiCall { ec_path, index } => {
                let mode = if level > 0 {
                    AcpiLedMode::On
                } else {
                    AcpiLedMode::Off
                };
                write_acpi_led(&ec_path, index, mode)
            }
        }
    }

    pub fn set_blink(&self, id: LedId) -> io::Result<()> {
        let backend = self.require_backend(id)?;
        match backend {
            ResolvedBackend::Sysfs {
                ibm_index: Some(idx),
                ..
            } if self.has_ibm_led => write_ibm_led(idx, "blink"),
            ResolvedBackend::AcpiCall { ec_path, index } => {
                write_acpi_led(&ec_path, index, AcpiLedMode::Blink)
            }
            ResolvedBackend::Sysfs { .. } => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!(
                    "LED '{id}' does not have hardware EC blink (use 'blinkpad breathe {id}' instead)"
                ),
            )),
        }
    }

    pub fn restore(&self, id: LedId) -> io::Result<()> {
        let Some(backend) = self.resolve(id) else {
            return Ok(());
        };
        match id.spec().restore {
            RestorePolicy::On => self.set_on(id),
            RestorePolicy::Off => self.set_off(id),
            RestorePolicy::Trigger(trig) => match backend {
                ResolvedBackend::Sysfs { dir, .. } => write_trigger(&dir, trig),
                ResolvedBackend::AcpiCall { ec_path, index } => {
                    write_acpi_led(&ec_path, index, AcpiLedMode::Off)
                }
            },
            RestorePolicy::Keep => Ok(()),
        }
    }

    pub fn restore_all(&self) {
        for &id in KNOWN_LEDS {
            let _ = self.restore(id);
        }
    }

    pub fn run_pwm(
        &self,
        leds: &[LedId],
        effect: Effect,
        config: PwmConfig,
        seconds: Option<f64>,
    ) -> io::Result<()> {
        if leds.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "no LEDs specified for PWM effect",
            ));
        }

        let mut writers = Vec::with_capacity(leds.len());
        for &id in leds {
            writers.push(self.open_pwm_writer(id)?);
        }

        clear_stop_request();
        let mut sched = PwmScheduler::new(writers.len(), config);
        let step_dur = sched.config().step_duration();
        let limit = seconds.map(Duration::from_secs_f64);
        let start = Instant::now();
        let mut slot: u32 = 0;

        let mut loop_err: Option<io::Error> = None;
        while !stop_requested() {
            let elapsed = start.elapsed();
            if let Some(max_dur) = limit
                && elapsed >= max_dur
            {
                break;
            }
            let writes = sched.tick(&effect, elapsed.as_secs_f64() * 1000.0, slot);
            for w in writes {
                if let Err(err) = writers[w.channel].write(w.on) {
                    loop_err = Some(err);
                    break;
                }
            }
            if loop_err.is_some() {
                break;
            }
            slot = slot.wrapping_add(1);
            thread::sleep(step_dur);
        }

        drop(writers);
        for &id in leds {
            let _ = self.restore(id);
        }

        match loop_err {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    pub fn bench(&self, id: LedId) -> io::Result<(f64, f64)> {
        let mut writer = self.open_pwm_writer(id)?;
        let start = Instant::now();
        let mut toggles: u64 = 0;
        let window = Duration::from_millis(500);

        while start.elapsed() < window {
            writer.write((toggles & 1) == 0)?;
            toggles += 1;
        }
        let dt = start.elapsed().as_secs_f64().max(1e-6);
        drop(writer);
        let _ = self.restore(id);
        let toggles_per_sec = (toggles as f64) / dt;
        Ok((toggles_per_sec, toggles_per_sec / 2.0))
    }

    pub fn run_green(&self, seconds: Option<f64>) -> io::Result<()> {
        let user = env::var("SUDO_USER")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| env::var("USER").ok())
            .unwrap_or_else(|| "root".to_string());

        let turned_off_white = self.set_off(LedId::Power).is_ok();

        let mut child = ProcCommand::new("fprintd-verify")
            .arg(&user)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| {
                if turned_off_white {
                    let _ = self.restore(LedId::Power);
                }
                io::Error::new(err.kind(), format!("failed to run fprintd-verify: {err}"))
            })?;

        clear_stop_request();
        let start = Instant::now();
        let limit = seconds.map(Duration::from_secs_f64);

        loop {
            if let Ok(Some(_)) = child.try_wait() {
                break;
            }
            if stop_requested() || limit.is_some_and(|d| start.elapsed() >= d) {
                unsafe {
                    libc::kill(child.id() as libc::pid_t, libc::SIGINT);
                }
                let _ = child.wait();
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }

        if turned_off_white {
            let _ = self.restore(LedId::Power);
        }
        Ok(())
    }

    fn require_backend(&self, id: LedId) -> io::Result<ResolvedBackend> {
        self.resolve(id).ok_or_else(|| {
            if id.spec().ec_index.is_some() && !self.has_acpi_call {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!(
                        "LED '{id}' requires the acpi_call kernel module (/proc/acpi/call not found)"
                    ),
                )
            } else {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("LED '{id}' was not detected on this system"),
                )
            }
        })
    }

    fn open_pwm_writer(&self, id: LedId) -> io::Result<PwmWriter> {
        let backend = self.require_backend(id)?;
        match backend {
            ResolvedBackend::Sysfs {
                dir,
                max_brightness,
                ..
            } => {
                let _ = write_trigger(&dir, "none");
                let file = OpenOptions::new()
                    .write(true)
                    .open(dir.join("brightness"))?;
                let on_bytes = max_brightness.to_string().into_bytes();
                Ok(PwmWriter::Sysfs { file, on_bytes })
            }
            ResolvedBackend::AcpiCall { ec_path, index } => {
                // Probe writability upfront so permission errors report cleanly.
                let _ = OpenOptions::new().write(true).open(ACPI_CALL_PATH)?;
                Ok(PwmWriter::AcpiCall {
                    on_cmd: format_acpi_led_cmd(&ec_path, index, AcpiLedMode::On).into_bytes(),
                    off_cmd: format_acpi_led_cmd(&ec_path, index, AcpiLedMode::Off).into_bytes(),
                })
            }
        }
    }
}

enum PwmWriter {
    Sysfs { file: File, on_bytes: Vec<u8> },
    AcpiCall { on_cmd: Vec<u8>, off_cmd: Vec<u8> },
}

impl PwmWriter {
    fn write(&mut self, on: bool) -> io::Result<()> {
        match self {
            Self::Sysfs { file, on_bytes } => {
                let bytes: &[u8] = if on { on_bytes } else { b"0" };
                file.write_all_at(bytes, 0)
            }
            Self::AcpiCall { on_cmd, off_cmd } => {
                let mut f = OpenOptions::new().write(true).open(ACPI_CALL_PATH)?;
                f.write_all(if on { on_cmd } else { off_cmd })
            }
        }
    }
}

fn sysfs_backend(name: &str, ibm_index: Option<u8>) -> Option<ResolvedBackend> {
    let dir = Path::new(SYS_LEDS).join(name);
    if !dir.is_dir() {
        return None;
    }
    let max_brightness = read_u32(&dir.join("max_brightness")).unwrap_or(1);
    Some(ResolvedBackend::Sysfs {
        dir,
        max_brightness,
        ibm_index,
    })
}

fn read_u32(path: &Path) -> Option<u32> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn read_active_trigger(dir: &Path) -> Option<String> {
    let content = fs::read_to_string(dir.join("trigger")).ok()?;
    let start = content.find('[')?;
    let end = content[start + 1..].find(']')?;
    Some(content[start + 1..start + 1 + end].to_string())
}

fn write_trigger(dir: &Path, trigger: &str) -> io::Result<()> {
    fs::write(dir.join("trigger"), format!("{trigger}\n"))
}

fn write_sysfs_brightness(dir: &Path, value: u32) -> io::Result<()> {
    fs::write(dir.join("brightness"), format!("{value}\n"))
}

fn write_ibm_led(index: u8, state: &str) -> io::Result<()> {
    fs::write(IBM_LED_PATH, format!("{index} {state}\n"))
}

fn write_acpi_led(ec_path: &str, index: u8, mode: AcpiLedMode) -> io::Result<()> {
    let cmd = format_acpi_led_cmd(ec_path, index, mode);
    fs::write(ACPI_CALL_PATH, cmd)
}

fn discover_ec_path() -> Option<String> {
    fn walk(dir: &Path, depth: usize) -> Option<String> {
        if depth == 0 {
            return None;
        }
        let entries = fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with("PNP0C09:") {
                if let Ok(raw) = fs::read_to_string(path.join("path")) {
                    return Some(normalize_acpi_ec_path(&raw));
                }
            } else if (name_str.starts_with("LNXSYBUS")
                || name_str.starts_with("PNP0A08")
                || name_str.starts_with("device:"))
                && path.is_dir()
                && let Some(found) = walk(&path, depth - 1)
            {
                return Some(found);
            }
        }
        None
    }
    walk(Path::new("/sys/devices/LNXSYSTM:00"), 5)
}

fn discover_privacy_led() -> Option<PathBuf> {
    let mut matches: Vec<PathBuf> = fs::read_dir(SYS_LEDS)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with("::privacy_led"))
        })
        .collect();
    matches.sort();
    // On dual INT3472 ThinkPads (e.g. X1 Carbon Gen 14), TBE20A1_00 is the active privacy LED.
    matches.pop()
}

fn discover_capslock_led() -> Option<PathBuf> {
    // Prefer a virtual keyboard LED (for example from lnxmac/keyd) so EV_LED forwarding works.
    if let Ok(entries) = fs::read_dir("/sys/class/input") {
        let mut virtual_match = None;
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !fname.starts_with("input") {
                continue;
            }
            let led_dir = Path::new(SYS_LEDS).join(format!("{fname}::capslock"));
            if !led_dir.is_dir() {
                continue;
            }
            if let Ok(name) = fs::read_to_string(path.join("name")) {
                let lower = name.to_ascii_lowercase();
                if lower.contains("virtual") || lower.contains("lnxmac") || lower.contains("keyd") {
                    virtual_match = Some(led_dir);
                }
            }
        }
        if virtual_match.is_some() {
            return virtual_match;
        }
    }

    let mut matches: Vec<PathBuf> = fs::read_dir(SYS_LEDS)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with("::capslock"))
        })
        .collect();
    matches.sort();
    matches.into_iter().next()
}
