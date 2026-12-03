use std::path::Path;

use enya_client::{
    ApiResponse, ApiValue, CapabilityValue, CapabilityView, DeviceInfo, DeviceSummary,
    LibraryImportResult, LibraryPreset, LibraryPresetSummary, PresetPushResult, StateIssue,
};
use enya_core::{
    CapabilityKind, CloneEqState, DeviceState, EqState, LampState, ProfileId, SoundConsoleState,
    ToneNameState, ToneState, ToolsState,
};
use serde_json::json;

use crate::run::{FactoryBatchReport, FactoryListOutput};

pub fn render_factory_list(output: &FactoryListOutput, json: bool) -> String {
    if json {
        return serde_json::to_string(output).expect("serialize factory list");
    }
    let mut lines = vec![
        format!(
            "device: {} firmware: {} boot: {} app: {}",
            output.device.model, output.device.firmware, output.device.boot, output.device.app,
        ),
        format!("writes_verified: {}", output.writes_verified),
    ];
    lines.extend(output.presets.iter().map(|preset| {
        format!(
            "bank {} preset {}: {}",
            preset.bank + 1,
            preset.preset + 1,
            preset.name
        )
    }));
    lines.join("\n")
}

pub fn render_factory_batch(report: &FactoryBatchReport, total: usize, json: bool) -> String {
    if json {
        return serde_json::to_string(report).expect("serialize factory batch");
    }
    let mut lines: Vec<String> = Vec::new();
    if let Some(failed) = &report.failed {
        match (failed.bank, failed.preset) {
            (Some(bank), Some(preset)) => lines.push(format!(
                "failed at bank {} preset {}: {}",
                bank + 1,
                preset + 1,
                failed.error,
            )),
            _ => lines.push(format!("failed before restoring: {}", failed.error)),
        }
    }
    lines.extend(report.restored.iter().map(|result| result.name.clone()));
    if report.failed.is_some() {
        if !report.restored.is_empty() {
            lines.push(format!(
                "Wrote {}/{} factory slots before stopping",
                report.restored.len(),
                total,
            ));
        }
    } else {
        lines.push(format!(
            "Wrote {}/{} factory slots",
            report.restored.len(),
            total,
        ));
    }
    lines.join("\n")
}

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
        ApiValue::Tone(tone) => tone_lines(tone).join("\n"),
        ApiValue::Tools(tools) => tools_lines(tools).join("\n"),
        ApiValue::CloneEq(clone_eq) => clone_eq_lines(clone_eq).join("\n"),
        ApiValue::Lamp(lamp) => lamp_lines(lamp).join("\n"),
    }
}

pub fn render_tone(tone: &ToneState, missing: &[StateIssue], json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::Tone {
            tone: *tone,
            missing: missing.to_vec(),
        })
        .expect("serialize tone");
    }
    let mut lines = tone_lines(tone);
    lines.extend(missing_lines(missing));
    lines.join("\n")
}

pub fn render_tools(tools: &ToolsState, missing: &[StateIssue], json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::Tools {
            tools: *tools,
            missing: missing.to_vec(),
        })
        .expect("serialize tools");
    }
    let mut lines = tools_lines(tools);
    lines.extend(missing_lines(missing));
    lines.join("\n")
}

pub fn render_clone_eq(clone_eq: &CloneEqState, missing: &[StateIssue], json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::CloneEq {
            clone_eq: *clone_eq,
            missing: missing.to_vec(),
        })
        .expect("serialize clone eq");
    }
    let mut lines = clone_eq_lines(clone_eq);
    lines.extend(missing_lines(missing));
    lines.join("\n")
}

fn tone_lines(tone: &ToneState) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(value) = &tone.guitar_eq {
        push_eq_lines(&mut lines, "tone.guitar_eq", value);
    }
    if let Some(value) = &tone.voice_eq {
        push_eq_lines(&mut lines, "tone.voice_eq", value);
    }
    if let Some(value) = &tone.bt_eq {
        push_eq_lines(&mut lines, "tone.bt_eq", value);
    }
    if let Some(value) = &tone.voice_reverb {
        lines.push(format!("tone.voice_reverb.switch {}", value.switch));
        lines.push(format!("tone.voice_reverb.type {}", value.kind));
        lines.push(format!("tone.voice_reverb.level {}", value.level));
    }
    if let Some(value) = &tone.comp {
        lines.push(format!("tone.comp.switch {}", value.switch));
        lines.push(format!("tone.comp.attack {}", value.attack));
        lines.push(format!("tone.comp.release {}", value.release));
        lines.push(format!("tone.comp.level {}", value.level));
        lines.push(format!("tone.comp.ratio {}", value.ratio));
        lines.push(format!("tone.comp.threshold {}", value.threshold));
    }
    if let Some(value) = &tone.dist {
        lines.push(format!("tone.dist.switch {}", value.switch));
        lines.push(format!("tone.dist.level {}", value.level));
        lines.push(format!("tone.dist.gain {}", value.gain));
        lines.push(format!("tone.dist.tone {}", value.tone));
        lines.push(format!("tone.dist.mix {}", value.mix));
    }
    if let Some(value) = &tone.octave {
        lines.push(format!("tone.octave.switch {}", value.switch));
        lines.push(format!("tone.octave.dry {}", value.dry));
        lines.push(format!("tone.octave.wet {}", value.wet));
    }
    if let Some(value) = &tone.fx {
        lines.push(format!("tone.fx.switch {}", value.switch));
        lines.push(format!("tone.fx.type {}", value.kind));
        lines.push(format!("tone.fx.pre_delay {}", value.pre_delay));
        lines.push(format!("tone.fx.level {}", value.level));
        lines.push(format!("tone.fx.rate {}", value.rate));
        lines.push(format!("tone.fx.depth {}", value.depth));
        lines.push(format!("tone.fx.range {}", value.range));
        lines.push(format!("tone.fx.mix {}", value.mix));
    }
    if let Some(value) = &tone.dry {
        lines.push(format!("tone.dry.switch {}", value.switch));
        lines.push(format!("tone.dry.level {}", value.level));
    }
    if let Some(value) = &tone.delay {
        lines.push(format!("tone.delay.switch {}", value.switch));
        lines.push(format!("tone.delay.type {}", value.kind));
        lines.push(format!("tone.delay.time {}", value.time));
        lines.push(format!("tone.delay.feedback {}", value.feedback));
        lines.push(format!("tone.delay.level {}", value.level));
    }
    if let Some(value) = &tone.reverb {
        lines.push(format!("tone.reverb.switch {}", value.switch));
        lines.push(format!("tone.reverb.type {}", value.kind));
        lines.push(format!("tone.reverb.decay {}", value.decay));
        lines.push(format!("tone.reverb.pre_delay {}", value.pre_delay));
        lines.push(format!("tone.reverb.lp {}", value.lp));
        lines.push(format!("tone.reverb.hp {}", value.hp));
        lines.push(format!("tone.reverb.level {}", value.level));
    }
    lines
}

fn push_eq_lines(lines: &mut Vec<String>, root: &str, eq: &EqState) {
    lines.push(format!("{root}.switch {}", eq.switch));
    lines.push(format!("{root}.type {}", eq.kind));
    lines.push(format!("{root}.bands [{}]", join_u16(&eq.bands)));
    lines.push(format!("{root}.level {}", eq.level));
}

fn join_u16(values: &[u16]) -> String {
    values
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn tools_lines(tools: &ToolsState) -> Vec<String> {
    vec![
        format!("tools.drum_follow {}", tools.drum_follow),
        format!("tools.drum_switch {}", tools.drum_switch),
        format!("tools.drum_style {}", tools.drum_style),
        format!("tools.bpm {} ({} BPM)", tools.bpm, ui_bpm(tools.bpm)),
        format!("tools.loop_volume {}", tools.loop_volume),
        format!("tools.drum_volume {}", tools.drum_volume),
        format!("tools.ft_status {}", tools.ft_status),
    ]
}

fn ui_bpm(wire: u8) -> u16 {
    u16::from(wire) + 40
}

fn clone_eq_lines(clone_eq: &CloneEqState) -> Vec<String> {
    let mut lines = vec![
        format!("clone_eq.switch {}", clone_eq.switch),
        format!("clone_eq.type {}", clone_eq.kind),
    ];
    for (freq, gain) in clone_eq.freqs.iter().zip(clone_eq.gains.iter()) {
        lines.push(format!("{freq}: {gain}"));
    }
    lines
}

fn lamp_lines(lamp: &LampState) -> Vec<String> {
    vec![
        format!("lamp.mode {}", lamp.mode),
        format!("lamp.red {}", lamp.red),
        format!("lamp.green {}", lamp.green),
        format!("lamp.blue {}", lamp.blue),
    ]
}

fn tone_block_names(tone: &ToneState) -> Vec<&'static str> {
    let mut names = Vec::new();
    if tone.guitar_eq.is_some() {
        names.push("guitar_eq");
    }
    if tone.voice_eq.is_some() {
        names.push("voice_eq");
    }
    if tone.bt_eq.is_some() {
        names.push("bt_eq");
    }
    if tone.voice_reverb.is_some() {
        names.push("voice_reverb");
    }
    if tone.comp.is_some() {
        names.push("comp");
    }
    if tone.dist.is_some() {
        names.push("dist");
    }
    if tone.octave.is_some() {
        names.push("octave");
    }
    if tone.fx.is_some() {
        names.push("fx");
    }
    if tone.dry.is_some() {
        names.push("dry");
    }
    if tone.delay.is_some() {
        names.push("delay");
    }
    if tone.reverb.is_some() {
        names.push("reverb");
    }
    names
}

fn compact(root: &str, lines: &[String]) -> String {
    let prefix = format!("{root}.");
    lines
        .iter()
        .map(|line| line.strip_prefix(&prefix).unwrap_or(line))
        .collect::<Vec<_>>()
        .join(" ")
}

fn missing_lines(missing: &[StateIssue]) -> Vec<String> {
    if missing.is_empty() {
        return vec!["missing: none".to_string()];
    }
    missing
        .iter()
        .map(|issue| {
            let paths = issue
                .paths
                .iter()
                .map(|path| path.0.as_str())
                .collect::<Vec<_>>()
                .join(",");
            format!("missing: {paths} ({:?})", issue.reason)
        })
        .collect()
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
    if let Some(tone) = &state.tone {
        let blocks = tone_block_names(tone);
        if blocks.is_empty() {
            lines.push("tone: none".to_string());
        } else {
            lines.push(format!("tone: {}", blocks.join(",")));
        }
    }
    if let Some(tools) = &state.tools {
        lines.push(format!("tools: {}", compact("tools", &tools_lines(tools))));
    }
    if let Some(lamp) = &state.lamp {
        lines.push(format!("lamp: {}", compact("lamp", &lamp_lines(lamp))));
    }
    if let Some(clone_eq) = &state.clone_eq {
        lines.push(format!(
            "clone_eq: switch {} type {} bands {}",
            clone_eq.switch,
            clone_eq.kind,
            clone_eq.freqs.len(),
        ));
    }
    lines.extend(missing_lines(missing));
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

pub fn render_library_list(presets: &[LibraryPresetSummary], total: u32, json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::LibraryList {
            presets: presets.to_vec(),
            total,
        })
        .expect("serialize library list");
    }
    let mut lines: Vec<String> = presets
        .iter()
        .map(|preset| {
            format!(
                "{} {} {} {}",
                preset.id,
                preset.name,
                library_source(&preset.source),
                preset.updated_at,
            )
        })
        .collect();
    lines.push(format!("total: {total}"));
    lines.join("\n")
}

pub fn render_library_preset(preset: &LibraryPreset, json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::LibraryPreset {
            preset: preset.clone(),
        })
        .expect("serialize library preset");
    }
    let mut lines = vec![
        format!("id: {}", preset.id),
        format!("name: {}", preset.name),
        format!("source: {}", library_source(&preset.source)),
        format!(
            "captured_at: {}",
            preset.captured_at.as_deref().unwrap_or("-")
        ),
        format!("updated_at: {}", preset.updated_at),
    ];
    lines.extend(tone_lines(&preset.tone));
    lines.join("\n")
}

pub fn render_library_rename(preset: &LibraryPresetSummary, json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::LibraryRename {
            preset: preset.clone(),
        })
        .expect("serialize library rename");
    }
    format!("{} {} {}", preset.id, preset.name, preset.updated_at)
}

pub fn render_library_copy(preset: &LibraryPresetSummary, json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::LibraryCopy {
            preset: preset.clone(),
        })
        .expect("serialize library copy");
    }
    format!("{} {} {}", preset.id, preset.name, preset.updated_at)
}

pub fn render_library_import(result: &LibraryImportResult, json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::LibraryImport {
            result: result.clone(),
        })
        .expect("serialize library import");
    }
    format!("imported: {} renamed: {}", result.imported, result.renamed)
}

pub fn render_library_export(exported: usize, json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::LibraryExport { exported })
            .expect("serialize library export");
    }
    format!("exported: {exported}")
}

pub fn render_library_push(result: &PresetPushResult, json: bool) -> String {
    if json {
        return serde_json::to_string(&ApiResponse::PresetPush {
            result: result.clone(),
        })
        .expect("serialize library push");
    }
    format!(
        "pushed: {} to bank {} preset {}",
        result.name, result.bank, result.preset
    )
}

fn library_source(source: &Option<enya_client::LibrarySource>) -> String {
    match source {
        Some(source) => {
            let device = source.device_name.as_deref().unwrap_or(&source.device_id);
            format!("{}:{} {device}", source.bank, source.preset)
        }
        None => "-".into(),
    }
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
    use enya_client::{FactoryRestoreResult, StateIssueReason};
    use enya_core::{
        CloneEqState, DeviceIdentity, DistState, EqState, GlobalSettings, LampState, StatePath,
        ToneSetState, ToneState, ToolsState, VersionInfo,
    };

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

    fn eq() -> EqState {
        EqState {
            switch: 1,
            kind: 0,
            bands: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
            level: 60,
        }
    }

    fn tone() -> ToneState {
        ToneState {
            guitar_eq: Some(eq()),
            dist: Some(DistState {
                switch: 1,
                level: 20,
                gain: 30,
                tone: 40,
                mix: 50,
            }),
            ..ToneState::default()
        }
    }

    fn tools() -> ToolsState {
        ToolsState {
            drum_follow: 1,
            drum_switch: 1,
            drum_style: 0,
            bpm: 80,
            loop_volume: 12,
            drum_volume: 14,
            ft_status: 0,
        }
    }

    fn clone_eq() -> CloneEqState {
        let mut freqs = [0u16; 20];
        let mut gains = [0u16; 20];
        for (index, freq) in freqs.iter_mut().enumerate() {
            *freq = 20 + index as u16 * 100;
        }
        for (index, gain) in gains.iter_mut().enumerate() {
            *gain = index as u16;
        }
        CloneEqState {
            switch: 1,
            kind: 0,
            freqs,
            gains,
        }
    }

    #[test]
    fn tone_plain_prints_one_line_per_field() {
        let rendered = render_tone(&tone(), &[], false);
        let lines: Vec<&str> = rendered.lines().collect();
        assert!(lines.contains(&"tone.guitar_eq.switch 1"), "{rendered}");
        assert!(lines.contains(&"tone.guitar_eq.level 60"), "{rendered}");
        assert!(
            lines.contains(&"tone.guitar_eq.bands [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]"),
            "{rendered}"
        );
        assert!(lines.contains(&"tone.dist.gain 30"), "{rendered}");
        assert!(lines.contains(&"missing: none"), "{rendered}");
        assert!(
            !rendered.contains("voice_eq"),
            "an absent block must not be rendered: {rendered}"
        );
    }

    #[test]
    fn tone_plain_reports_missing_blocks() {
        let missing = vec![StateIssue {
            paths: vec![StatePath("tone.fx".into())],
            reason: StateIssueReason::Timeout,
        }];
        let rendered = render_tone(&tone(), &missing, false);
        assert!(
            rendered.contains("missing: tone.fx (Timeout)"),
            "{rendered}"
        );
    }

    #[test]
    fn tone_json_is_one_envelope() {
        let rendered = render_tone(&tone(), &[], true);
        let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["type"], "tone");
        assert_eq!(parsed["data"]["tone"]["dist"]["gain"], 30);
        assert_eq!(parsed["data"]["missing"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn tools_plain_shows_the_ui_bpm() {
        let rendered = render_tools(&tools(), &[], false);
        assert!(rendered.contains("tools.bpm 80 (120 BPM)"), "{rendered}");
        assert!(rendered.contains("tools.drum_style 0"), "{rendered}");
        assert!(rendered.contains("tools.ft_status 0"), "{rendered}");
    }

    #[test]
    fn tools_json_is_one_envelope() {
        let rendered = render_tools(&tools(), &[], true);
        let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["type"], "tools");
        assert_eq!(parsed["data"]["tools"]["bpm"], 80);
    }

    #[test]
    fn clone_eq_plain_prints_twenty_pairs() {
        let rendered = render_clone_eq(&clone_eq(), &[], false);
        let pairs: Vec<&str> = rendered
            .lines()
            .filter(|line| !line.starts_with("clone_eq.") && !line.starts_with("missing:"))
            .collect();
        assert_eq!(pairs.len(), 20, "{rendered}");
        assert_eq!(pairs[0], "20: 0");
        assert_eq!(pairs[19], "1920: 19");
    }

    #[test]
    fn clone_eq_json_is_one_envelope() {
        let rendered = render_clone_eq(&clone_eq(), &[], true);
        let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["type"], "clone_eq");
        assert_eq!(parsed["data"]["clone_eq"]["freqs"][0], 20);
    }

    #[test]
    fn state_plain_shows_new_roots_without_duplicating_blocks() {
        let state = DeviceState {
            tone: Some(tone()),
            tools: Some(tools()),
            lamp: Some(LampState {
                mode: 1,
                red: 2,
                green: 3,
                blue: 4,
            }),
            clone_eq: Some(clone_eq()),
            ..DeviceState::default()
        };
        let rendered = render_state(&state, &[], false);
        assert!(rendered.contains("tone: guitar_eq,dist"), "{rendered}");
        assert!(
            rendered.contains(
                "tools: drum_follow 1 drum_switch 1 drum_style 0 bpm 80 (120 BPM) loop_volume 12 drum_volume 14 ft_status 0"
            ),
            "{rendered}"
        );
        assert!(
            rendered.contains("lamp: mode 1 red 2 green 3 blue 4"),
            "{rendered}"
        );
        assert!(
            rendered.contains("clone_eq: switch 1 type 0 bands 20"),
            "{rendered}"
        );
        assert!(
            !rendered.contains("tone.guitar_eq.switch"),
            "state must stay compact: {rendered}"
        );
    }

    #[test]
    fn value_tone_plain_uses_block_lines() {
        let rendered = render_value(&ApiValue::Tone(tone()), false);
        assert!(rendered.contains("tone.dist.gain 30"), "{rendered}");
    }

    #[test]
    fn value_lamp_plain_prints_the_colour() {
        let rendered = render_value(
            &ApiValue::Lamp(LampState {
                mode: 1,
                red: 2,
                green: 3,
                blue: 4,
            }),
            false,
        );
        assert!(rendered.contains("lamp.red 2"), "{rendered}");
    }

    fn restored(bank: u8, preset: u8, name: &str) -> FactoryRestoreResult {
        FactoryRestoreResult {
            bank,
            preset,
            name: name.into(),
            tone: ToneState::default(),
            tone_set: ToneSetState {
                bank,
                presets: [0; 4],
            },
        }
    }

    #[test]
    fn factory_batch_failure_is_printed_before_the_partial_count() {
        let report = FactoryBatchReport {
            restored: vec![restored(0, 0, "Dread"), restored(0, 1, "Finger")],
            failed: Some(crate::run::FactoryFailure {
                stage: crate::run::FactoryFailureStage::Slot,
                bank: Some(0),
                preset: Some(2),
                error: "timeout".into(),
            }),
        };
        let rendered = render_factory_batch(&report, 5, false);
        let failure = rendered.find("failed at bank 1 preset 3: timeout").unwrap();
        let count = rendered
            .find("Wrote 2/5 factory slots before stopping")
            .unwrap();
        assert!(failure < count, "{rendered}");
        assert!(
            !rendered.contains("Wrote 2/5 factory slots\n"),
            "{rendered}"
        );
    }

    #[test]
    fn factory_batch_success_still_reports_the_count() {
        let report = FactoryBatchReport {
            restored: vec![restored(0, 0, "Dread")],
            failed: None,
        };
        assert_eq!(
            render_factory_batch(&report, 1, false),
            "Dread\nWrote 1/1 factory slots"
        );
    }
}
