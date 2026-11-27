use crate::model::{CommandId, DeviceState, Event};

const READ_COMMANDS: [CommandId; 10] = [
    CommandId::GetVersion,
    CommandId::GetActiveState,
    CommandId::GetDeviceId,
    CommandId::GetGlobalSettings,
    CommandId::GetSoundConsole,
    CommandId::GetSoundConsoleMode,
    CommandId::GetToneSet,
    CommandId::GetToneName,
    CommandId::GetResetStatus,
    CommandId::GetWirelessPair,
];

pub fn state_paths_for(id: CommandId) -> &'static [&'static str] {
    match id {
        CommandId::GetVersion => &[
            "version.device_name",
            "version.boot_version",
            "version.app_version",
            "version.device_version",
            "version.run_mode",
        ],
        CommandId::GetActiveState => &["active_state"],
        CommandId::GetDeviceId => &["identity.device_id", "identity.device_level"],
        CommandId::GetGlobalSettings => &[
            "global.master_volume",
            "global.screen_light",
            "global.auto_close_time",
            "global.language",
            "global.tuner_sound",
            "global.battery",
        ],
        CommandId::GetSoundConsole => &[
            "mixer.type",
            "mixer.gt_in",
            "mixer.channels.line_out",
            "mixer.channels.line_in",
            "mixer.channels.otg",
            "mixer.channels.mic",
            "mixer.channels.hp",
            "mixer.channels.bt",
            "mixer.channels.gt",
        ],
        CommandId::GetSoundConsoleMode => &["mixer.switch"],
        CommandId::GetToneSet => &["tone_set.bank", "tone_set.presets"],
        CommandId::GetResetStatus => &["reset_status"],
        CommandId::GetWirelessPair => &["wireless.fs_status", "wireless.mic_status"],
        _ => &[],
    }
}

pub fn command_for_state_path(path: &str) -> Option<CommandId> {
    READ_COMMANDS
        .into_iter()
        .find(|id| state_paths_for(*id).contains(&path))
}

impl DeviceState {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::VersionInfo(info) => self.version = Some(info.clone()),
            Event::ActiveState(active) => self.active_state = Some(*active),
            Event::DeviceIdentity(identity) => self.identity = Some(identity.clone()),
            Event::GlobalSettings(settings) => self.global = Some(settings.clone()),
            Event::SoundConsole(console) => {
                let mixer = self.mixer.get_or_insert_default();
                // Byte 0 of the 18-byte console payload is a write header, not
                // the switch; only 0x1019 is authoritative (NEXG SE V0.0.5).
                mixer.kind = console.kind;
                mixer.gt_in = console.gt_in;
                mixer.channels = console.channels;
            }
            Event::SoundConsoleMode(mode) => {
                let mixer = self.mixer.get_or_insert_default();
                mixer.switch = mode.switch;
                mixer.kind = mode.kind;
            }
            Event::ToneSet(set) => self.tone_set = Some(set.clone()),
            Event::ToneName(_) => {}
            Event::ResetStatus(status) => self.reset_status = Some(*status),
            Event::WirelessPair(pair) => self.wireless = Some(*pair),
            Event::Raw { .. } => {}
        }
    }
}
