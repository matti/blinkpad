//! Pure ThinkPad LED catalog, alias resolution, and ACPI command formatting.

use std::fmt;

pub const DEFAULT_EC_PATH: &str = r"\_SB.PC00.LPCB.EC";

/// Logical ThinkPad LED identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LedId {
    Power,
    Lid,
    Esc,
    SideOrange,
    SideWhite,
    Mute,
    Mic,
    Cam,
    Caps,
    Kbd,
    AcpiEc(u8),
}

/// How an LED should be restored on exit or `blinkpad reset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestorePolicy {
    On,
    Off,
    Trigger(&'static str),
    Keep,
}

/// ThinkPad ACPI `LED` method state byte (`0x00` off, `0x80` on, `0xc0` blink).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcpiLedMode {
    Off,
    On,
    Blink,
}

impl AcpiLedMode {
    pub const fn arg_byte(self) -> u8 {
        match self {
            Self::Off => 0x00,
            Self::On => 0x80,
            Self::Blink => 0xc0,
        }
    }
}

/// Static metadata for a known LED.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedSpec {
    pub id: LedId,
    pub canonical_name: &'static str,
    pub color: &'static str,
    pub description: &'static str,
    pub ec_index: Option<u8>,
    pub supports_pwm: bool,
    pub restore: RestorePolicy,
}

pub const KNOWN_LEDS: &[LedId] = &[
    LedId::Power,
    LedId::Lid,
    LedId::Esc,
    LedId::SideOrange,
    LedId::SideWhite,
    LedId::Mute,
    LedId::Mic,
    LedId::Cam,
    LedId::Caps,
    LedId::Kbd,
];

pub const DEFAULT_WAVE_LEDS: &[LedId] = &[
    LedId::Esc,
    LedId::Mute,
    LedId::Mic,
    LedId::Cam,
    LedId::Power,
    LedId::Lid,
];

impl LedId {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let lower = raw.trim().to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("ec:") {
            let idx: u8 = rest
                .parse()
                .map_err(|_| format!("invalid EC LED index: '{raw}' (expected ec:0..ec:15)"))?;
            if idx > 15 {
                return Err(format!(
                    "EC LED index out of range: {idx} (expected 0..=15)"
                ));
            }
            return Ok(Self::AcpiEc(idx));
        }

        match lower.as_str() {
            "power" | "pwr" => Ok(Self::Power),
            "lid" | "dot" | "logo" => Ok(Self::Lid),
            "esc" | "fnlock" | "fn" => Ok(Self::Esc),
            "side-orange" | "charge-orange" | "orange" => Ok(Self::SideOrange),
            "side-white" | "charge-white" => Ok(Self::SideWhite),
            "mute" | "f1" | "speaker" => Ok(Self::Mute),
            "mic" | "micmute" | "f4" => Ok(Self::Mic),
            "cam" | "camera" | "privacy" => Ok(Self::Cam),
            "caps" | "capslock" => Ok(Self::Caps),
            "kbd" | "backlight" | "keyboard" => Ok(Self::Kbd),
            _ => Err(format!(
                "unknown LED '{raw}' (known: power, lid, esc, side-orange, side-white, mute, mic, cam, caps, kbd, ec:0..15)"
            )),
        }
    }

    pub const fn spec(self) -> LedSpec {
        match self {
            Self::Power => LedSpec {
                id: self,
                canonical_name: "power",
                color: "white",
                description: "Power button LED",
                ec_index: Some(0),
                supports_pwm: true,
                restore: RestorePolicy::On,
            },
            Self::Lid => LedSpec {
                id: self,
                canonical_name: "lid",
                color: "red",
                description: "Lid ThinkPad logo dot",
                ec_index: Some(10),
                supports_pwm: true,
                restore: RestorePolicy::On,
            },
            Self::Esc => LedSpec {
                id: self,
                canonical_name: "esc",
                color: "white",
                description: "Esc / FnLock LED (acpi_call)",
                ec_index: Some(6),
                supports_pwm: true,
                restore: RestorePolicy::Off,
            },
            Self::SideOrange => LedSpec {
                id: self,
                canonical_name: "side-orange",
                color: "orange",
                description: "Left USB-C charging LED, orange (acpi_call)",
                ec_index: Some(1),
                supports_pwm: true,
                restore: RestorePolicy::Off,
            },
            Self::SideWhite => LedSpec {
                id: self,
                canonical_name: "side-white",
                color: "white",
                description: "Left USB-C charging LED, white (acpi_call)",
                ec_index: Some(2),
                supports_pwm: true,
                restore: RestorePolicy::Off,
            },
            Self::Mute => LedSpec {
                id: self,
                canonical_name: "mute",
                color: "orange",
                description: "F1 speaker mute LED",
                ec_index: None,
                supports_pwm: true,
                restore: RestorePolicy::Trigger("audio-mute"),
            },
            Self::Mic => LedSpec {
                id: self,
                canonical_name: "mic",
                color: "orange",
                description: "F4 microphone mute LED",
                ec_index: Some(14),
                supports_pwm: true,
                restore: RestorePolicy::Trigger("audio-micmute"),
            },
            Self::Cam => LedSpec {
                id: self,
                canonical_name: "cam",
                color: "white",
                description: "Camera privacy LED (INT3472 GPIO)",
                ec_index: None,
                supports_pwm: true,
                restore: RestorePolicy::Off,
            },
            Self::Caps => LedSpec {
                id: self,
                canonical_name: "caps",
                color: "white",
                description: "Caps Lock LED",
                ec_index: None,
                supports_pwm: false,
                restore: RestorePolicy::Trigger("kbd-capslock"),
            },
            Self::Kbd => LedSpec {
                id: self,
                canonical_name: "kbd",
                color: "white",
                description: "Keyboard backlight (0..2)",
                ec_index: None,
                supports_pwm: false,
                restore: RestorePolicy::Keep,
            },
            Self::AcpiEc(idx) => LedSpec {
                id: self,
                canonical_name: "ec",
                color: "unknown",
                description: "Raw EC LED via acpi_call",
                ec_index: Some(idx),
                supports_pwm: true,
                restore: RestorePolicy::Off,
            },
        }
    }

    pub fn display_name(self) -> String {
        match self {
            Self::AcpiEc(idx) => format!("ec:{idx}"),
            other => other.spec().canonical_name.to_string(),
        }
    }
}

impl fmt::Display for LedId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.display_name())
    }
}

/// Normalize an ACPI path read from sysfs (for example `\_SB_.PC00.LPCB.EC__`)
/// into the clean form `\_SB.PC00.LPCB.EC`.
pub fn normalize_acpi_ec_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return DEFAULT_EC_PATH.to_string();
    }
    let has_leading_slash = trimmed.starts_with('\\');
    let body = trimmed.trim_start_matches('\\');
    let segments: Vec<&str> = body
        .split('.')
        .filter(|seg| !seg.is_empty())
        .map(|seg| {
            let stripped = seg.trim_end_matches('_');
            if stripped.is_empty() { seg } else { stripped }
        })
        .collect();
    if segments.is_empty() {
        return DEFAULT_EC_PATH.to_string();
    }
    if has_leading_slash {
        format!(r"\{}", segments.join("."))
    } else {
        segments.join(".")
    }
}

/// Format a `/proc/acpi/call` command string for the ThinkPad EC `LED` method.
pub fn format_acpi_led_cmd(ec_path: &str, index: u8, mode: AcpiLedMode) -> String {
    format!("{ec_path}.LED {index} 0x{:02x}\n", mode.arg_byte())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_aliases_and_ec_indices() {
        assert_eq!(LedId::parse("power").unwrap(), LedId::Power);
        assert_eq!(LedId::parse("DOT").unwrap(), LedId::Lid);
        assert_eq!(LedId::parse("fnlock").unwrap(), LedId::Esc);
        assert_eq!(LedId::parse("side-orange").unwrap(), LedId::SideOrange);
        assert_eq!(LedId::parse("side-white").unwrap(), LedId::SideWhite);
        assert_eq!(LedId::parse("f1").unwrap(), LedId::Mute);
        assert_eq!(LedId::parse("f4").unwrap(), LedId::Mic);
        assert_eq!(LedId::parse("camera").unwrap(), LedId::Cam);
        assert_eq!(LedId::parse("capslock").unwrap(), LedId::Caps);
        assert_eq!(LedId::parse("backlight").unwrap(), LedId::Kbd);
        assert_eq!(LedId::parse("ec:6").unwrap(), LedId::AcpiEc(6));
        assert_eq!(LedId::parse("EC:15").unwrap(), LedId::AcpiEc(15));
    }

    #[test]
    fn rejects_invalid_led_names_and_out_of_range_ec() {
        assert!(LedId::parse("unknown").is_err());
        assert!(LedId::parse("ec:16").is_err());
        assert!(LedId::parse("ec:abc").is_err());
    }

    #[test]
    fn normalizes_acpi_ec_paths() {
        assert_eq!(
            normalize_acpi_ec_path(r"\_SB_.PC00.LPCB.EC__"),
            r"\_SB.PC00.LPCB.EC"
        );
        assert_eq!(
            normalize_acpi_ec_path(r"\_SB_.PCI0.LPC0.EC0_"),
            r"\_SB.PCI0.LPC0.EC0"
        );
        assert_eq!(normalize_acpi_ec_path("  \n"), DEFAULT_EC_PATH);
    }

    #[test]
    fn formats_acpi_led_commands() {
        assert_eq!(
            format_acpi_led_cmd(r"\_SB.PC00.LPCB.EC", 6, AcpiLedMode::On),
            "\\_SB.PC00.LPCB.EC.LED 6 0x80\n"
        );
        assert_eq!(
            format_acpi_led_cmd(r"\_SB.PC00.LPCB.EC", 1, AcpiLedMode::Off),
            "\\_SB.PC00.LPCB.EC.LED 1 0x00\n"
        );
        assert_eq!(
            format_acpi_led_cmd(r"\_SB.PC00.LPCB.EC", 2, AcpiLedMode::Blink),
            "\\_SB.PC00.LPCB.EC.LED 2 0xc0\n"
        );
    }
}
