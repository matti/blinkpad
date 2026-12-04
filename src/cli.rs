//! Pure CLI argument parser with zero external dependencies.

use crate::led::LedId;

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Help,
    List,
    Menu,
    On(LedId),
    Off(LedId),
    Set {
        led: LedId,
        level: u32,
    },
    Blink(LedId),
    Dim {
        led: LedId,
        percent: f64,
        seconds: Option<f64>,
        hz: u32,
    },
    Breathe {
        leds: Vec<LedId>,
        period_s: f64,
        seconds: Option<f64>,
        hz: u32,
    },
    Wave {
        leds: Vec<LedId>,
        period_s: f64,
        seconds: Option<f64>,
        hz: u32,
    },
    Mix {
        warmth_pct: f64,
        breathe_period_s: Option<f64>,
        seconds: Option<f64>,
        hz: u32,
    },
    Green {
        seconds: Option<f64>,
    },
    Bench(LedId),
    Reset(Option<LedId>),
}

pub fn help_text() -> &'static str {
    "\
blinkpad - ThinkPad LED control, software PWM, and side LED color mixing

USAGE:
  blinkpad <command> [options]

COMMANDS:
  list                                 List detected LEDs, colors, and availability
  menu                                 Interactive terminal menu
  on <led>                             Turn LED on
  off <led>                            Turn LED off
  set <led> <level>                    Set numeric brightness level (e.g. kbd 1)
  blink <led>                          Hardware EC blink (power, lid, esc, side-*, ec:N)
  dim <led> <0..100> [opts]            Steady software PWM brightness
  breathe <led...> [opts]              Smooth cosine PWM breathing on 1+ LEDs
  wave [led...] [opts]                 Phase-shifted PWM wave (default: all PWM LEDs)
  mix <0..100> [opts]                  Side LED blend: 0=white, 50=warm, 100=orange
  green [--seconds N]                  Turn power button green via fprintd-verify
  bench <led>                          Measure LED toggle rate (toggles/s and Hz)
  reset [led]                          Restore one or all LEDs to default state

OPTIONS (for dim / breathe / wave / mix):
  --seconds <sec>                      Run for N seconds (default: until Ctrl+C)
  --period <sec>                       Cycle period in seconds (breathe/wave)
  --breathe [sec]                      Modulate mix with breathing (default: 2.0s)
  --hz <freq>                          Software PWM frequency in Hz (default: 100)

LEDS:
  power, lid (dot), esc (fnlock), side-orange, side-white,
  mute (f1), mic (f4), cam, caps, kbd, ec:0..15"
}

fn next_f64(flag: &str, iter: &mut std::slice::Iter<'_, String>) -> Result<f64, String> {
    let raw = iter
        .next()
        .ok_or_else(|| format!("missing value for {flag}"))?;
    let val: f64 = raw
        .parse()
        .map_err(|_| format!("invalid number for {flag}: '{raw}'"))?;
    if !val.is_finite() || val < 0.0 {
        return Err(format!("value for {flag} must be a non-negative number"));
    }
    Ok(val)
}

fn next_u32(flag: &str, iter: &mut std::slice::Iter<'_, String>) -> Result<u32, String> {
    let raw = iter
        .next()
        .ok_or_else(|| format!("missing value for {flag}"))?;
    raw.parse()
        .map_err(|_| format!("invalid integer for {flag}: '{raw}'"))
}

pub fn parse_args(args: &[String]) -> Result<Command, String> {
    let Some((first, rest)) = args.split_first() else {
        return Ok(Command::Help);
    };

    match first.as_str() {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "list" | "status" => {
            if !rest.is_empty() {
                return Err(format!("unexpected argument: '{}'", rest[0]));
            }
            Ok(Command::List)
        }
        "menu" => {
            if !rest.is_empty() {
                return Err(format!("unexpected argument: '{}'", rest[0]));
            }
            Ok(Command::Menu)
        }
        "on" => {
            let [led] = rest else {
                return Err("usage: blinkpad on <led>".to_string());
            };
            Ok(Command::On(LedId::parse(led)?))
        }
        "off" => {
            let [led] = rest else {
                return Err("usage: blinkpad off <led>".to_string());
            };
            Ok(Command::Off(LedId::parse(led)?))
        }
        "set" => {
            let [led, level] = rest else {
                return Err("usage: blinkpad set <led> <level>".to_string());
            };
            let parsed_level: u32 = level
                .parse()
                .map_err(|_| format!("invalid brightness level: '{level}'"))?;
            Ok(Command::Set {
                led: LedId::parse(led)?,
                level: parsed_level,
            })
        }
        "blink" => {
            let [led] = rest else {
                return Err("usage: blinkpad blink <led>".to_string());
            };
            Ok(Command::Blink(LedId::parse(led)?))
        }
        "bench" => {
            let [led] = rest else {
                return Err("usage: blinkpad bench <led>".to_string());
            };
            Ok(Command::Bench(LedId::parse(led)?))
        }
        "reset" => match rest {
            [] => Ok(Command::Reset(None)),
            [led] => Ok(Command::Reset(Some(LedId::parse(led)?))),
            _ => Err("usage: blinkpad reset [led]".to_string()),
        },
        "green" => {
            let mut seconds = None;
            let mut iter = rest.iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--seconds" | "-s" => seconds = Some(next_f64(arg, &mut iter)?),
                    other => {
                        let val: f64 = other
                            .parse()
                            .map_err(|_| format!("unexpected argument for green: '{other}'"))?;
                        if !val.is_finite() || val <= 0.0 {
                            return Err("duration must be positive".to_string());
                        }
                        seconds = Some(val);
                    }
                }
            }
            Ok(Command::Green { seconds })
        }
        "dim" => {
            if rest.len() < 2 {
                return Err(
                    "usage: blinkpad dim <led> <0..100> [--seconds N] [--hz 100]".to_string(),
                );
            }
            let led = LedId::parse(&rest[0])?;
            let percent: f64 = rest[1]
                .parse()
                .map_err(|_| format!("invalid brightness percent: '{}'", rest[1]))?;
            if !percent.is_finite() || !(0.0..=100.0).contains(&percent) {
                return Err("brightness percent must be between 0 and 100".to_string());
            }
            let mut seconds = None;
            let mut hz = 100u32;
            let mut iter = rest[2..].iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--seconds" | "-s" => seconds = Some(next_f64(arg, &mut iter)?),
                    "--hz" => hz = next_u32(arg, &mut iter)?,
                    other => return Err(format!("unknown option for dim: '{other}'")),
                }
            }
            Ok(Command::Dim {
                led,
                percent,
                seconds,
                hz,
            })
        }
        "breathe" => parse_multi_led_effect(rest, 2.0, true),
        "wave" => parse_multi_led_effect(rest, 1.5, false),
        "mix" => {
            if rest.is_empty() {
                return Err(
                    "usage: blinkpad mix <0..100> [--breathe [sec]] [--seconds N] [--hz 100]"
                        .to_string(),
                );
            }
            let warmth_pct: f64 = rest[0]
                .parse()
                .map_err(|_| format!("invalid warmth percent: '{}'", rest[0]))?;
            if !warmth_pct.is_finite() || !(0.0..=100.0).contains(&warmth_pct) {
                return Err("warmth percent must be between 0 (white) and 100 (orange)".to_string());
            }
            let mut breathe_period_s = None;
            let mut seconds = None;
            let mut hz = 100u32;
            let mut idx = 1;
            while idx < rest.len() {
                match rest[idx].as_str() {
                    "--seconds" | "-s" => {
                        let raw = rest
                            .get(idx + 1)
                            .ok_or_else(|| "missing value for --seconds".to_string())?;
                        let v: f64 = raw
                            .parse()
                            .map_err(|_| format!("invalid number for --seconds: '{raw}'"))?;
                        if !v.is_finite() || v <= 0.0 {
                            return Err("--seconds must be positive".to_string());
                        }
                        seconds = Some(v);
                        idx += 2;
                    }
                    "--hz" => {
                        let raw = rest
                            .get(idx + 1)
                            .ok_or_else(|| "missing value for --hz".to_string())?;
                        hz = raw
                            .parse()
                            .map_err(|_| format!("invalid integer for --hz: '{raw}'"))?;
                        idx += 2;
                    }
                    "--breathe" => {
                        if let Some(next) = rest.get(idx + 1)
                            && !next.starts_with('-')
                            && let Ok(p) = next.parse::<f64>()
                        {
                            if !p.is_finite() || p <= 0.0 {
                                return Err("--breathe period must be positive".to_string());
                            }
                            breathe_period_s = Some(p);
                            idx += 2;
                            continue;
                        }
                        breathe_period_s = Some(2.0);
                        idx += 1;
                    }
                    other => return Err(format!("unknown option for mix: '{other}'")),
                }
            }
            Ok(Command::Mix {
                warmth_pct,
                breathe_period_s,
                seconds,
                hz,
            })
        }
        other => Err(format!(
            "unknown command '{other}' (run 'blinkpad --help' for usage)"
        )),
    }
}

fn parse_multi_led_effect(
    rest: &[String],
    default_period_s: f64,
    require_led: bool,
) -> Result<Command, String> {
    let mut leds = Vec::new();
    let mut period_s = default_period_s;
    let mut seconds = None;
    let mut hz = 100u32;
    let mut iter = rest.iter();

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--period" | "-p" => {
                let p = next_f64(arg, &mut iter)?;
                if p <= 0.0 {
                    return Err("--period must be positive".to_string());
                }
                period_s = p;
            }
            "--seconds" | "-s" => {
                let s = next_f64(arg, &mut iter)?;
                if s <= 0.0 {
                    return Err("--seconds must be positive".to_string());
                }
                seconds = Some(s);
            }
            "--hz" => hz = next_u32(arg, &mut iter)?,
            other if other.starts_with('-') => {
                return Err(format!("unknown option: '{other}'"));
            }
            led_name => leds.push(LedId::parse(led_name)?),
        }
    }

    if require_led && leds.is_empty() {
        return Err("usage: blinkpad breathe <led...> [--period 2.0] [--seconds N]".to_string());
    }

    if require_led {
        Ok(Command::Breathe {
            leds,
            period_s,
            seconds,
            hz,
        })
    } else {
        Ok(Command::Wave {
            leds,
            period_s,
            seconds,
            hz,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn parses_basic_commands() {
        assert_eq!(parse_args(&s(&[])).unwrap(), Command::Help);
        assert_eq!(parse_args(&s(&["list"])).unwrap(), Command::List);
        assert_eq!(parse_args(&s(&["menu"])).unwrap(), Command::Menu);
        assert_eq!(
            parse_args(&s(&["on", "lid"])).unwrap(),
            Command::On(LedId::Lid)
        );
        assert_eq!(
            parse_args(&s(&["set", "kbd", "2"])).unwrap(),
            Command::Set {
                led: LedId::Kbd,
                level: 2
            }
        );
        assert_eq!(parse_args(&s(&["reset"])).unwrap(), Command::Reset(None));
        assert_eq!(
            parse_args(&s(&["reset", "mic"])).unwrap(),
            Command::Reset(Some(LedId::Mic))
        );
    }

    #[test]
    fn parses_pwm_and_mix_commands() {
        assert_eq!(
            parse_args(&s(&["dim", "esc", "35", "--seconds", "4", "--hz", "120"])).unwrap(),
            Command::Dim {
                led: LedId::Esc,
                percent: 35.0,
                seconds: Some(4.0),
                hz: 120,
            }
        );
        assert_eq!(
            parse_args(&s(&["breathe", "power", "lid", "--period", "3.5"])).unwrap(),
            Command::Breathe {
                leds: vec![LedId::Power, LedId::Lid],
                period_s: 3.5,
                seconds: None,
                hz: 100,
            }
        );
        assert_eq!(
            parse_args(&s(&["wave", "--seconds", "6"])).unwrap(),
            Command::Wave {
                leds: vec![],
                period_s: 1.5,
                seconds: Some(6.0),
                hz: 100,
            }
        );
        assert_eq!(
            parse_args(&s(&["mix", "60", "--breathe", "2.5", "-s", "5"])).unwrap(),
            Command::Mix {
                warmth_pct: 60.0,
                breathe_period_s: Some(2.5),
                seconds: Some(5.0),
                hz: 100,
            }
        );
        assert_eq!(
            parse_args(&s(&["mix", "50", "--breathe"])).unwrap(),
            Command::Mix {
                warmth_pct: 50.0,
                breathe_period_s: Some(2.0),
                seconds: None,
                hz: 100,
            }
        );
    }

    #[test]
    fn rejects_invalid_args() {
        assert!(parse_args(&s(&["dim", "lid", "150"])).is_err());
        assert!(parse_args(&s(&["mix", "-1"])).is_err());
        assert!(parse_args(&s(&["breathe"])).is_err());
        assert!(parse_args(&s(&["unknown"])).is_err());
    }
}
