use crate::model::{DeviceState, Event};

impl DeviceState {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::VersionInfo(info) => self.version = Some(info.clone()),
            Event::ActiveState(active) => self.active_state = Some(*active),
            Event::DeviceIdentity(identity) => self.identity = Some(identity.clone()),
            Event::GlobalSettings(settings) => {
                self.battery = Some(settings.battery);
                self.global = Some(settings.clone());
            }
            Event::SoundConsole(console) => self.sound_console = Some(console.clone()),
            Event::ToneSet(set) => self.tone_set = Some(set.clone()),
            Event::ToneName(name) => self.tone_name = Some(name.clone()),
            Event::Raw { .. } => {}
        }
    }
}
