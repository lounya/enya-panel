use std::path::Path;

use enya_client::{
    ApiResponse, ApiValue, CapabilityValue, CapabilityView, DeviceInfo, DeviceSummary, StateIssue,
};
use enya_core::{CapabilityKind, DeviceState, ProfileId, SoundConsoleState, ToneNameState};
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
        ApiValue::SoundConsole(console) => mixer_line(console),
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
        ApiValue::Capability(value) => format!("value: {}", format_capability_value(value)),
        // stage 3 render lands in Task 7
        ApiValue::Tone(value) => format!("{value:?}"),
        ApiValue::Tools(value) => format!("{value:?}"),
        ApiValue::CloneEq(value) => format!("{value:?}"),
        ApiValue::Lamp(value) => format!("{value:?}"),
    }
}

pub fn render_state(state: &DeviceState, missing: &[StateIssue], json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::State {
            state: state.clone(),
            missing: missing.to_vec(),
        })
        .expect("serialize state");
    }
    let mut lines = Vec::new();
    if let Some(active) = state.active_state {
        lines.push(format!("active_state: {active}"));
    }
    if let Some(version) = &state.version {
        lines.push(format!(
            "firmware: {} boot: {} app: {} name: {} run_mode: {}",
            version.device_version,
            version.boot_version,
            version.app_version,
            version.device_name,
            version.run_mode,
        ));
    }
    if let Some(identity) = &state.identity {
        lines.push(format!(
            "device_id: {} device_level: {}",
            identity.device_id, identity.device_level,
        ));
    }
    if let Some(global) = &state.global {
        lines.push(format!(
            "battery: {} master_volume: {}",
            global.battery, global.master_volume,
        ));
    }
    if let Some(mixer) = &state.mixer {
        lines.push(format!("mixer: {}", mixer_line(mixer)));
    }
    if let Some(set) = &state.tone_set {
        lines.push(format!(
            "tone_set: bank {} presets [{}, {}, {}, {}]",
            set.bank, set.presets[0], set.presets[1], set.presets[2], set.presets[3],
        ));
    }
    if let Some(status) = state.reset_status {
        lines.push(format!("reset_status: {status}"));
    }
    if let Some(pair) = &state.wireless {
        lines.push(format!(
            "wireless: fs_status {} mic_status {}",
            pair.fs_status, pair.mic_status,
        ));
    }
    if missing.is_empty() {
        lines.push("missing: none".to_string());
    } else {
        for issue in missing {
            let paths = issue
                .paths
                .iter()
                .map(|path| path.0.as_str())
                .collect::<Vec<_>>()
                .join(",");
            lines.push(format!("missing: {paths} ({:?})", issue.reason));
        }
    }
    lines.join("\n")
}

pub fn render_presets(names: &[ToneNameState], json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::Presets {
            names: names.to_vec(),
        })
        .expect("serialize presets");
    }
    names
        .iter()
        .map(|name| format!("bank {} preset {}: {}", name.bank, name.preset, name.name))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn render_capabilities(
    profile_id: &ProfileId,
    hardware_verified: bool,
    capabilities: &[CapabilityView],
    json: bool,
) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::Capabilities {
            profile_id: profile_id.clone(),
            hardware_verified,
            capabilities: capabilities.to_vec(),
        })
        .expect("serialize capabilities");
    }
    let mut lines = vec![format!(
        "profile: {} hardware_verified: {hardware_verified}",
        profile_id.0,
    )];
    for view in capabilities {
        let mut actions = Vec::new();
        if let Some(set) = &view.actions.set {
            actions.push(action_label("set", set.effect_verified));
        }
        if let Some(select) = &view.actions.select {
            actions.push(action_label("select", select.effect_verified));
        }
        if let Some(rename) = &view.actions.rename {
            actions.push(action_label("rename", rename.effect_verified));
        }
        if view.capability.read_only {
            actions.push("read_only".to_string());
        }
        let actions = if actions.is_empty() {
            "-".to_string()
        } else {
            actions.join(",")
        };
        lines.push(format!(
            "{} {} {actions}",
            view.capability.id.0,
            capability_kind_name(&view.capability.kind),
        ));
    }
    lines.join("\n")
}

fn action_label(name: &str, effect_verified: bool) -> String {
    if effect_verified {
        name.to_string()
    } else {
        format!("{name}(unverified)")
    }
}

fn capability_kind_name(kind: &CapabilityKind) -> &'static str {
    match kind {
        CapabilityKind::Slider { .. } => "slider",
        CapabilityKind::Toggle => "toggle",
        CapabilityKind::Enum { .. } => "enum",
        CapabilityKind::Readout { .. } => "readout",
        CapabilityKind::LevelMeter => "level_meter",
        CapabilityKind::EqCurve(_) => "eq_curve",
        CapabilityKind::PresetGrid(_) => "preset_grid",
        CapabilityKind::Transport(_) => "transport",
        CapabilityKind::DrumGrid(_) => "drum_grid",
        CapabilityKind::ColorPicker => "color_picker",
        CapabilityKind::Group => "group",
    }
}

pub fn format_capability_value(value: &CapabilityValue) -> String {
    match value {
        CapabilityValue::Integer(integer) => integer.to_string(),
        CapabilityValue::Boolean(true) => "on".to_string(),
        CapabilityValue::Boolean(false) => "off".to_string(),
        CapabilityValue::Text(text) => text.clone(),
    }
}

fn mixer_line(console: &SoundConsoleState) -> String {
    match &console.channels {
        Some(channels) => format!(
            "switch: {} type: {} gt_in: {} channels: line_out {} line_in {} otg {} mic {} hp {} bt {} gt {}",
            console.switch,
            console.kind,
            console.gt_in,
            channels.line_out,
            channels.line_in,
            channels.otg,
            channels.mic,
            channels.hp,
            channels.bt,
            channels.gt,
        ),
        None => format!(
            "switch: {} type: {} gt_in: {} channels: short",
            console.switch, console.kind, console.gt_in,
        ),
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
