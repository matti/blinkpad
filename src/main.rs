use std::env;
use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use blinkpad::cli::{Command, help_text, parse_args};
use blinkpad::hw::{Hardware, install_signal_handlers};
use blinkpad::led::{DEFAULT_WAVE_LEDS, LedId};
use blinkpad::pwm::{Effect, PwmConfig};

fn main() -> ExitCode {
    install_signal_handlers();
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = match parse_args(&args) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::from(2);
        }
    };

    let hw = Hardware::probe();
    match run(&hw, cmd) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            if err.kind() == io::ErrorKind::PermissionDenied {
                eprintln!("hint: LED writes usually require root (run with sudo)");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(hw: &Hardware, cmd: Command) -> io::Result<()> {
    match cmd {
        Command::Help => {
            println!("{}", help_text());
            Ok(())
        }
        Command::List => {
            print_list(hw);
            Ok(())
        }
        Command::Menu => run_menu(hw),
        Command::On(led) => hw.set_on(led),
        Command::Off(led) => hw.set_off(led),
        Command::Set { led, level } => hw.set_level(led, level),
        Command::Blink(led) => hw.set_blink(led),
        Command::Dim {
            led,
            percent,
            seconds,
            hz,
        } => {
            let cfg = PwmConfig::new(hz, 10);
            hw.run_pwm(
                &[led],
                Effect::Solid {
                    duty: percent / 100.0,
                },
                cfg,
                seconds,
            )
        }
        Command::Breathe {
            leds,
            period_s,
            seconds,
            hz,
        } => {
            let cfg = PwmConfig::new(hz, 10);
            let period_ms = (period_s * 1000.0).round().max(100.0) as u64;
            hw.run_pwm(&leds, Effect::Breathe { period_ms }, cfg, seconds)
        }
        Command::Wave {
            leds,
            period_s,
            seconds,
            hz,
        } => {
            let targets = if leds.is_empty() {
                DEFAULT_WAVE_LEDS
                    .iter()
                    .copied()
                    .filter(|&id| hw.resolve(id).is_some())
                    .collect()
            } else {
                leds
            };
            let cfg = PwmConfig::new(hz, 10);
            let period_ms = (period_s * 1000.0).round().max(100.0) as u64;
            let phase_step = 1.0 / (targets.len().max(1) as f64);
            hw.run_pwm(
                &targets,
                Effect::Wave {
                    period_ms,
                    phase_step,
                },
                cfg,
                seconds,
            )
        }
        Command::Mix {
            warmth_pct,
            breathe_period_s,
            seconds,
            hz,
        } => {
            let cfg = PwmConfig::new(hz, 10);
            let breathe_period_ms =
                breathe_period_s.map(|p| (p * 1000.0).round().max(100.0) as u64);
            hw.run_pwm(
                &[LedId::SideOrange, LedId::SideWhite],
                Effect::Mix {
                    warmth: warmth_pct / 100.0,
                    breathe_period_ms,
                },
                cfg,
                seconds,
            )
        }
        Command::Green { seconds } => hw.run_green(seconds),
        Command::Bench(led) => {
            let (toggles_per_sec, hz) = hw.bench(led)?;
            println!("{led}: {toggles_per_sec:.0} toggles/s (~{hz:.0} Hz)");
            Ok(())
        }
        Command::Reset(Some(led)) => hw.restore(led),
        Command::Reset(None) => {
            hw.restore_all();
            Ok(())
        }
    }
}

fn print_list(hw: &Hardware) {
    println!(
        "{:<12} {:<8} {:<5} {:<26} STATE",
        "LED", "COLOR", "PWM", "BACKEND"
    );
    println!(
        "{:<12} {:<8} {:<5} {:<26} -----",
        "---", "-----", "---", "-------"
    );
    for row in hw.list_status() {
        let pwm = if row.supports_pwm { "yes" } else { "no" };
        println!(
            "{:<12} {:<8} {:<5} {:<26} {}",
            row.id, row.color, pwm, row.backend_label, row.state_label
        );
    }
    println!();
    println!(
        "ACPI EC: {} | acpi_call: {} | fingerprint green: fprintd-verify",
        hw.ec_path,
        if hw.has_acpi_call {
            "loaded"
        } else {
            "not loaded"
        }
    );
}

fn run_menu(hw: &Hardware) -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    loop {
        println!();
        println!("=== blinkpad ===");
        println!("  1) List all LEDs");
        println!("  2) Power: breathe (4s)         3) Power: green via fingerprint (3s)");
        println!("  4) Lid red dot: breathe (4s)   5) Camera LED: breathe (4s)");
        println!("  6) F1 mute: breathe (4s)       7) F4 micmute: breathe (4s)");
        println!("  8) Esc / FnLock: breathe (4s)  9) Side LED: warm amber mix (4s)");
        println!(" 10) Wave across all PWM LEDs (6s)");
        println!("  r) Reset all LEDs              q) Quit");
        print!("Select: ");
        stdout.flush()?;

        let mut line = String::new();
        if stdin.lock().read_line(&mut line)? == 0 {
            break;
        }
        let choice = line.trim();
        let res = match choice {
            "1" => {
                print_list(hw);
                Ok(())
            }
            "2" => run(
                hw,
                Command::Breathe {
                    leds: vec![LedId::Power],
                    period_s: 2.0,
                    seconds: Some(4.0),
                    hz: 100,
                },
            ),
            "3" => run(hw, Command::Green { seconds: Some(3.0) }),
            "4" => run(
                hw,
                Command::Breathe {
                    leds: vec![LedId::Lid],
                    period_s: 2.0,
                    seconds: Some(4.0),
                    hz: 100,
                },
            ),
            "5" => run(
                hw,
                Command::Breathe {
                    leds: vec![LedId::Cam],
                    period_s: 2.0,
                    seconds: Some(4.0),
                    hz: 100,
                },
            ),
            "6" => run(
                hw,
                Command::Breathe {
                    leds: vec![LedId::Mute],
                    period_s: 2.0,
                    seconds: Some(4.0),
                    hz: 100,
                },
            ),
            "7" => run(
                hw,
                Command::Breathe {
                    leds: vec![LedId::Mic],
                    period_s: 2.0,
                    seconds: Some(4.0),
                    hz: 100,
                },
            ),
            "8" => run(
                hw,
                Command::Breathe {
                    leds: vec![LedId::Esc],
                    period_s: 2.0,
                    seconds: Some(4.0),
                    hz: 100,
                },
            ),
            "9" => run(
                hw,
                Command::Mix {
                    warmth_pct: 55.0,
                    breathe_period_s: Some(2.0),
                    seconds: Some(4.0),
                    hz: 100,
                },
            ),
            "10" => run(
                hw,
                Command::Wave {
                    leds: vec![],
                    period_s: 1.5,
                    seconds: Some(6.0),
                    hz: 100,
                },
            ),
            "r" | "R" => run(hw, Command::Reset(None)),
            "q" | "Q" => break,
            "" => Ok(()),
            other => {
                println!("Unknown choice: {other}");
                Ok(())
            }
        };

        if let Err(err) = res {
            eprintln!("error: {err}");
        }
    }
    Ok(())
}
