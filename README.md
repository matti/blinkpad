# blinkpad

Software PWM dimming, breathing waves, dual-channel side LED color mixing, and full LED control for Linux ThinkPads (tested on ThinkPad X1 Carbon Gen 14).

![blinkpad animated demo](docs/blinkpad-demo.svg)

## What it controls

Modern ThinkPad LEDs are exposed as binary on/off indicators across several Linux subsystems (`thinkpad_acpi`, Intel IPU `INT3472` GPIO, `evdev`/`uinput`, `acpi_call`, and Goodix `fprintd`). The ThinkPad Embedded Controller handles ~500+ Hz synchronous ACPI LED updates, which means software PWM at 100 Hz produces smooth dimming, breathing, and color blending on LEDs that have no hardware dimmer.

| LED | Alias | Color | Backend | PWM |
|---|---|---|---|---|
| Power button (white) | `power` | white | `tpacpi::power` / EC `LED 0` | 100 Hz |
| Power button (fingerprint) | `green` | green | `fprintd-verify` (Goodix MOC) | no |
| Lid logo dot | `lid`, `dot` | red | `tpacpi::lid_logo_dot` / EC `LED 10` | 100 Hz |
| Left USB-C side (orange) | `side-orange` | orange | `acpi_call` EC `LED 1` | 100 Hz |
| Left USB-C side (white) | `side-white` | white | `acpi_call` EC `LED 2` | 100 Hz |
| Esc / FnLock | `esc`, `fnlock` | white | `acpi_call` EC `LED 6` | 100 Hz |
| F1 speaker mute | `mute`, `f1` | orange | `platform::mute` | 100 Hz |
| F4 mic mute | `mic`, `f4` | orange | `platform::micmute` | 100 Hz |
| Camera privacy LED | `cam`, `camera` | white | `*::privacy_led` (`INT3472`) | 100 Hz |
| Caps Lock | `caps` | white | `input*::capslock` (auto-detects virtual keyboards like `lnxmac`) | on/off |
| Keyboard backlight | `kbd` | white | `tpacpi::kbd_backlight` (`0..2`) | 3 steps |
| Raw EC LED | `ec:0`..`ec:15` | varies | `acpi_call` | 100 Hz |

## Usage

```sh
# Inspect all detected LEDs (no sudo needed)
blinkpad list

# Interactive menu
sudo blinkpad menu

# Basic on/off, hardware EC blink, and numeric levels
sudo blinkpad on lid
sudo blinkpad blink lid
sudo blinkpad set kbd 1

# Smooth software PWM dimming, breathing, and multi-LED wave
sudo blinkpad dim lid 30 --seconds 5
sudo blinkpad breathe power lid --period 2.5
sudo blinkpad wave --seconds 6

# Dual-channel color mixing on the left USB-C charging LED (0=white, 50=warm amber, 100=orange)
sudo blinkpad mix 55 --breathe --seconds 6

# Turn the power button green via the integrated fingerprint sensor (works without sudo)
blinkpad green --seconds 3

# Benchmark synchronous toggle speed
sudo blinkpad bench esc

# Restore one or all LEDs back to kernel defaults
sudo blinkpad reset
```

`Ctrl+C` (`SIGINT`/`SIGTERM`) always restores every touched LED and its original kernel trigger (`audio-mute`, `audio-micmute`, `kbd-capslock`, etc.).

## Optional: `acpi_call` for `esc`, `side-orange`, and `side-white`

Stock distribution kernels disable `CONFIG_THINKPAD_ACPI_UNSAFE_LEDS`, restricting `/proc/acpi/ibm/led` to indices `0, 7, 10, 12`. Loading [nix-community/acpi_call](https://github.com/nix-community/acpi_call) unlocks `esc` (`LED 6`), `side-orange` (`LED 1`), `side-white` (`LED 2`), and raw `ec:0..15` via the auto-detected ACPI EC path (for example `\_SB.PC00.LPCB.EC.LED`).

Without `acpi_call`, all sysfs LEDs (`power`, `lid`, `mute`, `mic`, `cam`, `caps`, `kbd`) and `green` still work out of the box.

## Build and install

```sh
cargo build --release
./install.sh
```

## License

MIT
