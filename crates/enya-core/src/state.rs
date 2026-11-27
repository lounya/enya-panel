use crate::model::{CommandId, DeviceState, Event};

const READ_COMMANDS: [CommandId; 24] = [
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
    CommandId::GetGuitarEq,
    CommandId::GetVoiceEq,
    CommandId::GetBtEq,
    CommandId::GetVoiceReverb,
    CommandId::GetComp,
    CommandId::GetDist,
    CommandId::GetOctave,
    CommandId::GetFx,
    CommandId::GetDry,
    CommandId::GetDelay,
    CommandId::GetReverb,
    CommandId::GetCloneEq,
    CommandId::GetLamp,
    CommandId::GetTools,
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
        CommandId::GetGuitarEq => &[
            "tone.guitar_eq.switch",
            "tone.guitar_eq.type",
            "tone.guitar_eq.bands.0",
            "tone.guitar_eq.bands.1",
            "tone.guitar_eq.bands.2",
            "tone.guitar_eq.bands.3",
            "tone.guitar_eq.bands.4",
            "tone.guitar_eq.bands.5",
            "tone.guitar_eq.bands.6",
            "tone.guitar_eq.bands.7",
            "tone.guitar_eq.bands.8",
            "tone.guitar_eq.bands.9",
            "tone.guitar_eq.level",
        ],
        CommandId::GetVoiceEq => &[
            "tone.voice_eq.switch",
            "tone.voice_eq.type",
            "tone.voice_eq.bands.0",
            "tone.voice_eq.bands.1",
            "tone.voice_eq.bands.2",
            "tone.voice_eq.bands.3",
            "tone.voice_eq.bands.4",
            "tone.voice_eq.bands.5",
            "tone.voice_eq.bands.6",
            "tone.voice_eq.bands.7",
            "tone.voice_eq.bands.8",
            "tone.voice_eq.bands.9",
            "tone.voice_eq.level",
        ],
        CommandId::GetBtEq => &[
            "tone.bt_eq.switch",
            "tone.bt_eq.type",
            "tone.bt_eq.bands.0",
            "tone.bt_eq.bands.1",
            "tone.bt_eq.bands.2",
            "tone.bt_eq.bands.3",
            "tone.bt_eq.bands.4",
            "tone.bt_eq.bands.5",
            "tone.bt_eq.bands.6",
            "tone.bt_eq.bands.7",
            "tone.bt_eq.bands.8",
            "tone.bt_eq.bands.9",
            "tone.bt_eq.level",
        ],
        CommandId::GetVoiceReverb => &[
            "tone.voice_reverb.switch",
            "tone.voice_reverb.type",
            "tone.voice_reverb.level",
        ],
        CommandId::GetComp => &[
            "tone.comp.switch",
            "tone.comp.attack",
            "tone.comp.release",
            "tone.comp.level",
            "tone.comp.ratio",
            "tone.comp.threshold",
        ],
        CommandId::GetDist => &[
            "tone.dist.switch",
            "tone.dist.level",
            "tone.dist.gain",
            "tone.dist.tone",
            "tone.dist.mix",
        ],
        CommandId::GetOctave => &["tone.octave.switch", "tone.octave.dry", "tone.octave.wet"],
        CommandId::GetFx => &[
            "tone.fx.switch",
            "tone.fx.type",
            "tone.fx.pre_delay",
            "tone.fx.level",
            "tone.fx.rate",
            "tone.fx.depth",
            "tone.fx.range",
            "tone.fx.mix",
        ],
        CommandId::GetDry => &["tone.dry.switch", "tone.dry.level"],
        CommandId::GetDelay => &[
            "tone.delay.switch",
            "tone.delay.type",
            "tone.delay.time",
            "tone.delay.feedback",
            "tone.delay.level",
        ],
        CommandId::GetReverb => &[
            "tone.reverb.switch",
            "tone.reverb.type",
            "tone.reverb.decay",
            "tone.reverb.pre_delay",
            "tone.reverb.lp",
            "tone.reverb.hp",
            "tone.reverb.level",
        ],
        CommandId::GetCloneEq => &[
            "clone_eq.switch",
            "clone_eq.type",
            "clone_eq.freqs.0",
            "clone_eq.freqs.1",
            "clone_eq.freqs.2",
            "clone_eq.freqs.3",
            "clone_eq.freqs.4",
            "clone_eq.freqs.5",
            "clone_eq.freqs.6",
            "clone_eq.freqs.7",
            "clone_eq.freqs.8",
            "clone_eq.freqs.9",
            "clone_eq.freqs.10",
            "clone_eq.freqs.11",
            "clone_eq.freqs.12",
            "clone_eq.freqs.13",
            "clone_eq.freqs.14",
            "clone_eq.freqs.15",
            "clone_eq.freqs.16",
            "clone_eq.freqs.17",
            "clone_eq.freqs.18",
            "clone_eq.freqs.19",
            "clone_eq.gains.0",
            "clone_eq.gains.1",
            "clone_eq.gains.2",
            "clone_eq.gains.3",
            "clone_eq.gains.4",
            "clone_eq.gains.5",
            "clone_eq.gains.6",
            "clone_eq.gains.7",
            "clone_eq.gains.8",
            "clone_eq.gains.9",
            "clone_eq.gains.10",
            "clone_eq.gains.11",
            "clone_eq.gains.12",
            "clone_eq.gains.13",
            "clone_eq.gains.14",
            "clone_eq.gains.15",
            "clone_eq.gains.16",
            "clone_eq.gains.17",
            "clone_eq.gains.18",
            "clone_eq.gains.19",
        ],
        CommandId::GetLamp => &["lamp.mode", "lamp.red", "lamp.green", "lamp.blue"],
        CommandId::GetTools => &[
            "tools.drum_follow",
            "tools.drum_switch",
            "tools.drum_style",
            "tools.bpm",
            "tools.loop_volume",
            "tools.drum_volume",
            "tools.ft_status",
        ],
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
            Event::GuitarEq(eq) => self.tone.get_or_insert_default().guitar_eq = Some(*eq),
            Event::VoiceEq(eq) => self.tone.get_or_insert_default().voice_eq = Some(*eq),
            Event::BtEq(eq) => self.tone.get_or_insert_default().bt_eq = Some(*eq),
            Event::VoiceReverb(reverb) => {
                self.tone.get_or_insert_default().voice_reverb = Some(*reverb);
            }
            Event::Comp(comp) => self.tone.get_or_insert_default().comp = Some(*comp),
            Event::Dist(dist) => self.tone.get_or_insert_default().dist = Some(*dist),
            Event::Octave(octave) => self.tone.get_or_insert_default().octave = Some(*octave),
            Event::Fx(fx) => self.tone.get_or_insert_default().fx = Some(*fx),
            Event::Dry(dry) => self.tone.get_or_insert_default().dry = Some(*dry),
            Event::Delay(delay) => self.tone.get_or_insert_default().delay = Some(*delay),
            Event::Reverb(reverb) => self.tone.get_or_insert_default().reverb = Some(*reverb),
            Event::CloneEq(eq) => self.clone_eq = Some(*eq),
            Event::Lamp(lamp) => self.lamp = Some(*lamp),
            Event::Tools(tools) => self.tools = Some(*tools),
            Event::Raw { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CloneEqState, DistState, FxState, LampState, ToolsState};

    #[test]
    fn tone_paths_resolve_to_their_read_command() {
        assert_eq!(
            command_for_state_path("tone.dist.gain"),
            Some(CommandId::GetDist)
        );
        assert_eq!(
            command_for_state_path("tone.fx.depth"),
            Some(CommandId::GetFx)
        );
        assert_eq!(
            command_for_state_path("tools.bpm"),
            Some(CommandId::GetTools)
        );
        assert_eq!(command_for_state_path("lamp.red"), Some(CommandId::GetLamp));
        assert_eq!(
            command_for_state_path("clone_eq.gains.19"),
            Some(CommandId::GetCloneEq)
        );
        assert_eq!(
            command_for_state_path("global.master_volume"),
            Some(CommandId::GetGlobalSettings)
        );
    }

    #[test]
    fn apply_merges_every_stage3_block() {
        let mut state = DeviceState::default();
        state.apply(&Event::Dist(DistState {
            switch: 0,
            level: 10,
            gain: 30,
            tone: 50,
            mix: 100,
        }));
        state.apply(&Event::Fx(FxState {
            switch: 1,
            kind: 3,
            pre_delay: 0,
            level: 0,
            rate: 40,
            depth: 50,
            range: 60,
            mix: 70,
        }));
        state.apply(&Event::Tools(ToolsState {
            bpm: 80,
            ..ToolsState::default()
        }));
        state.apply(&Event::Lamp(LampState {
            mode: 1,
            red: 2,
            green: 3,
            blue: 4,
        }));
        state.apply(&Event::CloneEq(CloneEqState {
            switch: 0,
            kind: 0,
            freqs: [1000; 20],
            gains: [12; 20],
        }));
        let tone = state.tone.unwrap();
        assert_eq!(tone.dist.unwrap().gain, 30);
        assert_eq!(tone.fx.unwrap().range, 60);
        assert_eq!(state.tools.unwrap().bpm, 80);
        assert_eq!(state.lamp.unwrap().mode, 1);
        assert_eq!(state.clone_eq.unwrap().gains[0], 12);
    }
}
