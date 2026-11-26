use crate::error::ServiceError;
use enya_core::{CommandId, CommandParams};

pub(crate) fn command_for(
    path: &str,
    bank: Option<u8>,
    preset: Option<u8>,
) -> Result<(CommandId, CommandParams), ServiceError> {
    Ok(match path {
        "device.version" => (CommandId::GetVersion, CommandParams::None),
        "device.active_state" => (CommandId::GetActiveState, CommandParams::None),
        "device.identity" => (CommandId::GetDeviceId, CommandParams::None),
        "settings.global" => (CommandId::GetGlobalSettings, CommandParams::None),
        "mixer.console" => (CommandId::GetSoundConsole, CommandParams::None),
        "preset.tone_set" => (CommandId::GetToneSet, CommandParams::None),
        "device.reset_status" => (CommandId::GetResetStatus, CommandParams::None),
        "device.wireless_pair" => (CommandId::GetWirelessPair, CommandParams::None),
        "preset.tone_name" => (
            CommandId::GetToneName,
            CommandParams::ToneName {
                bank: bank.ok_or(ServiceError::MissingArgument("--bank"))?,
                preset: preset.ok_or(ServiceError::MissingArgument("--preset"))?,
            },
        ),
        other => return Err(ServiceError::UnknownPath(other.into())),
    })
}
