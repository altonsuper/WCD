use nusb::MaybeFuture;
use serialport::SerialPortType;
use std::collections::{HashMap, HashSet};
use std::env;
use std::io::{self, Write};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const ADB_PATH: &str = r"C:\tools\scrcpy-win32-v5.0.1\adb.exe";
const FASTBOOT_PATH: &str = r"C:\AL\platform-tools\fastboot.exe";
const SCRCPY_PATH: &str = r"C:\tools\scrcpy-win32-v5.0.1\scrcpy.exe";

#[derive(Debug, Clone, PartialEq, Eq)]
enum DeviceMode {
    AndroidMtpOnly,
    AndroidAdb,
    AndroidChargingAdb,
    AndroidFastboot,
    AndroidRecovery,
    QualcommEdl9008,
    MtkBootMode,
    OtherUsb,
}

fn now_hms() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        % 86400;
    format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
}

fn detect_mode(vid: u16, pid: u16) -> (DeviceMode, &'static str) {
    match (vid, pid) {
        (0x05C6, 0x9008) => (
            DeviceMode::QualcommEdl9008,
            "DEAD/BRICK -> Qualcomm HS-USB QDLoader 9008 (EDL)",
        ),
        (0x0E8D, 0x0003) | (0x0E8D, 0x2000) => (
            DeviceMode::MtkBootMode,
            "DEAD/BRICK -> MediaTek BROM / Preloader",
        ),
        (0x18D1, 0x4EE0) | (0x18D1, 0xD00D) => (
            DeviceMode::AndroidFastboot,
            "FASTBOOT / BOOTLOADER (Volume Down + Power SUCCESS)",
        ),
        (0x18D1, 0xD001) | (0x2717, 0xFF68) | (0x2717, 0xFF18) => (
            DeviceMode::AndroidRecovery,
            "RECOVERY / SIDELOAD MODE (Volume Up + Power SUCCESS)",
        ),
        (0x18D1, 0x4EE1) => (
            DeviceMode::AndroidMtpOnly,
            "Android MTP Only (Normal boot, No ADB)",
        ),
        (0x18D1, 0x4EE2) => (
            DeviceMode::AndroidAdb,
            "Android MTP + ADB (scrcpy & fastboot reboot ready)",
        ),
        (0x18D1, 0x4EE7) => (
            DeviceMode::AndroidChargingAdb,
            "Android Charging + ADB (scrcpy & fastboot reboot ready)",
        ),
        (0x04E8, _) | (0x18D1, _) | (0x2717, _) | (0x1004, _) | (0x05C6, _) | (0x0E8D, _) => (
            DeviceMode::OtherUsb,
            "Android / SoC USB Interface",
        ),
        _ => (DeviceMode::OtherUsb, "Other USB Device"),
    }
}

fn run_cmd(exe: &str, args: &[&str]) -> String {
    match Command::new(exe).args(args).output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if !stdout.is_empty() {
                stdout
            } else {
                stderr
            }
        }
        Err(e) => format!("[{}] not run ({})", exe, e),
    }
}

fn spawn_scrcpy(serial: &str) {
    match Command::new(SCRCPY_PATH).args(["-s", serial]).spawn() {
        Ok(_) => println!("    [>] Launched scrcpy for {}.", serial),
        Err(e) => println!("    [!] Could not launch scrcpy: {}", e),
    }
}

fn trigger_fastboot_from_adb(serial: &str) {
    println!("    [>] Sending: adb -s {} reboot bootloader ...", serial);
    let res = run_cmd(ADB_PATH, &["-s", serial, "reboot", "bootloader"]);
    if !res.is_empty() {
        println!("    [ADB] {}", res);
    }
    thread::sleep(Duration::from_secs(2));
    let fb = run_cmd(FASTBOOT_PATH, &["devices"]);
    println!(
        "    [FASTBOOT] {}",
        if fb.is_empty() {
            "Waiting for bootloader enumeration..."
        } else {
            &fb
        }
    );
}

fn handle_usb_mode_notice(mode: &DeviceMode) {
    match mode {
        DeviceMode::AndroidFastboot => {
            println!("    [FASTBOOT] {}", run_cmd(FASTBOOT_PATH, &["devices"]));
        }
        DeviceMode::AndroidMtpOnly => {
            println!("    [NOTE] MTP-only (4EE1): No ADB/HID key stream exposed over USB.");
        }
        DeviceMode::QualcommEdl9008 => {
            println!("    [ALERT] Qualcomm 9008 EDL detected.");
        }
        DeviceMode::MtkBootMode => {
            println!("    [ALERT] MediaTek BROM/Preloader detected.");
        }
        _ => {}
    }
}

fn handle_new_adb(
    serial: &str,
    state: &str,
    auto_scrcpy: bool,
    auto_fastboot: bool,
    prompt_action: bool,
) {
    println!("====================================================");
    println!("[{}] [+] ADB INTERFACE ACTIVE -> {} ({})", now_hms(), serial, state);
    if state == "recovery" {
        println!("    [VERDICT] Custom Recovery ADB detected (shell/pull/sideload ready)!");
        return;
    } else if state == "sideload" {
        println!("    [VERDICT] Stock MIUI Recovery Sideload (MIAssistant) detected!");
        return;
    } else if state == "unauthorized" {
        println!("    [NOTE] ADB connected but waiting for device authorization.");
        return;
    } else if state != "device" {
        println!("    [NOTE] ADB state is '{}'.", state);
        return;
    }

    if auto_scrcpy {
        spawn_scrcpy(serial);
    }
    if auto_fastboot {
        trigger_fastboot_from_adb(serial);
    } else if prompt_action {
        print!(
            "    Action for {} [s = scrcpy, f = reboot to fastboot, Enter = skip]: ",
            serial
        );
        let _ = io::stdout().flush();
        let mut input = String::new();
        if io::stdin().read_line(&mut input).is_ok() {
            match input.trim().to_lowercase().as_str() {
                "s" => spawn_scrcpy(serial),
                "f" => trigger_fastboot_from_adb(serial),
                _ => {}
            }
        }
    }
    println!("====================================================");
}

fn scan_usb() -> HashMap<String, (u16, u16, String)> {
    let mut map = HashMap::new();
    if let Ok(iter) = nusb::list_devices().wait() {
        for dev in iter {
            let vid = dev.vendor_id();
            let pid = dev.product_id();
            let mfg = dev.manufacturer_string().unwrap_or("UnknownMfg");
            let prod = dev.product_string().unwrap_or("UnknownProduct");
            let serial = dev.serial_number().unwrap_or("-");
            let (_, mode_desc) = detect_mode(vid, pid);
            let key = format!("{:04X}:{}", vid, serial);
            let info = format!(
                "VID:{:04X} PID:{:04X} | {} | {} {} (SN: {})",
                vid, pid, mode_desc, mfg, prod, serial
            );
            map.insert(key, (vid, pid, info));
        }
    }
    map
}

fn scan_com() -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok(ports) = serialport::available_ports() {
        for p in ports {
            let desc = match &p.port_type {
                SerialPortType::UsbPort(u) => format!(
                    "VID:{:04X} PID:{:04X} | {} {} | SN:{}",
                    u.vid,
                    u.pid,
                    u.manufacturer.as_deref().unwrap_or("UnknownMfg"),
                    u.product.as_deref().unwrap_or("USB Serial"),
                    u.serial_number.as_deref().unwrap_or("-")
                ),
                _ => "System/Virtual COM".to_string(),
            };
            map.insert(p.port_name, desc);
        }
    }
    map
}

fn scan_adb_devices() -> HashSet<(String, String)> {
    let out = Command::new(ADB_PATH).args(["devices"]).output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .skip(1)
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let serial = parts.next()?.to_string();
                let state = parts.next()?.to_string();
                Some((serial, state))
            })
            .collect(),
        _ => HashSet::new(),
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let auto_scrcpy = args.iter().any(|a| a == "--scrcpy");
    let auto_fastboot = args.iter().any(|a| a == "--to-fastboot");
    let prompt_action = args.iter().any(|a| a == "--ask");

    println!("=== Universal RN7 Smart USB + Recovery/Fastboot/COM Diagnostic ===");
    println!("Tip: Hold VolUp+Power for Recovery (then VolDown x2 + Power for MIUI MIAssistant).");
    println!("Flags: --scrcpy | --to-fastboot | --ask   (Ctrl+C to stop)\n");

    let mut known_usb = scan_usb();
    let mut known_com = scan_com();
    let mut known_adb = scan_adb_devices();
    let mut last_disconnect: Option<(Instant, u16, u16)> = None;

    for (serial, state) in &known_adb {
        println!("[{}] [=] EXISTING ADB -> {} ({})", now_hms(), serial, state);
    }

    loop {
        let cur_usb = scan_usb();
        for (k, (vid, pid, info)) in &cur_usb {
            let is_new_or_changed = match known_usb.get(k) {
                None => true,
                Some((old_vid, old_pid, _)) => old_vid != vid || old_pid != pid,
            };

            if is_new_or_changed {
                let (mode, _) = detect_mode(*vid, *pid);
                println!("====================================================");
                println!("[{}] [+] LATEST USB PLUGGED / MODE CHANGE", now_hms());
                println!("    {}", info);

                if let Some((t0, prev_vid, prev_pid)) = last_disconnect.take() {
                    let elapsed = t0.elapsed().as_secs_f32();
                    println!(
                        "    [BUTTON DIAGNOSTIC] Re-enumerated after {:.1}s (from {:04X}:{:04X} -> {:04X}:{:04X})",
                        elapsed, prev_vid, prev_pid, vid, pid
                    );
                    match mode {
                        DeviceMode::AndroidFastboot => {
                            println!("    [VERDICT] Power + Volume Down BOTH WORKED (entered Fastboot)!");
                        }
                        DeviceMode::AndroidRecovery => {
                            println!("    [VERDICT] Power + Volume Up BOTH WORKED (entered Recovery)!");
                        }
                        DeviceMode::AndroidMtpOnly if elapsed >= 8.0 => {
                            println!("    [VERDICT] Power button rebooted the phone, but Volume key did NOT trigger Fastboot/Recovery.");
                        }
                        _ => {}
                    }
                }

                handle_usb_mode_notice(&mode);
                println!("====================================================");
            }
        }

        for (k, (vid, pid, info)) in &known_usb {
            if !cur_usb.contains_key(k) {
                println!("[{}] [-] USB UNPLUGGED -> {}", now_hms(), info);
                last_disconnect = Some((Instant::now(), *vid, *pid));
            }
        }
        known_usb = cur_usb;

        let cur_com = scan_com();
        for (port, info) in &cur_com {
            if !known_com.contains_key(port) {
                println!("[{}] [+] LATEST COM -> {} | {}", now_hms(), port, info);
            }
        }
        for port in known_com.keys() {
            if !cur_com.contains_key(port) {
                println!("[{}] [-] COM REMOVED -> {}", now_hms(), port);
            }
        }
        known_com = cur_com;

        let cur_adb = scan_adb_devices();
        for (serial, state) in cur_adb.difference(&known_adb) {
            handle_new_adb(serial, state, auto_scrcpy, auto_fastboot, prompt_action);
        }
        for (serial, state) in known_adb.difference(&cur_adb) {
            println!("[{}] [-] ADB REMOVED -> {} ({})", now_hms(), serial, state);
        }
        known_adb = cur_adb;

        thread::sleep(Duration::from_millis(250));
    }
}