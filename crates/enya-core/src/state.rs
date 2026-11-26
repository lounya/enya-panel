use crate::model::{DeviceState, Event};

impl DeviceState {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::VersionInfo(info) => self.version = Some(info.clone()),
            Event::ActiveState(active) => self.active_state = Some(*active),
            Event::DeviceIdentity(identity) => self.identity = Some(identity.clone()),
            Event::GlobalSettings(settings) => self.global = Some(settings.clone()),
            Event::SoundConsole(console) => self.mixer = Some(*console),
            Event::ToneSet(set) => self.tone_set = Some(set.clone()),
            Event::ToneName(_) => {}
            Event::ResetStatus(status) => self.reset_status = Some(*status),
            Event::WirelessPair(pair) => self.wireless = Some(*pair),
            Event::Raw { .. } => {}
        }
    }
}
