use crate::command_map::{
    CommandFixture, CommandMap, CommandMapError, CommandSpec, Correlation, EventMapping,
    FieldEncoding, FieldValue, ResponseSpec,
};
use crate::frame::{DecodeError, EncodeError, Frame, RawFrame};
use crate::plan::ResponseMatcher;
use enya_core::{
    CloneEqState, Command, CommandId, CommandParams, CompState, DelayState, DeviceIdentity,
    DistState, DryState, EqState, Event, FxState, GlobalSettings, LampState, MixerChannels,
    OctaveState, ReverbState, SoundConsoleModeState, SoundConsoleState, ToneNameState,
    ToneSetState, ToolsState, VersionInfo, VoiceReverbState, WirelessPairState,
};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Nexg2CommandMap {
    specs: HashMap<CommandId, CommandSpec>,
    fixtures: HashMap<CommandId, CommandFixture>,
}

#[derive(Deserialize)]
struct CommandFile {
    commands: Vec<CommandSpec>,
}

#[derive(Deserialize)]
struct OverrideFile {
    commands: Vec<CommandOverride>,
}

#[derive(Deserialize)]
struct CommandOverride {
    id: CommandId,
    #[serde(default)]
    verified: Option<bool>,
    #[serde(default)]
    effect_verified: Option<bool>,
    #[serde(default)]
    response_opcode: Option<u16>,
}

impl Nexg2CommandMap {
    pub fn from_toml(input: &str) -> Result<Self, CommandMapError> {
        let file: CommandFile = toml::from_str(input)?;
        let mut specs = HashMap::new();
        let mut fixtures = HashMap::new();
        for spec in file.commands {
            // get_version is the only command with request opcode 0x0000 (T4/Q.java:88)
            let zero_request = spec.request_opcode == 0 && spec.id != CommandId::GetVersion;
            // A zero response opcode means the firmware stays silent: allowed only
            // for the write-only tone mode, a mixer write that the prologue
            // records as silent, and the unproven wireless pairing write.
            let zero_response = spec.response_opcode == 0
                && !matches!(
                    spec.id,
                    CommandId::SetToneMode
                        | CommandId::SetSoundConsole
                        | CommandId::SetWirelessPair
                );
            if zero_request || zero_response {
                return Err(CommandMapError::ZeroOpcode(spec.id));
            }
            let fixture = match (&spec.fixture, spec.verified) {
                (Some(fixture), _) => Some(CommandFixture {
                    request: hex::decode(&fixture.request)
                        .map_err(|error| CommandMapError::Hex(spec.id, error))?,
                    response: hex::decode(&fixture.response)
                        .map_err(|error| CommandMapError::Hex(spec.id, error))?,
                }),
                (None, true) => return Err(CommandMapError::MissingFixture(spec.id)),
                (None, false) => None,
            };
            let id = spec.id;
            if specs.insert(id, spec).is_some() {
                return Err(CommandMapError::DuplicateCommand(id));
            }
            if let Some(fixture) = fixture {
                fixtures.insert(id, fixture);
            }
        }
        Ok(Self { specs, fixtures })
    }

    pub fn from_toml_with_overrides(
        production: &str,
        overrides: &str,
    ) -> Result<Self, CommandMapError> {
        let mut map = Self::from_toml(production)?;
        let file: OverrideFile = toml::from_str(overrides)?;
        for entry in file.commands {
            let spec = map
                .specs
                .get_mut(&entry.id)
                .ok_or(CommandMapError::UnknownOverride(entry.id))?;
            let mut changed = false;
            let mut first_field = None;
            if let Some(verified) = entry.verified {
                first_field.get_or_insert("verified");
                changed |= spec.verified != verified;
                spec.verified = verified;
                if verified {
                    map.fixtures
                        .entry(entry.id)
                        .or_insert_with(|| CommandFixture {
                            request: Vec::new(),
                            response: Vec::new(),
                        });
                } else {
                    map.fixtures.remove(&entry.id);
                }
            }
            if let Some(effect_verified) = entry.effect_verified {
                first_field.get_or_insert("effect_verified");
                changed |= spec.effect_verified != effect_verified;
                spec.effect_verified = effect_verified;
            }
            if let Some(response_opcode) = entry.response_opcode {
                first_field.get_or_insert("response_opcode");
                changed |= spec.response_opcode != response_opcode;
                spec.response_opcode = response_opcode;
            }
            if !changed {
                return Err(CommandMapError::DeadOverride(
                    entry.id,
                    first_field.unwrap_or("no fields"),
                ));
            }
        }
        Ok(map)
    }

    pub fn without_commands(mut self, ids: &[CommandId]) -> Self {
        for id in ids {
            self.specs.remove(id);
            self.fixtures.remove(id);
        }
        self
    }

    pub fn spec(&self, id: CommandId) -> Option<&CommandSpec> {
        self.specs.get(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (CommandId, &CommandSpec)> {
        self.specs.iter().map(|(id, spec)| (*id, spec))
    }

    pub fn fixture(&self, id: CommandId) -> Option<&CommandFixture> {
        self.fixtures.get(&id)
    }

    pub fn id_for_response_opcode(&self, opcode: u16) -> Option<CommandId> {
        self.ids_for_response_opcode(opcode).into_iter().next()
    }

    pub fn ids_for_response_opcode(&self, opcode: u16) -> Vec<CommandId> {
        let mut ids: Vec<CommandId> = self
            .specs
            .values()
            .filter(|spec| spec.response_opcode == opcode)
            .map(|spec| spec.id)
            .collect();
        ids.sort_by_key(|id| u8::from(!Self::is_read_command(*id)));
        ids
    }

    fn is_read_command(id: CommandId) -> bool {
        matches!(
            id,
            CommandId::GetVersion
                | CommandId::GetActiveState
                | CommandId::GetDeviceId
                | CommandId::GetGlobalSettings
                | CommandId::GetSoundConsole
                | CommandId::GetSoundConsoleMode
                | CommandId::GetToneSet
                | CommandId::GetToneName
                | CommandId::GetResetStatus
                | CommandId::GetWirelessPair
                | CommandId::GetGuitarEq
                | CommandId::GetVoiceEq
                | CommandId::GetBtEq
                | CommandId::GetVoiceReverb
                | CommandId::GetComp
                | CommandId::GetDist
                | CommandId::GetOctave
                | CommandId::GetFx
                | CommandId::GetDry
                | CommandId::GetDelay
                | CommandId::GetReverb
                | CommandId::GetCloneEq
                | CommandId::GetLamp
                | CommandId::GetTools
        )
    }

    fn encode_command(&self, cmd: &Command) -> Result<Vec<Frame>, EncodeError> {
        let spec = self
            .specs
            .get(&cmd.id)
            .ok_or(EncodeError::UnsupportedCommand)?;
        let mut payload = spec.request.clone();
        match &cmd.params {
            CommandParams::None => {
                if !spec.request_layout.params.is_empty() {
                    return Err(EncodeError::ParamsMismatch);
                }
            }
            CommandParams::GlobalSettings {
                master_volume,
                screen_light,
                auto_close_time,
                language,
                tuner_sound,
            } => {
                write_param(&mut payload, spec, "master_volume", &[*master_volume])?;
                write_param(&mut payload, spec, "screen_light", &[*screen_light])?;
                write_param(&mut payload, spec, "auto_close_time", &[*auto_close_time])?;
                write_param(&mut payload, spec, "language", &[*language])?;
                write_param(&mut payload, spec, "tuner_sound", &[*tuner_sound])?;
            }
            CommandParams::SoundConsole {
                switch,
                kind,
                gt_in,
                channels,
            } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "kind", &[*kind])?;
                write_param(&mut payload, spec, "gt_in", &gt_in.to_be_bytes())?;
                let channels = channels.ok_or(EncodeError::ParamsMismatch)?;
                write_channels(&mut payload, spec, &channels)?;
            }
            CommandParams::SoundConsoleMode {
                switch,
                kind,
                volume,
            } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "kind", &[*kind])?;
                write_param(&mut payload, spec, "volume", &volume.to_be_bytes())?;
            }
            CommandParams::ToneSet { bank, presets } => {
                write_param(&mut payload, spec, "bank", &[*bank])?;
                for (index, preset) in presets.iter().enumerate() {
                    write_param(&mut payload, spec, &format!("preset{index}"), &[*preset])?;
                }
            }
            CommandParams::ToneName { bank, preset } => {
                write_param(&mut payload, spec, "bank", &[*bank])?;
                write_param(&mut payload, spec, "preset", &[*preset])?;
            }
            CommandParams::SaveToneName { bank, preset, name } => {
                write_param(&mut payload, spec, "bank", &[*bank])?;
                write_param(&mut payload, spec, "preset", &[*preset])?;
                write_param(&mut payload, spec, "name", &encode_name(name)?)?;
            }
            CommandParams::ActiveState(active) => {
                write_param(&mut payload, spec, "active_state", &[u8::from(*active)])?;
            }
            CommandParams::ToneMode { mode } => {
                write_param(&mut payload, spec, "mode", &[*mode])?;
            }
            CommandParams::Eq {
                switch,
                kind,
                bands,
                level,
            } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "kind", &[*kind])?;
                for (index, band) in bands.iter().enumerate() {
                    write_param(
                        &mut payload,
                        spec,
                        &format!("band{index}"),
                        &band.to_be_bytes(),
                    )?;
                }
                write_param(&mut payload, spec, "level", &level.to_be_bytes())?;
            }
            CommandParams::VoiceReverb {
                switch,
                kind,
                level,
            } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "kind", &[*kind])?;
                write_param(&mut payload, spec, "level", &level.to_be_bytes())?;
            }
            CommandParams::Comp {
                switch,
                attack,
                release,
                level,
                ratio,
                threshold,
            } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "attack", &attack.to_be_bytes())?;
                write_param(&mut payload, spec, "release", &release.to_be_bytes())?;
                write_param(&mut payload, spec, "level", &level.to_be_bytes())?;
                write_param(&mut payload, spec, "ratio", &ratio.to_be_bytes())?;
                write_param(&mut payload, spec, "threshold", &threshold.to_be_bytes())?;
            }
            CommandParams::Dist {
                switch,
                level,
                gain,
                tone,
                mix,
            } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "level", &level.to_be_bytes())?;
                write_param(&mut payload, spec, "gain", &gain.to_be_bytes())?;
                write_param(&mut payload, spec, "tone", &tone.to_be_bytes())?;
                write_param(&mut payload, spec, "mix", &mix.to_be_bytes())?;
            }
            CommandParams::Octave { switch, dry, wet } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "dry", &dry.to_be_bytes())?;
                write_param(&mut payload, spec, "wet", &wet.to_be_bytes())?;
            }
            CommandParams::Fx {
                switch,
                kind,
                pre_delay,
                level,
                depth,
                rate,
                range,
                mix,
            } => {
                // FX slots change meaning with the type and the payload length
                // changes too, so the template is not used.
                let mut bytes = vec![*switch, *kind];
                match kind {
                    0 => {
                        bytes.extend(pre_delay.ok_or(EncodeError::ParamsMismatch)?.to_be_bytes());
                        bytes.extend(level.ok_or(EncodeError::ParamsMismatch)?.to_be_bytes());
                        bytes.extend(depth.to_be_bytes());
                        bytes.extend(rate.to_be_bytes());
                    }
                    1 | 2 => {
                        bytes.extend(depth.to_be_bytes());
                        bytes.extend(rate.to_be_bytes());
                        bytes.extend([0, 0]);
                    }
                    3 => {
                        bytes.extend(range.ok_or(EncodeError::ParamsMismatch)?.to_be_bytes());
                        bytes.extend(rate.to_be_bytes());
                        bytes.extend(depth.to_be_bytes());
                        bytes.extend(mix.ok_or(EncodeError::ParamsMismatch)?.to_be_bytes());
                    }
                    _ => return Err(EncodeError::ParamsMismatch),
                }
                payload = bytes;
            }
            CommandParams::Dry { switch, level } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "level", &level.to_be_bytes())?;
            }
            CommandParams::Delay {
                switch,
                kind,
                time,
                feedback,
                level,
            } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "kind", &[*kind])?;
                write_param(&mut payload, spec, "time", &time.to_be_bytes())?;
                write_param(&mut payload, spec, "feedback", &feedback.to_be_bytes())?;
                write_param(&mut payload, spec, "level", &level.to_be_bytes())?;
            }
            CommandParams::Reverb {
                switch,
                kind,
                decay,
                pre_delay,
                lp,
                hp,
                level,
            } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "kind", &[*kind])?;
                write_param(&mut payload, spec, "decay", &decay.to_be_bytes())?;
                write_param(&mut payload, spec, "pre_delay", &pre_delay.to_be_bytes())?;
                write_param(&mut payload, spec, "lp", &lp.to_be_bytes())?;
                write_param(&mut payload, spec, "hp", &hp.to_be_bytes())?;
                write_param(&mut payload, spec, "level", &level.to_be_bytes())?;
            }
            CommandParams::CloneEq {
                switch,
                kind,
                freqs,
                gains,
            } => {
                write_param(&mut payload, spec, "switch", &[*switch])?;
                write_param(&mut payload, spec, "kind", &[*kind])?;
                for (index, freq) in freqs.iter().enumerate() {
                    write_param(
                        &mut payload,
                        spec,
                        &format!("freq{index}"),
                        &freq.to_be_bytes(),
                    )?;
                }
                for (index, gain) in gains.iter().enumerate() {
                    write_param(
                        &mut payload,
                        spec,
                        &format!("gain{index}"),
                        &gain.to_be_bytes(),
                    )?;
                }
            }
            CommandParams::Lamp {
                mode,
                red,
                green,
                blue,
            } => {
                write_param(&mut payload, spec, "mode", &[*mode])?;
                write_param(&mut payload, spec, "red", &[*red])?;
                write_param(&mut payload, spec, "green", &[*green])?;
                write_param(&mut payload, spec, "blue", &[*blue])?;
            }
            CommandParams::Tools {
                drum_follow,
                drum_switch,
                drum_style,
                bpm,
                loop_volume,
                drum_volume,
                board_key,
            } => {
                write_param(&mut payload, spec, "drum_follow", &[*drum_follow])?;
                write_param(&mut payload, spec, "drum_switch", &[*drum_switch])?;
                write_param(&mut payload, spec, "drum_style", &[*drum_style])?;
                write_param(&mut payload, spec, "bpm", &[*bpm])?;
                write_param(&mut payload, spec, "loop_volume", &[*loop_volume])?;
                write_param(&mut payload, spec, "drum_volume", &[*drum_volume])?;
                write_param(&mut payload, spec, "board_key", &[*board_key])?;
            }
            CommandParams::WirelessPair { part_type, mode } => {
                write_param(&mut payload, spec, "part_type", &[*part_type])?;
                write_param(&mut payload, spec, "mode", &[*mode])?;
            }
        }
        Ok(vec![Frame {
            opcode: spec.request_opcode,
            payload,
        }])
    }

    fn decode_frame(&self, id: CommandId, frame: &RawFrame) -> Result<Vec<Event>, DecodeError> {
        let spec = self.specs.get(&id).ok_or(DecodeError::Malformed)?;
        if frame.opcode != spec.response_opcode {
            return Err(DecodeError::Malformed);
        }
        let fields = if spec.event == EventMapping::SoundConsole {
            // The mixer has a custom length-driven decoder; a 4-byte response
            // must not be parsed through an 18-byte field list.
            Vec::new()
        } else {
            decode_fields(&spec.response, &frame.payload)?
        };
        match spec.event {
            EventMapping::VersionInfo => Ok(vec![Event::VersionInfo(VersionInfo {
                device_name: text_field(&fields, "device_name")?,
                boot_version: text_field(&fields, "boot_version")?,
                app_version: text_field(&fields, "app_version")?,
                device_version: text_field(&fields, "device_version")?,
                run_mode: text_field(&fields, "run_mode")?,
            })]),
            EventMapping::ActiveState => {
                Ok(vec![Event::ActiveState(u8_field(&fields, "active_state")?)])
            }
            EventMapping::DeviceIdentity => Ok(vec![Event::DeviceIdentity(DeviceIdentity {
                device_level: u8_field(&fields, "device_level")?,
                device_id: hex_field(&fields, "device_id")?,
            })]),
            EventMapping::GlobalSettings => Ok(vec![Event::GlobalSettings(GlobalSettings {
                master_volume: u8_field(&fields, "master_volume")?,
                screen_light: u8_field(&fields, "screen_light")?,
                auto_close_time: u8_field(&fields, "auto_close_time")?,
                language: u8_field(&fields, "language")?,
                tuner_sound: u8_field(&fields, "tuner_sound")?,
                battery: u8_field(&fields, "battery")?,
            })]),
            EventMapping::SoundConsole => decode_sound_console(&frame.payload),
            EventMapping::SoundConsoleMode => {
                Ok(vec![Event::SoundConsoleMode(SoundConsoleModeState {
                    switch: u8_field(&fields, "switch")?,
                    kind: u8_field(&fields, "kind")?,
                    volume: u16_field(&fields, "volume")?,
                })])
            }
            EventMapping::ToneSet => Ok(vec![Event::ToneSet(ToneSetState {
                bank: u8_field(&fields, "bank")?,
                presets: [
                    u8_field(&fields, "preset0")?,
                    u8_field(&fields, "preset1")?,
                    u8_field(&fields, "preset2")?,
                    u8_field(&fields, "preset3")?,
                ],
            })]),
            EventMapping::ToneName => Ok(vec![Event::ToneName(ToneNameState {
                bank: u8_field(&fields, "bank")?,
                preset: u8_field(&fields, "preset")?,
                name: text_field(&fields, "name")?,
            })]),
            EventMapping::ResetStatus => Ok(vec![Event::ResetStatus(u8_field(&fields, "status")?)]),
            EventMapping::WirelessPair => Ok(vec![Event::WirelessPair(WirelessPairState {
                fs_status: u8_field(&fields, "fs_status")?,
                mic_status: u8_field(&fields, "mic_status")?,
            })]),
            EventMapping::GuitarEq => Ok(vec![Event::GuitarEq(decode_eq(&frame.payload)?)]),
            EventMapping::VoiceEq => Ok(vec![Event::VoiceEq(decode_eq(&frame.payload)?)]),
            EventMapping::BtEq => Ok(vec![Event::BtEq(decode_eq(&frame.payload)?)]),
            EventMapping::VoiceReverb => {
                Ok(vec![Event::VoiceReverb(decode_voice_reverb(&fields)?)])
            }
            EventMapping::Comp => Ok(vec![Event::Comp(decode_comp(&fields)?)]),
            EventMapping::Dist => Ok(vec![Event::Dist(decode_dist(&fields)?)]),
            EventMapping::Octave => Ok(vec![Event::Octave(decode_octave(&fields)?)]),
            EventMapping::Fx => Ok(vec![Event::Fx(decode_fx(&frame.payload)?)]),
            EventMapping::Dry => Ok(vec![Event::Dry(decode_dry(&fields)?)]),
            EventMapping::Delay => Ok(vec![Event::Delay(decode_delay(&fields)?)]),
            EventMapping::Reverb => Ok(vec![Event::Reverb(decode_reverb(&fields)?)]),
            EventMapping::CloneEq => Ok(vec![Event::CloneEq(decode_clone_eq(&frame.payload)?)]),
            EventMapping::Lamp => Ok(vec![Event::Lamp(decode_lamp(&frame.payload)?)]),
            EventMapping::Tools => Ok(vec![Event::Tools(decode_tools(&frame.payload)?)]),
            EventMapping::None => Ok(Vec::new()),
        }
    }
}

fn read_u16(payload: &[u8], offset: usize) -> Result<u16, DecodeError> {
    let bytes: [u8; 2] = payload
        .get(offset..offset + 2)
        .ok_or(DecodeError::Malformed)?
        .try_into()
        .map_err(|_| DecodeError::Malformed)?;
    Ok(u16::from_be_bytes(bytes))
}

fn decode_eq(payload: &[u8]) -> Result<EqState, DecodeError> {
    let mut bands = [0u16; 10];
    for (index, band) in bands.iter_mut().enumerate() {
        *band = read_u16(payload, 2 + index * 2)?;
    }
    Ok(EqState {
        switch: *payload.first().ok_or(DecodeError::Malformed)?,
        kind: *payload.get(1).ok_or(DecodeError::Malformed)?,
        bands,
        level: read_u16(payload, 22)?,
    })
}

fn decode_comp(fields: &[(String, FieldValue)]) -> Result<CompState, DecodeError> {
    Ok(CompState {
        switch: u8_field(fields, "switch")?,
        attack: u16_field(fields, "attack")?,
        release: u16_field(fields, "release")?,
        level: u16_field(fields, "level")?,
        ratio: u16_field(fields, "ratio")?,
        threshold: u16_field(fields, "threshold")?,
    })
}

fn decode_dist(fields: &[(String, FieldValue)]) -> Result<DistState, DecodeError> {
    Ok(DistState {
        switch: u8_field(fields, "switch")?,
        level: u16_field(fields, "level")?,
        gain: u16_field(fields, "gain")?,
        tone: u16_field(fields, "tone")?,
        mix: u16_field(fields, "mix")?,
    })
}

fn decode_octave(fields: &[(String, FieldValue)]) -> Result<OctaveState, DecodeError> {
    Ok(OctaveState {
        switch: u8_field(fields, "switch")?,
        dry: u16_field(fields, "dry")?,
        wet: u16_field(fields, "wet")?,
    })
}

fn decode_fx(payload: &[u8]) -> Result<FxState, DecodeError> {
    let switch = *payload.first().ok_or(DecodeError::Malformed)?;
    let kind = *payload.get(1).ok_or(DecodeError::Malformed)?;
    let mut slots = [0u16; 4];
    for (index, slot) in slots.iter_mut().enumerate() {
        *slot = read_u16(payload, 2 + index * 2)?;
    }
    // The four wire slots change meaning with the FX type. Type 0 is from the
    // hardware proof; 1, 2 and 3 are inferred from the decompiled app.
    let fx = match kind {
        0 => FxState {
            switch,
            kind,
            pre_delay: slots[0],
            level: slots[1],
            depth: slots[2],
            rate: slots[3],
            range: 0,
            mix: 0,
        },
        1 | 2 => FxState {
            switch,
            kind,
            pre_delay: 0,
            level: 0,
            depth: slots[0],
            rate: slots[1],
            range: 0,
            mix: 0,
        },
        3 => FxState {
            switch,
            kind,
            pre_delay: 0,
            level: 0,
            range: slots[0],
            rate: slots[1],
            depth: slots[2],
            mix: slots[3],
        },
        _ => return Err(DecodeError::Malformed),
    };
    Ok(fx)
}

fn decode_dry(fields: &[(String, FieldValue)]) -> Result<DryState, DecodeError> {
    Ok(DryState {
        switch: u8_field(fields, "switch")?,
        level: u16_field(fields, "level")?,
    })
}

fn decode_delay(fields: &[(String, FieldValue)]) -> Result<DelayState, DecodeError> {
    Ok(DelayState {
        switch: u8_field(fields, "switch")?,
        kind: u8_field(fields, "kind")?,
        time: u16_field(fields, "time")?,
        feedback: u16_field(fields, "feedback")?,
        level: u16_field(fields, "level")?,
    })
}

fn decode_reverb(fields: &[(String, FieldValue)]) -> Result<ReverbState, DecodeError> {
    Ok(ReverbState {
        switch: u8_field(fields, "switch")?,
        kind: u8_field(fields, "kind")?,
        decay: u16_field(fields, "decay")?,
        pre_delay: u16_field(fields, "pre_delay")?,
        lp: u16_field(fields, "lp")?,
        hp: u16_field(fields, "hp")?,
        level: u16_field(fields, "level")?,
    })
}

fn decode_voice_reverb(fields: &[(String, FieldValue)]) -> Result<VoiceReverbState, DecodeError> {
    Ok(VoiceReverbState {
        switch: u8_field(fields, "switch")?,
        kind: u8_field(fields, "kind")?,
        level: u16_field(fields, "level")?,
    })
}

fn decode_clone_eq(payload: &[u8]) -> Result<CloneEqState, DecodeError> {
    let mut freqs = [0u16; 20];
    for (index, freq) in freqs.iter_mut().enumerate() {
        *freq = read_u16(payload, 2 + index * 2)?;
    }
    let mut gains = [0u16; 20];
    for (index, gain) in gains.iter_mut().enumerate() {
        *gain = read_u16(payload, 42 + index * 2)?;
    }
    Ok(CloneEqState {
        switch: *payload.first().ok_or(DecodeError::Malformed)?,
        kind: *payload.get(1).ok_or(DecodeError::Malformed)?,
        freqs,
        gains,
    })
}

fn decode_lamp(payload: &[u8]) -> Result<LampState, DecodeError> {
    let bytes = payload.get(..4).ok_or(DecodeError::Malformed)?;
    Ok(LampState {
        mode: bytes[0],
        red: bytes[1],
        green: bytes[2],
        blue: bytes[3],
    })
}

fn decode_tools(payload: &[u8]) -> Result<ToolsState, DecodeError> {
    let bytes = payload.get(..8).ok_or(DecodeError::Malformed)?;
    Ok(ToolsState {
        drum_follow: bytes[0],
        drum_switch: bytes[1],
        drum_style: bytes[2],
        bpm: bytes[3],
        loop_volume: bytes[4],
        drum_volume: bytes[5],
        // byte 6 is reserved
        ft_status: bytes[7],
    })
}

fn decode_sound_console(payload: &[u8]) -> Result<Vec<Event>, DecodeError> {
    let head = payload.get(..4).ok_or(DecodeError::Malformed)?;
    let channels = match payload.len() {
        4 => None,
        18 => {
            let channel =
                |offset: usize| u16::from_be_bytes([payload[offset], payload[offset + 1]]);
            Some(MixerChannels {
                line_out: channel(4),
                line_in: channel(6),
                otg: channel(8),
                mic: channel(10),
                hp: channel(12),
                bt: channel(14),
                gt: channel(16),
            })
        }
        _ => return Err(DecodeError::Malformed),
    };
    Ok(vec![Event::SoundConsole(SoundConsoleState {
        switch: head[0],
        kind: head[1],
        gt_in: u16::from_be_bytes([head[2], head[3]]),
        channels,
    })])
}

impl CommandMap for Nexg2CommandMap {
    fn spec(&self, id: CommandId) -> Option<&CommandSpec> {
        self.specs.get(&id)
    }

    fn encode(&self, cmd: &Command) -> Result<Vec<Frame>, EncodeError> {
        self.encode_command(cmd)
    }

    fn decode(&self, id: CommandId, frame: &RawFrame) -> Result<Vec<Event>, DecodeError> {
        self.decode_frame(id, frame)
    }

    fn correlate(&self, expect: &ResponseMatcher, frame: &RawFrame) -> Correlation {
        match expect {
            ResponseMatcher::Opcode(opcode) if frame.opcode == *opcode => Correlation::Match,
            ResponseMatcher::Opcode(_) => Correlation::Unknown,
            ResponseMatcher::Echo { .. }
            | ResponseMatcher::ResponseKey(_)
            | ResponseMatcher::SingleInFlight => Correlation::Unknown,
        }
    }

    fn matcher_for(&self, id: CommandId) -> Option<ResponseMatcher> {
        self.specs.get(&id).and_then(|spec| {
            (spec.response_opcode != 0).then_some(ResponseMatcher::Opcode(spec.response_opcode))
        })
    }
}

fn write_param(
    payload: &mut [u8],
    spec: &CommandSpec,
    name: &str,
    value: &[u8],
) -> Result<(), EncodeError> {
    let slot = spec
        .request_layout
        .params
        .iter()
        .find(|slot| slot.name == name)
        .ok_or(EncodeError::ParamsMismatch)?;
    if value.len() != slot.len || slot.offset + slot.len > payload.len() {
        return Err(EncodeError::ParamsMismatch);
    }
    payload[slot.offset..slot.offset + slot.len].copy_from_slice(value);
    Ok(())
}

fn write_channels(
    payload: &mut [u8],
    spec: &CommandSpec,
    channels: &MixerChannels,
) -> Result<(), EncodeError> {
    for (name, value) in [
        ("line_out", channels.line_out),
        ("line_in", channels.line_in),
        ("otg", channels.otg),
        ("mic", channels.mic),
        ("hp", channels.hp),
        ("bt", channels.bt),
        ("gt", channels.gt),
    ] {
        write_param(payload, spec, name, &value.to_be_bytes())?;
    }
    Ok(())
}

fn encode_name(name: &str) -> Result<[u8; 16], EncodeError> {
    let bytes = name.as_bytes();
    if bytes.len() > 16 || !bytes.iter().all(|byte| (0x20..=0x7E).contains(byte)) {
        return Err(EncodeError::ParamsMismatch);
    }
    let mut out = [0u8; 16];
    out[..bytes.len()].copy_from_slice(bytes);
    Ok(out)
}

fn decode_fields(
    response: &ResponseSpec,
    payload: &[u8],
) -> Result<Vec<(String, FieldValue)>, DecodeError> {
    let ResponseSpec::Fields { fields } = response else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for field in fields {
        let end = field.offset + field.len;
        let slice = payload
            .get(field.offset..end)
            .ok_or(DecodeError::Malformed)?;
        let value = match field.encoding {
            FieldEncoding::U8 => FieldValue::U8(*slice.first().ok_or(DecodeError::Malformed)?),
            FieldEncoding::U16Be => {
                let bytes: [u8; 2] = slice.try_into().map_err(|_| DecodeError::Malformed)?;
                FieldValue::U16(u16::from_be_bytes(bytes))
            }
            FieldEncoding::Utf8 => {
                let text = String::from_utf8_lossy(slice);
                FieldValue::Text(text.trim_end_matches('\0').trim().to_string())
            }
            FieldEncoding::Hex => FieldValue::Bytes(slice.to_vec()),
        };
        out.push((field.name.clone(), value));
    }
    Ok(out)
}

fn field<'a>(
    fields: &'a [(String, FieldValue)],
    name: &str,
) -> Result<&'a FieldValue, DecodeError> {
    fields
        .iter()
        .find(|(field, _)| field == name)
        .map(|(_, value)| value)
        .ok_or(DecodeError::Malformed)
}

fn u8_field(fields: &[(String, FieldValue)], name: &str) -> Result<u8, DecodeError> {
    match field(fields, name)? {
        FieldValue::U8(value) => Ok(*value),
        _ => Err(DecodeError::Malformed),
    }
}

fn u16_field(fields: &[(String, FieldValue)], name: &str) -> Result<u16, DecodeError> {
    match field(fields, name)? {
        FieldValue::U16(value) => Ok(*value),
        _ => Err(DecodeError::Malformed),
    }
}

fn text_field(fields: &[(String, FieldValue)], name: &str) -> Result<String, DecodeError> {
    match field(fields, name)? {
        FieldValue::Text(value) => Ok(value.clone()),
        _ => Err(DecodeError::Malformed),
    }
}

fn hex_field(fields: &[(String, FieldValue)], name: &str) -> Result<String, DecodeError> {
    match field(fields, name)? {
        FieldValue::Bytes(bytes) => Ok(hex::encode_upper(bytes)),
        _ => Err(DecodeError::Malformed),
    }
}
