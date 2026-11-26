use std::path::Path;

use enya_client::{ApiResponse, ApiValue, DeviceInfo, DeviceSummary};
use serde_json::json;

pub fn render_scan(devices: &[DeviceSummary], json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::Devices {
            devices: devices.to_vec(),
        })
        .expect("serialize devices");
    }
    devices
        .iter()
        .map(|device| {
            let name = device.name.as_deref().unwrap_or("-");
            let rssi = device
                .rssi
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string());
            format!("{} {name} rssi {rssi}", device.id)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn render_status(
    socket: &Path,
    pid: u32,
    connected: bool,
    device: Option<&DeviceSummary>,
    json: bool,
) -> String {
    if json {
        return json!({
            "running": true,
            "socket": socket.display().to_string(),
            "pid": pid,
            "connected": connected,
            "device": device,
        })
        .to_string();
    }
    let id = device.map(|device| device.id.as_str()).unwrap_or("none");
    format!(
        "running at {} (pid {pid})\nconnected: {id}",
        socket.display()
    )
}

pub fn render_info(info: &DeviceInfo, json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::Info { info: info.clone() })
            .expect("serialize info");
    }
    let active_state = info
        .active_state
        .map(|value| value.to_string())
        .unwrap_or_else(|| "-".to_string());
    format!(
        "firmware: {} boot: {} app: {} name: {} run_mode: {}\nactive_state: {active_state}\ndevice_id: {} device_level: {}\nbattery: {} master_volume: {}",
        info.version.device_version,
        info.version.boot_version,
        info.version.app_version,
        info.version.device_name,
        info.version.run_mode,
        info.identity.device_id,
        info.identity.device_level,
        info.global.battery,
        info.global.master_volume,
    )
}

pub fn render_value(value: &ApiValue, json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::Value {
            value: value.clone(),
        })
        .expect("serialize value");
    }
    match value {
        ApiValue::VersionInfo(info) => format!(
            "firmware: {} boot: {} app: {} name: {} run_mode: {}",
            info.device_version,
            info.boot_version,
            info.app_version,
            info.device_name,
            info.run_mode,
        ),
        ApiValue::ActiveState(state) => format!("active_state: {state}"),
        ApiValue::DeviceIdentity(identity) => format!(
            "device_id: {} device_level: {}",
            identity.device_id, identity.device_level,
        ),
        ApiValue::GlobalSettings(settings) => format!(
            "battery: {} master_volume: {}",
            settings.battery, settings.master_volume,
        ),
        ApiValue::SoundConsole(console) => format!(
            "switch: {} kind: {} gt_in: {}",
            console.switch, console.kind, console.gt_in,
        ),
        ApiValue::ToneSet(set) => format!(
            "bank: {} presets: [{}, {}, {}, {}]",
            set.bank, set.presets[0], set.presets[1], set.presets[2], set.presets[3],
        ),
        ApiValue::ToneName(name) => format!(
            "bank: {} preset: {} name: {}",
            name.bank, name.preset, name.name,
        ),
        ApiValue::ResetStatus(status) => format!("reset_status: {status}"),
        ApiValue::WirelessPair(pair) => format!(
            "fs_status: {} mic_status: {}",
            pair.fs_status, pair.mic_status,
        ),
        ApiValue::Capability(value) => format!("{value:?}"),
    }
}

pub fn render_not_running(socket: &Path, json: bool) -> String {
    if json {
        return json!({
            "running": false,
            "socket": socket.display().to_string(),
        })
        .to_string();
    }
    "not running".to_string()
}

pub fn render_started(socket: &Path, pid: u32, already: bool, json: bool) -> String {
    if json {
        let status = if already {
            "already_running"
        } else {
            "started"
        };
        return json!({
            "status": status,
            "socket": socket.display().to_string(),
            "pid": pid,
        })
        .to_string();
    }
    if already {
        format!("already running at {} (pid {pid})", socket.display())
    } else {
        format!("started at {} (pid {pid})", socket.display())
    }
}

pub fn render_stopped(stopped: bool, json: bool) -> String {
    if json {
        let status = if stopped { "stopped" } else { "not_running" };
        return json!({ "status": status }).to_string();
    }
    if stopped {
        "stopped".to_string()
    } else {
        "not running".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enya_core::{DeviceIdentity, GlobalSettings, VersionInfo};

    fn summary() -> DeviceSummary {
        DeviceSummary {
            id: "mock-nexg-se".into(),
            name: Some("NEXG SE System".into()),
            rssi: Some(-50),
            supported: true,
        }
    }

    fn info() -> DeviceInfo {
        DeviceInfo {
            version: VersionInfo {
                device_name: "NEXG SE".into(),
                boot_version: "1.0.0".into(),
                app_version: "4.3.1".into(),
                device_version: "2.0.0".into(),
                run_mode: "normal".into(),
            },
            active_state: Some(1),
            identity: DeviceIdentity {
                device_level: 2,
                device_id: "0102030405060708".into(),
            },
            global: GlobalSettings {
                battery: 75,
                master_volume: 40,
                ..GlobalSettings::default()
            },
        }
    }

    #[test]
    fn scan_json_is_one_object() {
        let rendered = render_scan(&[summary()], true);
        let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["type"], "devices");
        assert_eq!(parsed["data"]["devices"][0]["id"], "mock-nexg-se");
    }

    #[test]
    fn info_json_is_one_object() {
        let rendered = render_info(&info(), true);
        let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["type"], "info");
        assert_eq!(parsed["data"]["info"]["global"]["battery"], 75);
    }

    #[test]
    fn value_json_is_one_envelope() {
        let rendered = render_value(&ApiValue::ActiveState(1), true);
        let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["type"], "value");
        assert_eq!(parsed["data"]["value"]["type"], "active_state");
        assert_eq!(parsed["data"]["value"]["data"], 1);
    }

    #[test]
    fn info_human_names_the_firmware_and_battery() {
        let rendered = render_info(&info(), false);
        assert!(rendered.contains("firmware:"));
        assert!(rendered.contains("battery: 75"));
    }

    #[test]
    fn scan_human_uses_dashes_for_missing_fields() {
        let device = DeviceSummary {
            id: "abc".into(),
            name: None,
            rssi: None,
            supported: false,
        };
        assert_eq!(render_scan(&[device], false), "abc - rssi -");
    }
}
