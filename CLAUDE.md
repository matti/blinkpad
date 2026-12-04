# blinkpad

- Rust CLI (edition 2024) for ThinkPad LED control, software PWM dimming/breathing/waves, dual-channel side LED color mixing, and fingerprint green LED activation on Linux.
- Only dependency is `libc` (for POSIX `SIGINT`/`SIGTERM` handling) so it builds fast with minimal footprint.
- All LED alias resolution, ACPI command formatting, CLI parsing, and PWM/effect scheduling live in pure, hardware-free modules (`src/led.rs`, `src/pwm.rs`, `src/cli.rs`) with unit tests.
- All Linux I/O (`/sys/class/leds`, `/proc/acpi/ibm/led`, `/proc/acpi/call`, `fprintd-verify`) lives in `src/hw.rs`.
- User-facing CLI output and docs are in English. No em/en dashes in code or docs.
- Gate: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.
