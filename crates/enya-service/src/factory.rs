use enya_core::{ToneSetState, ToneState};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

const FORMAT_VERSION: u32 = 1;
const PRESET_COUNT: usize = 20;
const BANK_COUNT: u8 = 4;
const SLOT_COUNT: u8 = 5;
const NAME_MAX_BYTES: usize = 16;
// NEXG SE firmware clamps 0x0016 dry.level to 100 (max table at 0x60011838).
const NEXG_SE_DRY_LEVEL_MAX: u16 = 100;

// 0x0032 replaces unsupported name characters with spaces. `&` in catalog
// slot 2:0 is the only such character in the captured 20 presets.
fn device_safe_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                ' '
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactoryPresetDevice {
    pub model: String,
    pub firmware: String,
    pub boot: String,
    pub app: String,
    pub captured_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactoryPresetSummary {
    pub bank: u8,
    pub preset: u8,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactoryPresetsInfo {
    pub device: FactoryPresetDevice,
    pub presets: Vec<FactoryPresetSummary>,
    pub writes_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactoryRestoreResult {
    pub bank: u8,
    pub preset: u8,
    pub name: String,
    pub tone: ToneState,
    pub tone_set: ToneSetState,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FactoryPreset {
    pub bank: u8,
    pub preset: u8,
    pub name: String,
    pub tone: ToneState,
}

impl FactoryPreset {
    /// The catalog keeps the captured factory value; the device clamps
    /// `dry.level` to 100 on write, so restore uses the clamped tone.
    pub fn restore_tone(&self) -> ToneState {
        let mut tone = self.tone;
        if let Some(dry) = tone.dry.as_mut() {
            dry.level = dry.level.min(NEXG_SE_DRY_LEVEL_MAX);
        }
        tone
    }

    /// The catalog keeps the captured name; 0x0032 replaces characters the
    /// firmware does not accept, so restore uses the sanitized name.
    pub fn restore_name(&self) -> String {
        device_safe_name(&self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactoryCatalog {
    device: FactoryPresetDevice,
    presets: Vec<FactoryPreset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FactoryCatalogError {
    #[error("invalid factory catalog json: {0}")]
    Json(String),
    #[error("unsupported factory catalog format_version {0}")]
    FormatVersion(u32),
    #[error("factory catalog has {0} presets, expected 20")]
    PresetCount(usize),
    #[error("factory catalog slot ({bank}, {preset}) is outside bank 0..=3 / preset 0..=4")]
    SlotOutOfRange { bank: u8, preset: u8 },
    #[error("factory catalog slot ({bank}, {preset}) appears more than once")]
    DuplicateSlot { bank: u8, preset: u8 },
    #[error("factory catalog slot ({bank}, {preset}) has an invalid name: {reason}")]
    InvalidName {
        bank: u8,
        preset: u8,
        reason: &'static str,
    },
    #[error("factory catalog slot ({bank}, {preset}) has an invalid tone: {reason}")]
    InvalidTone {
        bank: u8,
        preset: u8,
        reason: String,
    },
    #[error("factory catalog tone is invalid: {0}")]
    Tone(String),
}

impl FactoryCatalog {
    pub fn embedded() -> Result<Self, FactoryCatalogError> {
        Self::parse(include_str!(
            "../../../docs/protocols/nexg2/factory-presets.json"
        ))
    }

    pub fn parse(text: &str) -> Result<Self, FactoryCatalogError> {
        let file: CatalogFile = serde_json::from_str(text)
            .map_err(|error| FactoryCatalogError::Json(error.to_string()))?;
        if file.format_version != FORMAT_VERSION {
            return Err(FactoryCatalogError::FormatVersion(file.format_version));
        }
        if file.presets.len() != PRESET_COUNT {
            return Err(FactoryCatalogError::PresetCount(file.presets.len()));
        }
        let mut slots = BTreeSet::new();
        for preset in &file.presets {
            validate_slot(preset.bank, preset.preset)?;
            if !slots.insert((preset.bank, preset.preset)) {
                return Err(FactoryCatalogError::DuplicateSlot {
                    bank: preset.bank,
                    preset: preset.preset,
                });
            }
            validate_name(preset.bank, preset.preset, &preset.name)?;
            validate_restore_name(preset.bank, preset.preset, &preset.name)?;
            validate_factory_tone(&preset.tone)
                .map_err(|error| error.at(preset.bank, preset.preset))?;
        }
        let mut presets = file.presets;
        presets.sort_by_key(|preset| (preset.bank, preset.preset));
        Ok(Self {
            device: FactoryPresetDevice {
                model: file.device.model,
                firmware: file.device.firmware,
                boot: file.device.boot,
                app: file.device.app,
                captured_at: file.captured_at,
            },
            presets,
        })
    }

    pub fn device(&self) -> &FactoryPresetDevice {
        &self.device
    }

    pub fn presets(&self) -> &[FactoryPreset] {
        &self.presets
    }

    pub fn preset(&self, bank: u8, preset: u8) -> Option<&FactoryPreset> {
        self.presets
            .iter()
            .find(|entry| entry.bank == bank && entry.preset == preset)
    }

    pub fn summaries(&self) -> Vec<FactoryPresetSummary> {
        self.presets
            .iter()
            .map(|preset| FactoryPresetSummary {
                bank: preset.bank,
                preset: preset.preset,
                name: preset.name.clone(),
            })
            .collect()
    }
}

#[derive(Deserialize)]
struct CatalogFile {
    format_version: u32,
    captured_at: String,
    device: DeviceFields,
    presets: Vec<FactoryPreset>,
}

#[derive(Deserialize)]
struct DeviceFields {
    model: String,
    firmware: String,
    boot: String,
    app: String,
    #[serde(rename = "device_id")]
    _device_id: String,
}

impl FactoryCatalogError {
    fn at(self, bank: u8, preset: u8) -> Self {
        match self {
            Self::Tone(reason) => Self::InvalidTone {
                bank,
                preset,
                reason,
            },
            other => other,
        }
    }
}

fn validate_slot(bank: u8, preset: u8) -> Result<(), FactoryCatalogError> {
    if bank >= BANK_COUNT || preset >= SLOT_COUNT {
        return Err(FactoryCatalogError::SlotOutOfRange { bank, preset });
    }
    Ok(())
}

fn validate_name(bank: u8, preset: u8, name: &str) -> Result<(), FactoryCatalogError> {
    let bytes = name.as_bytes();
    let reason = if bytes.is_empty() {
        Some("name is empty")
    } else if bytes.len() > NAME_MAX_BYTES {
        Some("name is longer than 16 bytes")
    } else if !bytes.iter().all(|byte| (0x20..=0x7e).contains(byte)) {
        Some("name is not printable ASCII")
    } else if name.starts_with(' ') || name.ends_with(' ') {
        Some("name has a leading or trailing space")
    } else {
        None
    };
    match reason {
        Some(reason) => Err(FactoryCatalogError::InvalidName {
            bank,
            preset,
            reason,
        }),
        None => Ok(()),
    }
}

pub(crate) fn validate_restore_name(
    bank: u8,
    preset: u8,
    name: &str,
) -> Result<(), FactoryCatalogError> {
    let safe = device_safe_name(name);
    let reason = if safe.is_empty() {
        Some("normalized name is empty")
    } else if safe.starts_with(' ') || safe.ends_with(' ') {
        Some("normalized name has a leading or trailing space")
    } else {
        None
    };
    match reason {
        Some(reason) => Err(FactoryCatalogError::InvalidName {
            bank,
            preset,
            reason,
        }),
        None => Ok(()),
    }
}

pub(crate) fn validate_factory_tone(tone: &ToneState) -> Result<(), FactoryCatalogError> {
    let guitar_eq = block(tone.guitar_eq.as_ref(), "guitar_eq")?;
    let voice_eq = block(tone.voice_eq.as_ref(), "voice_eq")?;
    let bt_eq = block(tone.bt_eq.as_ref(), "bt_eq")?;
    let voice_reverb = block(tone.voice_reverb.as_ref(), "voice_reverb")?;
    let comp = block(tone.comp.as_ref(), "comp")?;
    let dist = block(tone.dist.as_ref(), "dist")?;
    let octave = block(tone.octave.as_ref(), "octave")?;
    let fx = block(tone.fx.as_ref(), "fx")?;
    let dry = block(tone.dry.as_ref(), "dry")?;
    let delay = block(tone.delay.as_ref(), "delay")?;
    let reverb = block(tone.reverb.as_ref(), "reverb")?;

    check_switch("guitar_eq.switch", guitar_eq.switch)?;
    check_switch("voice_eq.switch", voice_eq.switch)?;
    check_switch("bt_eq.switch", bt_eq.switch)?;
    check_switch("voice_reverb.switch", voice_reverb.switch)?;
    check_switch("comp.switch", comp.switch)?;
    check_switch("dist.switch", dist.switch)?;
    check_switch("octave.switch", octave.switch)?;
    check_switch("fx.switch", fx.switch)?;
    check_switch("dry.switch", dry.switch)?;
    check_switch("delay.switch", delay.switch)?;
    check_switch("reverb.switch", reverb.switch)?;

    check_read_only_type("guitar_eq.type", guitar_eq.kind)?;
    check_read_only_type("voice_eq.type", voice_eq.kind)?;
    check_read_only_type("bt_eq.type", bt_eq.kind)?;
    check_read_only_type("voice_reverb.type", voice_reverb.kind)?;

    check_enum("fx.type", fx.kind, 3)?;
    check_enum("delay.type", delay.kind, 1)?;
    check_enum("reverb.type", reverb.kind, 1)?;

    // These are exactly the FX fields block_params does not write for each
    // type, so anything but the device default cannot be preserved by restore.
    match fx.kind {
        0 => {
            check_default("fx.range", fx.range)?;
            check_default("fx.mix", fx.mix)?;
        }
        1 | 2 => {
            check_default("fx.pre_delay", fx.pre_delay)?;
            check_default("fx.level", fx.level)?;
            check_default("fx.range", fx.range)?;
            check_default("fx.mix", fx.mix)?;
        }
        3 => {
            check_default("fx.pre_delay", fx.pre_delay)?;
            check_default("fx.level", fx.level)?;
        }
        _ => unreachable!("fx.type is checked above"),
    }

    // Every remaining tone value is a u16, which is the full width of its wire
    // field; the typed ToneState enforces those widths. Names are bounded to the
    // 16-byte rename frame in validate_name.
    Ok(())
}

fn block<'a, T>(value: Option<&'a T>, name: &str) -> Result<&'a T, FactoryCatalogError> {
    value.ok_or_else(|| FactoryCatalogError::Tone(format!("missing block {name}")))
}

fn check_switch(name: &str, value: u8) -> Result<(), FactoryCatalogError> {
    if value > 1 {
        return Err(FactoryCatalogError::Tone(format!(
            "{name} must be 0 or 1, got {value}"
        )));
    }
    Ok(())
}

fn check_read_only_type(name: &str, value: u8) -> Result<(), FactoryCatalogError> {
    if value != 0 {
        return Err(FactoryCatalogError::Tone(format!(
            "{name} is read-only and must be 0, got {value}"
        )));
    }
    Ok(())
}

fn check_enum(name: &str, value: u8, max: u8) -> Result<(), FactoryCatalogError> {
    if value > max {
        return Err(FactoryCatalogError::Tone(format!(
            "{name} must be 0..={max}, got {value}"
        )));
    }
    Ok(())
}

fn check_default(name: &str, value: u16) -> Result<(), FactoryCatalogError> {
    if value != 0 {
        return Err(FactoryCatalogError::Tone(format!(
            "{name} is not written for this FX type and must be 0, got {value}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    const CATALOG: &str = include_str!("../../../docs/protocols/nexg2/factory-presets.json");
    const SOURCE: &str =
        include_str!("../../../docs/protocols/nexg2/factory-presets-source-2026-12-03.json");
    const META: &str = include_str!("../../../docs/protocols/nexg2/factory-presets-meta.json");

    #[derive(Deserialize)]
    struct SourceFile {
        presets: Vec<SourcePreset>,
    }

    #[derive(Deserialize)]
    struct SourcePreset {
        bank: u8,
        preset: u8,
        name: String,
        tone: ToneState,
    }

    fn catalog_value() -> Value {
        serde_json::from_str(CATALOG).expect("catalog json")
    }

    fn preset_value(value: &mut Value, bank: u8, preset: u8) -> &mut Value {
        value["presets"]
            .as_array_mut()
            .expect("preset array")
            .iter_mut()
            .find(|entry| {
                entry["bank"].as_u64() == Some(u64::from(bank))
                    && entry["preset"].as_u64() == Some(u64::from(preset))
            })
            .expect("preset exists")
    }

    fn parse_value(value: &Value) -> Result<FactoryCatalog, FactoryCatalogError> {
        FactoryCatalog::parse(&value.to_string())
    }

    fn expect_rejected(value: &Value) {
        assert!(
            parse_value(value).is_err(),
            "catalog unexpectedly parsed: {value}"
        );
    }

    #[test]
    fn embedded_catalog_has_twenty_slots() {
        let catalog = FactoryCatalog::embedded().expect("catalog");
        assert_eq!(catalog.presets().len(), 20);
        assert_eq!(catalog.preset(0, 0).unwrap().name, "Dread");
        assert_eq!(catalog.preset(3, 2).unwrap().name, "Photo");
        assert_eq!(catalog.preset(3, 2).unwrap().tone.dry.unwrap().level, 175);
    }

    #[test]
    fn catalog_matches_source() {
        let source: SourceFile = serde_json::from_str(SOURCE).expect("source json");
        let catalog = FactoryCatalog::embedded().expect("catalog");
        assert_eq!(source.presets.len(), 20);
        for entry in source.presets {
            let preset = catalog
                .preset(entry.bank, entry.preset)
                .expect("catalog slot");
            assert_eq!(preset.bank, entry.bank);
            assert_eq!(preset.preset, entry.preset);
            assert_eq!(preset.name, entry.name);
            assert_eq!(preset.tone, entry.tone);
        }
    }

    #[test]
    fn catalog_device_matches_meta() {
        let meta: Value = serde_json::from_str(META).expect("meta json");
        let catalog = FactoryCatalog::embedded().expect("catalog");
        let device = catalog.device();
        assert_eq!(device.model, meta["device"]["model"].as_str().unwrap());
        assert_eq!(
            device.firmware,
            meta["device"]["firmware"].as_str().unwrap()
        );
        assert_eq!(device.boot, meta["device"]["boot"].as_str().unwrap());
        assert_eq!(device.app, meta["device"]["app"].as_str().unwrap());
        assert_eq!(device.captured_at, meta["captured_at"].as_str().unwrap());

        // device_id is not exposed on FactoryPresetDevice; the catalog must still
        // carry it so the provenance check covers the whole captured tuple.
        let value = catalog_value();
        assert_eq!(value["device"]["device_id"], meta["device"]["device_id"]);
    }

    #[test]
    fn parse_sorts_presets_by_slot() {
        let mut value = catalog_value();
        value["presets"]
            .as_array_mut()
            .expect("preset array")
            .reverse();
        let catalog = parse_value(&value).expect("catalog");
        let slots: Vec<_> = catalog
            .presets()
            .iter()
            .map(|preset| (preset.bank, preset.preset))
            .collect();
        assert_eq!(slots.first(), Some(&(0, 0)));
        assert_eq!(slots.last(), Some(&(3, 4)));
        let mut sorted = slots.clone();
        sorted.sort_unstable();
        assert_eq!(slots, sorted);
    }

    #[test]
    fn source_sha256_matches_meta() {
        let meta: Value = serde_json::from_str(META).expect("meta json");
        let digest = Sha256::digest(SOURCE.as_bytes());
        assert_eq!(hex::encode(digest), meta["source_sha256"]);
    }

    #[test]
    fn rejects_switch_two_and_fx_type_four() {
        let mut value = catalog_value();
        preset_value(&mut value, 0, 0)["tone"]["comp"]["switch"] = json!(2);
        expect_rejected(&value);

        let mut value = catalog_value();
        preset_value(&mut value, 0, 0)["tone"]["fx"]["type"] = json!(4);
        expect_rejected(&value);
    }

    #[test]
    fn rejects_non_default_unused_fx_fields() {
        let cases = [
            (0, 0, "range"),
            (0, 0, "mix"),
            (2, 3, "pre_delay"),
            (2, 3, "level"),
            (2, 3, "range"),
            (2, 3, "mix"),
            (3, 2, "pre_delay"),
            (3, 2, "level"),
            (3, 2, "range"),
            (3, 2, "mix"),
            (2, 0, "pre_delay"),
            (2, 0, "level"),
        ];
        for (bank, preset, field) in cases {
            let mut value = catalog_value();
            preset_value(&mut value, bank, preset)["tone"]["fx"][field] = json!(1);
            expect_rejected(&value);
        }
    }

    #[test]
    fn rejects_duplicate_and_out_of_range_slots() {
        let mut value = catalog_value();
        value["presets"][1]["bank"] = json!(0);
        value["presets"][1]["preset"] = json!(0);
        expect_rejected(&value);

        let mut value = catalog_value();
        value["presets"][0]["bank"] = json!(4);
        expect_rejected(&value);

        let mut value = catalog_value();
        value["presets"][0]["preset"] = json!(5);
        expect_rejected(&value);
    }

    #[test]
    fn rejects_bad_names() {
        for name in ["", "12345678901234567", " Dread", "Dread ", "Dre\u{e5}d"] {
            let mut value = catalog_value();
            preset_value(&mut value, 0, 0)["name"] = json!(name);
            expect_rejected(&value);
        }
    }

    #[test]
    fn rejects_bad_delay_and_reverb_enums() {
        let mut value = catalog_value();
        preset_value(&mut value, 0, 0)["tone"]["delay"]["type"] = json!(2);
        expect_rejected(&value);

        let mut value = catalog_value();
        preset_value(&mut value, 0, 0)["tone"]["reverb"]["type"] = json!(2);
        expect_rejected(&value);
    }

    #[test]
    fn restore_tone_normalizes_dry_level_to_device_max() {
        let catalog = FactoryCatalog::embedded().expect("catalog");
        let photo = catalog.preset(3, 2).expect("photo");
        assert_eq!(photo.tone.dry.unwrap().level, 175);
        let mut expected = photo.tone;
        expected.dry.as_mut().unwrap().level = 100;
        assert_eq!(photo.restore_tone(), expected);
    }

    #[test]
    fn restore_name_normalizes_unsupported_characters() {
        let catalog = FactoryCatalog::embedded().expect("catalog");
        let rb = catalog.preset(2, 0).expect("R&B");
        assert_eq!(rb.name, "R&B");
        assert_eq!(rb.restore_name(), "R B");

        let photo = catalog.preset(3, 2).expect("photo");
        assert_eq!(photo.restore_name(), "Photo");
        let up_down = catalog.preset(3, 3).expect("up down");
        assert_eq!(up_down.restore_name(), "Up Down");
    }

    #[test]
    fn rejects_catalog_name_that_normalizes_to_invalid() {
        assert_eq!(device_safe_name("&"), " ");
        assert_eq!(device_safe_name("&Dread"), " Dread");
        assert_eq!(device_safe_name("Dread&"), "Dread ");
        for name in ["&", "&Dread", "Dread&"] {
            let mut value = catalog_value();
            preset_value(&mut value, 2, 0)["name"] = json!(name);
            let error = parse_value(&value).expect_err("normalized name must be rejected");
            assert!(
                matches!(error, FactoryCatalogError::InvalidName { .. }),
                "{name}: {error:?}"
            );
        }
    }

    #[test]
    fn accepts_dry_level_175() {
        let catalog = FactoryCatalog::embedded().expect("catalog");
        let photo = catalog.preset(3, 2).expect("photo");
        validate_factory_tone(&photo.tone).expect("photo tone");

        let mut value = catalog_value();
        preset_value(&mut value, 0, 0)["tone"]["dry"]["level"] = json!(175);
        let catalog = parse_value(&value).expect("dry level 175 parses");
        assert_eq!(catalog.preset(0, 0).unwrap().tone.dry.unwrap().level, 175);
    }
}
