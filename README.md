# WCD — Windows COM & Android USB Diagnostic Watcher

Lightweight standalone Rust CLI watcher for real-time Windows **COM port**, **raw USB (`VID:PID`)**, and **Android (`ADB` / `Fastboot` / `Recovery` / `EDL 9008` / `MTK BROM`)** device detection.

## Features
- **Live COM Port Monitor:** Logs `COMx` additions and removals with `VID:PID`, manufacturer, product name, and serial number.
- **USB Mode Classification:** Identifies `MTP Only`, `MTP + ADB`, `Charging + ADB`, `Fastboot`, `Recovery/Sideload`, `Qualcomm QDLoader 9008 (EDL)`, and `MediaTek BROM/Preloader`.
- **Reboot & Button Timing Diagnostic:** Measures disconnect-to-reconnect timing to verify whether hardware `Power` and `Volume` keys triggered Fastboot or Recovery.
- **Universal Multi-Device Safety:** Leaves pre-existing devices untouched at startup and targets newly connected devices dynamically via `-s <serial>`.

## Usage
- `WCD.exe` — Monitor USB, COM, ADB, and Fastboot states
- `WCD.exe --scrcpy` — Auto-launch scrcpy when a new ADB device connects
- `WCD.exe --to-fastboot` — Auto-reboot a newly connected ADB device to bootloader
- `WCD.exe --ask` — Prompt for action (`s` = scrcpy, `f` = fastboot) on a new ADB device

## Build from Source
Run `cargo build --release` in the project root.
