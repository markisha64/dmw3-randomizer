use anyhow::anyhow;
use anyhow::Context;
use async_std::fs;
use async_std::fs::File;
use async_std::io::WriteExt;
use async_std::stream::StreamExt;
use binrw::{BinRead, BinReaderExt, BinWrite};
use boolinator::Boolinator;
use dmw3_consts::BITS_SUBTRACTS;
use dmw3_consts::SCREEN_NAME_MAPPING;
use dmw3_model::Header;
use dmw3_pack::Packed;
use dmw3_structs::BoosterData;
use dmw3_structs::CardPricing;
use dmw3_structs::CardShopData;
use dmw3_structs::ComplexScriptConditionStep;
use dmw3_structs::EnvironmentalOverride;
use dmw3_structs::InnData;
use dmw3_structs::MaskObject;
use dmw3_structs::PartyExpBits;
use dmw3_structs::QuestRange;
use dmw3_structs::ScreenNameMapping;
use dmw3_structs::ScriptConditionStep;
use dmw3_structs::ScriptConditionType;
use dmw3_structs::StageEncounter;
use dmw3_structs::StageEncounterArea;
use dmw3_structs::StageEncounters;
use dmw3_structs::StageOverride;
use serde::Deserialize;
use serde::Deserializer;
use serde::Serialize;
use std::collections::HashMap;
use std::collections::HashSet;
use std::io::{Cursor, Seek, Write};
use std::path::PathBuf;

use crate::lang::Language;
use crate::mkpsxiso;
use crate::mkpsxiso::get_lba;
use crate::mkpsxiso::xml_file;
use crate::mkpsxiso::Entry;
use crate::mkpsxiso::IsoProject;

use dmw3_structs::{
    DigivolutionConditions, DigivolutionData, EncounterData, EnemyStats, EntityData, EntityLogic,
    Environmental, ItemShopData, MapColor, MoveData, PartyData, Pointer, Shop, StageLoadData,
};

#[derive(Debug, Serialize)]
pub struct Object<T> {
    #[serde(skip)]
    pub original: T,
    pub modified: T,
    pub index: usize,
}

impl<'de, T> Deserialize<'de> for Object<T>
where
    T: Deserialize<'de> + Clone,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Helper<T> {
            modified: T,
            index: usize,
        }

        let helper = Helper::<T>::deserialize(deserializer)?;
        Ok(Object {
            original: helper.modified.clone(),
            modified: helper.modified,
            index: helper.index,
        })
    }
}

pub struct TextFile {
    pub file: Packed,
    pub _file_name: String,
}

pub struct TextFileGroup {
    pub files: HashMap<Language, TextFile>,
    pub mapped_items: HashMap<u16, u16>,
    pub mapped_bits: HashMap<u16, u16>,
    pub overwritten: HashSet<u32>,
}

impl Default for TextFileGroup {
    fn default() -> Self {
        TextFileGroup {
            files: HashMap::new(),
            mapped_items: HashMap::new(),
            mapped_bits: HashMap::new(),
            overwritten: HashSet::new(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct MusicSet {
    // li indices
    pub bank_sets: Vec<usize>,
    pub bank: u16,
    pub music: u16,
    // music write instruction
    pub music_index: usize,
}

pub const AUCTION_ITEMS_SETS: [u16; 16] = [
    0x8b19, 0x8b1f, 0x8b1a, 0x8b20, 0x8489, 0x8495, 0x847c, 0x8462, 0x8ade, 0x8ae8, 0x8af4, 0x8af3,
    0x8b01, 0x8b0d, 0x8b02, 0x8b0f,
];

#[derive(Clone, Copy, Serialize, Deserialize, Debug)]
pub struct AuctionSet {
    pub item: ScriptConditionStep,
    pub index: usize,
}

#[derive(Debug, Serialize)]
pub struct ObjectArray<T> {
    #[serde(skip)]
    pub original: Vec<T>,
    pub modified: Vec<T>,
    pub index: usize,
}

impl<'de, T> Deserialize<'de> for ObjectArray<T>
where
    T: Deserialize<'de> + Clone,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Helper<T> {
            modified: Vec<T>,
            index: usize,
        }

        let helper = Helper::<T>::deserialize(deserializer)?;
        Ok(ObjectArray {
            original: helper.modified.clone(),
            modified: helper.modified,
            index: helper.index,
        })
    }
}

impl<T> Default for ObjectArray<T> {
    fn default() -> Self {
        ObjectArray {
            original: Vec::new(),
            modified: Vec::new(),
            index: 0,
        }
    }
}

pub trait WriteObjects {
    fn write_buf(&self, source_buf: &mut Vec<u8>) -> anyhow::Result<()>;
}

impl<T: BinWrite> WriteObjects for Object<T>
where
    for<'a> <T as BinWrite>::Args<'a>: Default,
{
    fn write_buf(&self, write_buf: &mut Vec<u8>) -> anyhow::Result<()> {
        let mut cursor = std::io::Cursor::new(write_buf);
        cursor.seek(std::io::SeekFrom::Start(self.index as u64))?;
        self.modified.write_le(&mut cursor)?;
        Ok(())
    }
}

impl<T: BinWrite + 'static> WriteObjects for ObjectArray<T>
where
    for<'a> <T as BinWrite>::Args<'a>: Default + Clone,
{
    fn write_buf(&self, write_buf: &mut Vec<u8>) -> anyhow::Result<()> {
        let mut cursor = std::io::Cursor::new(write_buf);
        cursor.seek(std::io::SeekFrom::Start(self.index as u64))?;
        self.modified.write_le(&mut cursor)?;
        Ok(())
    }
}

impl WriteObjects for ObjectArray<MusicSet> {
    fn write_buf(&self, write_buf: &mut Vec<u8>) -> anyhow::Result<()> {
        let mut cursor = std::io::Cursor::new(write_buf);

        for set in &self.modified {
            for idx in &set.bank_sets {
                cursor.seek(std::io::SeekFrom::Start(*idx as u64))?;
                set.bank.write_le(&mut cursor)?;
            }

            // - 4 bytes (li)
            cursor.seek(std::io::SeekFrom::Start((set.music_index - 4) as u64))?;
            set.music.write_le(&mut cursor)?;
        }
        Ok(())
    }
}

impl WriteObjects for ObjectArray<AuctionSet> {
    fn write_buf(&self, write_buf: &mut Vec<u8>) -> anyhow::Result<()> {
        let mut cursor = std::io::Cursor::new(write_buf);
        for set in &self.modified {
            let raw: u32 = set.item.into();
            let bytes = raw.to_le_bytes();
            let buf = [bytes[0], bytes[1], 0x04, 0x34];
            cursor.seek(std::io::SeekFrom::Start(set.index as u64))?;
            cursor.write_all(&buf)?;
        }
        Ok(())
    }
}

impl WriteObjects for StageOverridesObject {
    fn write_buf(&self, buf: &mut Vec<u8>) -> anyhow::Result<()> {
        for stage_override in &self.stage_overrides {
            stage_override.write_buf(buf)?;
        }

        for environmental_overrides in &self.environmental_overrides {
            for environmental_override in environmental_overrides {
                environmental_override.write_buf(buf)?;
            }
        }

        Ok(())
    }
}

pub struct Bufs {
    pub stats_buf: Vec<u8>,
    pub main_buf: Vec<u8>,
    pub shops_buf: Vec<u8>,
    pub card_shops_buf: Vec<u8>,
    pub exp_buf: Vec<u8>,
    pub pack_select_buf: Vec<u8>,
    pub map_buf: Vec<u8>,
}

impl Default for Bufs {
    fn default() -> Self {
        Bufs {
            stats_buf: Vec::new(),
            main_buf: Vec::new(),
            shops_buf: Vec::new(),
            card_shops_buf: Vec::new(),
            exp_buf: Vec::new(),
            pack_select_buf: Vec::new(),
            map_buf: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct StageEncountersObject {
    pub stage_encounters_object: Object<StageEncounters>,
    pub stage_encounter_areas: Vec<Option<Object<StageEncounterArea>>>,
    pub stage_encounters: Vec<Option<ObjectArray<StageEncounter>>>,
}

#[derive(Serialize, Deserialize)]
pub struct StageOverridesObject {
    pub stage_overrides: Vec<Object<StageOverride>>,
    pub environmental_overrides: Vec<Vec<Object<EnvironmentalOverride>>>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct MapEntities {
    #[serde(skip)]
    pub entities: ObjectArray<EntityData>,
    #[serde(skip)]
    pub entity_logics: ObjectArray<EntityLogic>,
    #[serde(skip)]
    pub scripts_conditions: ObjectArray<ScriptConditionStep>,
    #[serde(skip)]
    pub entity_conditions: ObjectArray<ScriptConditionStep>,

    // anoying indices since we aren't writing things above
    pub entities_idx: usize,
    pub entity_logics_idx: usize,
    pub scripts_conditions_idx: usize,
    pub entity_conditions_idx: usize,

    // mapped
    pub mapped: Vec<MappedEntity>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct MappedEntityLogic {
    pub conditions: Vec<ScriptConditionStep>,
    pub scripts: Vec<ScriptConditionStep>,
    pub conversation: usize,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct MappedEntity {
    pub data: EntityData,
    pub conditions: Vec<ScriptConditionStep>,
    pub logics: Vec<MappedEntityLogic>,
}

#[derive(Serialize, Deserialize)]
pub struct MapObject {
    pub file_name: String,
    #[serde(skip)]
    pub buf: Vec<u8>,
    pub mask_objects: Option<ObjectArray<MaskObject>>,
    pub environmentals: Option<ObjectArray<Environmental>>,
    pub map_color: Option<Object<MapColor>>,
    pub background_file_index: Object<u16>,
    pub entities: Option<MapEntities>,
    pub talk_file: u16,
    pub stage_encounters: Vec<StageEncountersObject>,
    pub stage_id: u16,
    pub music: ObjectArray<MusicSet>,
    pub stage_overrides: Option<StageOverridesObject>,
}

pub struct ModelObject {
    pub packed: dmw3_pack::Packed,
    pub file_name: String,
    pub header: Header,
}

#[derive(Serialize, Deserialize)]
pub struct Objects {
    #[serde(skip)]
    pub bufs: Bufs,
    #[serde(skip)]
    pub executable: Executable,
    #[serde(skip)]
    pub iso_project: IsoProject,
    #[serde(skip)]
    pub stage: Pointer,

    #[serde(skip)]
    pub cargo_tower_text: HashMap<Language, Vec<Packed>>,

    // hard coded data
    #[serde(skip)]
    pub file_map: Vec<mkpsxiso::File>,
    #[serde(skip)]
    pub sector_offsets: ObjectArray<u32>,
    #[serde(skip)]
    pub file_sizes: ObjectArray<u16>,

    pub parties: ObjectArray<u8>,
    pub pack_previews: ObjectArray<u32>,

    pub quest_ranges: ObjectArray<QuestRange>,
    pub charisma_reqs: ObjectArray<u32>,
    pub complex_steps: ObjectArray<ComplexScriptConditionStep>,

    pub enemy_stats: ObjectArray<EnemyStats>,
    pub encounters: ObjectArray<EncounterData>,
    pub enemy_parties: ObjectArray<PartyData>,
    pub party_exp_bits: ObjectArray<PartyExpBits>,
    pub rookie_data: ObjectArray<DigivolutionData>,
    pub digivolution_data: ObjectArray<DigivolutionData>,

    pub shops: ObjectArray<Shop>,
    pub shop_items: ObjectArray<u16>,

    pub card_shops: ObjectArray<CardShopData>,
    pub card_shop_items: ObjectArray<u16>,
    pub card_pricing: ObjectArray<CardPricing>,
    pub booster_data: ObjectArray<BoosterData>,
    pub booster_data_items: ObjectArray<u32>,
    pub starting_folder: ObjectArray<u32>,

    pub item_shop_data: ObjectArray<ItemShopData>,
    pub inn_data: ObjectArray<InnData>,
    pub move_data: ObjectArray<MoveData>,
    pub dv_cond: ObjectArray<DigivolutionConditions>,
    pub map_objects: Vec<MapObject>,
    #[serde(skip)]
    pub model_objects: Vec<ModelObject>,
    #[serde(skip)]
    pub stage_model_objects: Vec<ModelObject>,

    pub screen_name_mapping: Vec<ScreenNameMapping>,

    #[serde(skip)]
    pub text_files: HashMap<String, TextFileGroup>,
    #[serde(skip)]
    pub items: TextFileGroup,

    pub auction_items: ObjectArray<AuctionSet>,

    pub bits_checks: ObjectArray<u32>,
    pub bits_adds: ObjectArray<u32>,
    pub bits_subtracts: ObjectArray<u32>,
}

pub enum Executable {
    PAL,
    USA,
    JAP,
}

impl Default for Executable {
    fn default() -> Self {
        Executable::USA
    }
}

impl Executable {
    pub fn to_model_path(&self) -> &'static str {
        match self {
            Executable::USA => "AAA/DAT/MODEL",
            _ => "AAA/DAT/FIGHT/MODEL",
        }
    }

    pub fn to_stage_model_path(&self) -> &'static str {
        match self {
            Executable::USA => "AAA/DAT/EFFECT",
            _ => "AAA/DAT/FIGHT/EFFECT",
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Executable::PAL => "SLES_039.36",
            Executable::USA => "SLUS_014.36",
            Executable::JAP => "SLPS_034.46",
        }
    }

    fn from_str(string: &str) -> Option<Executable> {
        match string {
            "SLES_039.36" => Some(Executable::PAL),
            "SLUS_014.36" => Some(Executable::USA),
            "SLPS_034.46" => Some(Executable::JAP),
            _ => None,
        }
    }

    pub fn languages(&self) -> &[Language] {
        match self {
            Executable::PAL => &[
                Language::English,
                Language::French,
                Language::Italian,
                Language::German,
                Language::Spanish,
                Language::Japanese,
            ],
            Executable::USA => &[Language::US],
            Executable::JAP => &[Language::Japanese],
        }
    }

    fn text_files(&self) -> &[&str] {
        match self {
            Executable::USA => &[
                dmw3_consts::ITEM_NAMES,
                "STALK00.BIN",
                "STALK01.BIN",
                "STALK02.BIN",
                "STALK03.BIN",
                "STALK04.BIN",
                "STALK05.BIN",
                "STALK06.BIN",
                "STALK07.BIN",
            ],
            _ => &[
                dmw3_consts::ITEM_NAMES,
                "STALK00.BIN",
                "STALK01.BIN",
                "STALK02.BIN",
                "STALK03.BIN",
                "STALK04.BIN",
                "STALK05.BIN",
                "STALK06.BIN",
                "STALK07.BIN",
                "STALK08.BIN",
                "STALK09.BIN",
            ],
        }
    }

    fn to_stage_load_data_address(&self) -> Pointer {
        match self {
            Executable::PAL => Pointer { value: 0x8009a5f0 },
            Executable::JAP => Pointer { value: 0x8009a304 },
            Executable::USA => Pointer { value: 0x800998e4 },
        }
    }

    fn to_stage_load_data_length(&self) -> usize {
        match self {
            // should make this also a const some time but yeh 55 is extra post game
            Executable::PAL => dmw3_consts::STAGE_LOAD_DATA_LENGTH + 55,
            Executable::JAP => dmw3_consts::STAGE_LOAD_DATA_LENGTH + 55,
            Executable::USA => dmw3_consts::STAGE_LOAD_DATA_LENGTH,
        }
    }

    fn to_sector_offsets_address(&self) -> Pointer {
        match self {
            Executable::PAL => Pointer { value: 0x80044f6c },
            Executable::USA => Pointer { value: 0x80044b78 },
            Executable::JAP => Pointer { value: 0x80044d98 },
        }
    }

    fn to_sector_offsets_len(&self) -> usize {
        match self {
            Executable::PAL => 2382,
            Executable::USA => 2199,
            Executable::JAP => 2363,
        }
    }

    fn complex_step_signature(&self) -> &[u8; 12] {
        match self {
            Executable::USA => b"\x3a\x00\x00\x00\x10\x00\x01\x10\x01\x02\x10\x02",
            // these two are the same
            _ => b"\x3a\x00\x00\x96\x01\x00\x00\x10\x00\x01\x10\x01",
        }
    }
}

fn read_map_color(
    buf: &Vec<u8>,
    stage: &Pointer,
    initsp_index: usize,
    initp_end_index: usize,
) -> Option<Object<MapColor>> {
    let map_color_offset = buf[initsp_index..initp_end_index].chunks(4).position(|x| {
        x[0] == dmw3_consts::STAGE_COLOR_INSTRUCTION_HALF[0]
            && x[1] == dmw3_consts::STAGE_COLOR_INSTRUCTION_HALF[1]
            && x[2] != dmw3_consts::LI_INSTRUCTION[0]
            && x[3] != dmw3_consts::LI_INSTRUCTION[1]
    })?;

    let map_color_addiu = buf[initsp_index..initsp_index + map_color_offset * 4]
        .windows(4)
        .rev()
        .position(|x| x[3] == dmw3_consts::ADDIU)?;

    let aidx = initsp_index + map_color_offset * 4 - map_color_addiu - 4;
    let addiu_first_half = i16::from_le_bytes([buf[aidx], buf[aidx + 1]]);

    let address = (0x800a0000 + addiu_first_half as i64) as u32;

    let map_color_address = Pointer { value: address };

    let idx = map_color_address.to_index_overlay(stage.value) as usize;

    let mut map_color_reader = Cursor::new(&buf[idx..idx + 4]);
    let color = MapColor::read(&mut map_color_reader).ok()?;

    Some(Object {
        original: color.clone(),
        modified: color.clone(),
        index: idx,
    })
}

fn read_entities(
    buf: &Vec<u8>,
    stage: &Pointer,
    sw: &[u8],
    initsp_index: usize,
    initp_end_index: usize,
) -> Option<MapEntities> {
    let entities_instruction = [
        dmw3_consts::ENTITIES_INSTRUCTION[0],
        dmw3_consts::ENTITIES_INSTRUCTION[1],
        sw[0],
        sw[1],
    ];

    let mut entities_raw: Vec<EntityData> = Vec::new();
    let mut entity_logics_raw = Vec::new();
    let mut scripts_condition_raw = Vec::new();
    let mut entity_conditions_raw = Vec::new();

    let entities_set = buf[initsp_index..initp_end_index]
        .chunks(4)
        .position(|x| x == entities_instruction)?;

    let entities_address =
        Pointer::from_instruction(&buf[initsp_index..initsp_index + entities_set * 4]);

    if !entities_address.is_valid() {
        return None;
    }

    let ent_index = entities_address.to_index_overlay(stage.value) as usize;

    let mut i = 0;
    loop {
        let ptr = Pointer::from(&buf[ent_index + i * 4..ent_index + (i + 1) * 4]);

        if ptr.null() {
            break;
        }

        i += 1;
    }

    let real_pointer = Pointer::from(&buf[ent_index..ent_index + 4]);

    let real_idx = real_pointer.to_index_overlay(stage.value);

    let mut entities_reader =
        Cursor::new(&buf[(real_idx as usize)..(real_idx as usize) + 0x14 * i]);

    let mut min_script_cond: Option<Pointer> = None;

    for _ in 0..i {
        let entity = EntityData::read(&mut entities_reader).ok()?;

        if !entity.conditions.null() {
            let condition_idx = entity.conditions.to_index_overlay(stage.value);

            let mut condition_reader = Cursor::new(&buf[condition_idx as usize..]);

            loop {
                let condition_result = condition_reader.read_le::<ScriptConditionStep>().ok()?;

                entity_conditions_raw.push(condition_result.clone());

                if condition_result.is_last_step() {
                    break;
                }
            }
        }

        if entity.logic.null() {
            entities_raw.push(entity);

            continue;
        }

        let logic_idx = entity.logic.to_index_overlay(stage.value);

        let mut logic_reader = Cursor::new(&buf[logic_idx as usize..]);

        let mut logics = Vec::new();
        loop {
            let logic = match EntityLogic::read(&mut logic_reader) {
                Ok(x) => x,
                Err(_) => break,
            };

            let textbox_idx = logic.text_index;

            logics.push(logic);

            if textbox_idx == 0 {
                break;
            }
        }

        for logic in &logics {
            if !logic.conditions.null() {
                if min_script_cond.is_none() {
                    min_script_cond = Some(logic.conditions);
                }

                if logic.conditions.value < min_script_cond.unwrap().value {
                    min_script_cond = Some(logic.conditions);
                }

                let condition_idx = logic.conditions.to_index_overlay(stage.value);

                let mut condition_reader = Cursor::new(&buf[condition_idx as usize..]);

                loop {
                    let condition = condition_reader.read_le::<ScriptConditionStep>().ok()?;

                    scripts_condition_raw.push(condition.clone());

                    if condition.is_last_step() {
                        break;
                    }
                }
            }

            if !logic.script.null() {
                if min_script_cond.is_none() {
                    min_script_cond = Some(logic.script);
                }

                if logic.script.value < min_script_cond.unwrap().value {
                    min_script_cond = Some(logic.script);
                }

                let script_idx = logic.script.to_index_overlay(stage.value);

                let mut script_reader = Cursor::new(&buf[script_idx as usize..]);

                loop {
                    let script_result = script_reader.read_le::<ScriptConditionStep>();

                    match script_result {
                        Ok(script) => {
                            scripts_condition_raw.push(script.clone());

                            if script.is_last_step() {
                                break;
                            }
                        }
                        Err(_) => panic!("binread error"),
                    }
                }
            }
        }

        entity_logics_raw.extend(logics.into_iter());

        entities_raw.push(entity);
    }

    let entities_obj = ObjectArray {
        original: entities_raw.clone(),
        modified: entities_raw.clone(),
        index: real_idx as usize,
    };

    let entity_logics = ObjectArray {
        original: entity_logics_raw.clone(),
        modified: entity_logics_raw.clone(),
        index: entities_raw
            .iter()
            .find(|x| !x.logic.null())
            .map(|x| x.logic.to_index_overlay(stage.value) as usize)
            .unwrap_or(0),
    };

    let scripts_conditions = ObjectArray {
        original: scripts_condition_raw.clone(),
        modified: scripts_condition_raw.clone(),
        index: min_script_cond
            .map(|x| x.to_index_overlay(stage.value) as usize)
            .unwrap_or(0),
    };

    let entity_conditions = ObjectArray {
        original: entity_conditions_raw.clone(),
        modified: entity_conditions_raw.clone(),
        index: entities_raw
            .iter()
            .filter(|x| !x.conditions.null())
            .min_by(|a, b| a.conditions.value.cmp(&b.conditions.value))
            .map(|x| x.conditions.to_index_overlay(stage.value) as usize)
            .unwrap_or(0),
    };

    let first_logic = entities_obj
        .original
        .iter()
        .find(|x| !x.logic.null())
        .map(|x| x.logic.value)
        .unwrap_or(0);

    let first_entity_conditions = entities_obj
        .original
        .iter()
        .find(|x| !x.conditions.null())
        .map(|x| x.conditions.value)
        .unwrap_or(0);

    let scripts = entity_logics
        .original
        .iter()
        .filter(|x| !x.script.null())
        .map(|x| x.script);

    let conditions = entity_logics
        .original
        .iter()
        .filter(|x| !x.conditions.null())
        .map(|x| x.conditions);

    let mut script_cond = Vec::from_iter(scripts);
    script_cond.extend(conditions);

    let script_cond_min = script_cond
        .iter()
        .min_by(|a, b| a.value.cmp(&b.value))
        .map(|x| x.value)
        .unwrap_or(0);

    let mapped = entities_obj
        .original
        .iter()
        .map(|entity| {
            let mut logics = Vec::new();
            let mut conditions = Vec::new();

            if !entity.logic.null() {
                let logics_idx = ((entity.logic.value - first_logic) / 0xc) as usize;

                for logic in &entity_logics.original[logics_idx..] {
                    let mut conditions = Vec::new();
                    let mut scripts = Vec::new();

                    if logic.text_index == 0 {
                        break;
                    }

                    if !logic.conditions.null() {
                        let conditions_idx =
                            ((logic.conditions.value - script_cond_min) / 0x4) as usize;

                        for condition in &scripts_conditions.original[conditions_idx..] {
                            if condition.is_last_step() {
                                break;
                            }

                            conditions.push(*condition);
                        }
                    }

                    if !logic.script.null() {
                        let scripts_idx = ((logic.script.value - script_cond_min) / 0x4) as usize;

                        for script in &scripts_conditions.original[scripts_idx..] {
                            if script.is_last_step() {
                                break;
                            }

                            scripts.push(*script);
                        }
                    }

                    logics.push(MappedEntityLogic {
                        conditions,
                        scripts,
                        conversation: logic.text_index as usize,
                    });
                }
            }

            if !entity.conditions.null() {
                let conditions_idx =
                    ((entity.conditions.value - first_entity_conditions) / 0x4) as usize;

                for condition in &entity_conditions.original[conditions_idx..] {
                    if condition.is_last_step() {
                        break;
                    }

                    conditions.push(*condition);
                }
            }

            return MappedEntity {
                data: entity.clone(),
                conditions,
                logics,
            };
        })
        .collect::<Vec<_>>();

    let entities_idx = entities_obj.index;
    let entity_logics_idx = entity_logics.index;
    let scripts_conditions_idx = scripts_conditions.index;
    let entity_conditions_idx = entity_conditions.index;

    Some(MapEntities {
        entities: entities_obj,
        entity_logics,
        scripts_conditions,
        entity_conditions,
        entities_idx,
        entity_logics_idx,
        scripts_conditions_idx,
        entity_conditions_idx,
        mapped,
    })
}

fn rebuild_entities(entities: &mut MapEntities, stage: &Pointer) {
    let mut entity_objects = Vec::new();
    let mut entity_logics = Vec::new();
    let mut entity_logics_idx = entities.entity_logics.index;
    let mut scripts_conditions = Vec::new();
    let mut scripts_conditions_idx = entities.scripts_conditions.index;
    let mut entity_conditions = Vec::new();
    let mut entity_conditions_idx = entities.entity_conditions.index;

    for entity in entities.mapped.iter_mut() {
        if !entity.logics.is_empty() {
            entity.data.logic = Pointer::from_index_overlay(entity_logics_idx as u32, stage.value);

            for logic in &entity.logics {
                let mut new_logic = EntityLogic {
                    conditions: Pointer { value: 0 },
                    script: Pointer { value: 0 },
                    text_index: logic.conversation as u32,
                };

                if !logic.conditions.is_empty() {
                    new_logic.conditions =
                        Pointer::from_index_overlay(scripts_conditions_idx as u32, stage.value);

                    scripts_conditions.extend(logic.conditions.iter());
                    scripts_conditions.push(ScriptConditionStep::EndStep);
                    scripts_conditions_idx += 4 * (logic.conditions.len() + 1);
                }

                if !logic.scripts.is_empty() {
                    new_logic.script =
                        Pointer::from_index_overlay(scripts_conditions_idx as u32, stage.value);

                    scripts_conditions.extend(logic.scripts.iter());
                    scripts_conditions.push(ScriptConditionStep::EndStep);
                    scripts_conditions_idx += 4 * (logic.scripts.len() + 1);
                }

                entity_logics.push(new_logic);
            }

            entity_logics.push(EntityLogic {
                conditions: Pointer { value: 0 },
                script: Pointer { value: 0 },
                text_index: 0,
            });
            entity_logics_idx += 12 * (entity.logics.len() + 1);
        }

        if !entity.conditions.is_empty() {
            entity.data.conditions =
                Pointer::from_index_overlay(entity_conditions_idx as u32, stage.value);

            entity_conditions.extend(entity.conditions.iter());
            entity_conditions.push(ScriptConditionStep::EndStep);
            entity_conditions_idx += 4 * (entity.conditions.len() + 1);
        }

        entity_objects.push(entity.data.clone());
    }

    entities.entities.modified = entity_objects;
    entities.entity_logics.modified = entity_logics;
    entities.scripts_conditions.modified = scripts_conditions;
    entities.entity_conditions.modified = entity_conditions;
}

fn read_environmentals(
    buf: &Vec<u8>,
    stage: &Pointer,
    sw: &[u8],
    initsp_index: usize,
    initp_end_index: usize,
) -> Option<ObjectArray<Environmental>> {
    let environmental_instruction = [
        dmw3_consts::ENVIRONMENTAL_INSTRUCTION[0],
        dmw3_consts::ENVIRONMENTAL_INSTRUCTION[1],
        sw[0],
        sw[1],
    ];
    let mut environmentals: Vec<Environmental> = Vec::new();

    let environmental_set = buf[initsp_index..initp_end_index]
        .chunks(4)
        .position(|x| x == environmental_instruction)?;

    let environmental_address =
        Pointer::from_instruction(&buf[initsp_index..initsp_index + environmental_set * 4]);

    let index = environmental_address.to_index_overlay(stage.value) as usize;

    let mut environmentals_reader = Cursor::new(&buf[(index as usize)..]);

    loop {
        let environmental = Environmental::read(&mut environmentals_reader).ok()?;

        if environmental.conditions[0].is_last_step()
            && environmental.conditions[1].is_last_step()
            && environmental.next_stage_id == 0
        {
            break;
        }

        environmentals.push(environmental);
    }

    Some(ObjectArray {
        original: environmentals.clone(),
        modified: environmentals.clone(),
        index,
    })
}

fn read_mask_objects(
    buf: &Vec<u8>,
    stage: &Pointer,
    sw: &[u8],
    initsp_index: usize,
    initp_end_index: usize,
) -> Option<ObjectArray<MaskObject>> {
    let mask_objects_instruction = [
        dmw3_consts::MASK_OBJECTS_INSTRUCTION[0],
        dmw3_consts::MASK_OBJECTS_INSTRUCTION[1],
        sw[0],
        sw[1],
    ];
    let mut mask_objects: Vec<MaskObject> = Vec::new();

    let mask_object_set = buf[initsp_index..initp_end_index]
        .chunks(4)
        .position(|x| x == mask_objects_instruction)?;

    let mask_object_address =
        Pointer::from_instruction(&buf[initsp_index..initsp_index + mask_object_set * 4]);

    let index = mask_object_address.to_index_overlay(stage.value) as usize;

    let mut mask_objects_reader = Cursor::new(&buf[(index as usize)..]);

    loop {
        let mask_object = MaskObject::read(&mut mask_objects_reader).ok()?;

        if mask_object.z == 0 {
            break;
        }

        mask_objects.push(mask_object);
    }

    Some(ObjectArray {
        original: mask_objects.clone(),
        modified: mask_objects.clone(),
        index,
    })
}

fn read_music_sets(
    buf: &Vec<u8>,
    sw: &[u8],
    initsp_index: usize,
    initp_end_index: usize,
) -> Vec<MusicSet> {
    let music_instruction = [0x40, 0x00, sw[0], sw[1]];

    let bank_instruction = [0x3c, 0x00, sw[0], sw[1]];

    let mut last_music_idx = None;

    let music = buf[initsp_index..initp_end_index]
        .chunks_exact(4)
        .enumerate()
        .filter(|(_, x)| *x == music_instruction)
        .map(|(idx, _)| -> Option<MusicSet> {
            let lower_bound = last_music_idx.unwrap_or(initsp_index);
            let music = u16::from_le_bytes([
                buf[initsp_index + idx * 4 - 4],
                buf[initsp_index + idx * 4 - 4 + 1],
            ]);
            let index = initsp_index + idx * 4;

            let first_bank_idx = buf[lower_bound..index - 4]
                .chunks_exact(4)
                .enumerate()
                .rev()
                .find(|(_, x)| *x == bank_instruction)
                .map(|(idx, _)| idx)?;

            let bank_li =
                &buf[lower_bound + first_bank_idx * 4 - 4..lower_bound + first_bank_idx * 4];

            let first_bank = u16::from_le_bytes([
                buf[lower_bound + first_bank_idx * 4 - 4],
                buf[lower_bound + first_bank_idx * 4 - 4 + 1],
            ]);

            let bank_sets = buf[lower_bound..index - 4]
                .chunks_exact(4)
                .enumerate()
                .filter(|(_, x)| *x == bank_li)
                .map(|(x, _)| lower_bound + x * 4)
                .collect::<Vec<_>>();

            last_music_idx = Some(index + 4);

            Some(MusicSet {
                bank_sets,
                bank: first_bank,
                music,
                music_index: index,
            })
        })
        .flatten()
        .collect();

    music
}

fn read_stage_overrides(
    buf: &Vec<u8>,
    stage: &Pointer,
    stage_encounters: &Vec<StageEncountersObject>,
) -> Option<StageOverridesObject> {
    let se_object = stage_encounters.first()?;
    let first_area = se_object.stage_encounter_areas[1].as_ref()?;

    let ptr_above_first_team = Pointer {
        value: first_area.original.teams[0].value - 4,
    };

    let idx = ptr_above_first_team.to_index_overlay(stage.value) as usize;
    let deref_above_first_team = Pointer {
        value: u32::from_le_bytes((&buf[idx..idx + 4]).try_into().ok()?),
    };

    if !deref_above_first_team.null() {
        return None;
    }

    let ptr_above_eoa = Pointer {
        value: first_area.original.teams[0].value - 8,
    };

    let idx = ptr_above_eoa.to_index_overlay(stage.value) as usize;
    let default_override_ptr = Pointer {
        value: u32::from_le_bytes((&buf[idx..idx + 4]).try_into().ok()?),
    };

    if !default_override_ptr.is_valid() {
        return None;
    }

    let idx = default_override_ptr.to_index_overlay(stage.value) as usize;
    let mut cursor = Cursor::new(&buf[idx..]);

    let default_override = StageOverride::read(&mut cursor).ok()?;

    if default_override.var1 != 0 || default_override.var2 != 0 {
        return None;
    }

    let mut stage_overrides = Vec::new();
    let mut environmental_overrides = Vec::new();

    let stage_overrides_ptr = Pointer {
        value: default_override_ptr.value + 8,
    };

    let idx = stage_overrides_ptr.to_index_overlay(stage.value) as usize;
    // -1, we skip default since it points to 1.1 anyways
    let len = ((ptr_above_first_team.value - stage_overrides_ptr.value) / 4) - 1;
    let mut cursor = Cursor::new(&buf[idx..]);

    for _ in 0..len {
        let stage_override_ptr = Pointer::read(&mut cursor).ok()?;

        if !stage_override_ptr.is_valid() {
            return None;
        }

        let stage_override_idx = stage_override_ptr.to_index_overlay(stage.value) as usize;
        let mut stage_override_reader = Cursor::new(&buf[stage_override_idx..]);

        let stage_override = StageOverride::read(&mut stage_override_reader).ok()?;

        if !stage_override.overrides.is_valid() {
            return None;
        }

        let mut environmentals = Vec::new();
        let mut ptr_next = stage_override.overrides;

        loop {
            let idx = ptr_next.to_index_overlay(stage.value) as usize;
            let mut reader = Cursor::new(&buf[idx..]);
            let environmental_override = EnvironmentalOverride::read(&mut reader).ok()?;
            ptr_next = environmental_override.next;

            environmentals.push(Object {
                original: environmental_override.clone(),
                modified: environmental_override,
                index: idx,
            });

            if ptr_next.null() {
                break;
            }
        }

        stage_overrides.push(Object {
            original: stage_override.clone(),
            modified: stage_override,
            index: stage_override_idx,
        });
        environmental_overrides.push(environmentals);
    }

    Some(StageOverridesObject {
        stage_overrides,
        environmental_overrides,
    })
}

async fn read_map_objects(
    path: &PathBuf,
    stage_load_data: &Vec<StageLoadData>,
    stage: &Pointer,
    file_map: &Vec<mkpsxiso::File>,
    sector_offsets: &Vec<u32>,
    executable: &Executable,
) -> anyhow::Result<Vec<MapObject>> {
    let rom_name = path
        .file_name()
        .context("Failed to get file name")?
        .to_str()
        .context("Failed to convert to str")?;

    let mut pro_folder = fs::read_dir(format!("extract/{}/AAA/PRO", rom_name)).await?;

    let mut result: Vec<MapObject> = Vec::new();

    while let Some(file_res) = pro_folder.next().await {
        let file = file_res?;

        let opt: Option<MapObject> = async move {
            file.file_type().await.ok()?.is_file().as_option()?;

            let file_name = file.file_name().into_string().ok()?;
            file_name.starts_with("WSTAG").as_option()?;

            let buf = fs::read(format!("extract/{}/AAA/PRO/{}", rom_name, file_name))
                .await
                .ok()?;

            let cutscene_idx = buf
                .windows(0x14)
                .position(|x| x[0..4] == [0xff; 4] && x[4..20] == [0x0; 16]);

            let init_stage_pointers: Pointer = match cutscene_idx {
                Some(cutscene_idx) => (0..30).find_map(|i| {
                    // idx of assumed cutscene start
                    let cutscene_start = cutscene_idx - i * 0x14;

                    let ptr = Pointer::from(&buf[cutscene_start - 4..cutscene_start]);

                    // -0x4 for pointer -0x18 environmental len (looking for empty environmental)
                    let mut environmental_reader =
                        Cursor::new(&buf[cutscene_start - 0x4 - 0x18..cutscene_start]);

                    let environmental = Environmental::read(&mut environmental_reader).ok();

                    // -0x4 for pointer -0x12 mask_object len (looking for empty mask_object)
                    let mut mask_object_reader =
                        Cursor::new(&buf[cutscene_start - 0x4 - 0x12..cutscene_start]);

                    let mask_object = MaskObject::read(&mut mask_object_reader).ok();

                    let empty_obj = environmental
                        .zip(mask_object)
                        .map(|(environmental, mask_object)| {
                            (environmental.conditions[0].is_last_step()
                                && environmental.conditions[1].is_last_step()
                                && environmental.environmental_type == 0)
                                || (mask_object.show == 0
                                    && mask_object.instance_id == 0
                                    && mask_object.z == 0
                                    && mask_object.type1 == 0
                                    && mask_object.id == 0
                                    && mask_object.type2 == 0
                                    && mask_object.min_frame == 0
                                    && mask_object.max_frame == 0
                                    && mask_object.animation_speed == 0
                                    && mask_object.current_frame == 0
                                    && mask_object.x == 0
                                    && mask_object.y == 0)
                        })
                        .map(|x| x.as_option())
                        .flatten();

                    ptr.is_valid().as_option().and(empty_obj).and(Some(ptr))
                }),
                None => {
                    let idx = buf.len() - 4;

                    let ptr = Pointer::from(&buf[idx..idx + 4]);

                    ptr.is_valid().as_option().and(Some(ptr))
                }
            }?;

            init_stage_pointers.is_valid().as_option()?;

            let idx = init_stage_pointers.to_index_overlay(stage.value) as usize;

            let jr_ra_instruction_index = buf[idx..]
                .windows(4)
                .position(|x| x == dmw3_consts::JR_RA_INSTRUCTION)?;

            let jump_return = Pointer {
                value: init_stage_pointers.value + jr_ra_instruction_index as u32,
            };

            let initsp_index = init_stage_pointers.to_index_overlay(stage.value) as usize;
            let initp_end_index = jump_return.to_index_overlay(stage.value) as usize;

            let bg_set_offset_result = buf[initsp_index..initp_end_index]
                .windows(2)
                .position(|x| x == b"\x08\x00")?;

            let bg_set_offset = bg_set_offset_result;
            let bg_set_idx = initsp_index + bg_set_offset;

            let sw = &buf[bg_set_idx + 2..bg_set_idx + 4];

            let res = buf[initsp_index..bg_set_idx]
                .windows(2)
                .rev()
                .position(|x| x == dmw3_consts::LI_INSTRUCTION)?;

            let li_instruction = bg_set_idx - res - 2;

            let sector_offset = file_map.iter().find(|file| file.name == file_name)?.offs;

            let sector_offsets_index = sector_offsets
                .iter()
                .position(|off| Some(*off) == sector_offset)?
                as u32;

            let stage_load_data_row = stage_load_data
                .iter()
                .find(|sldr| sldr.file_index == sector_offsets_index)?;

            let bg_file_index =
                u16::from_le_bytes([buf[li_instruction - 2], buf[li_instruction - 1]]);

            let background_file_index_index = li_instruction - 2;
            let background_file_index = bg_file_index;

            let stage_id = stage_load_data_row.stage_id as u16;

            let background_object = Object {
                original: background_file_index,
                modified: background_file_index,
                index: background_file_index_index as usize,
            };

            let map_color: Option<Object<MapColor>> =
                read_map_color(&buf, stage, initsp_index, initp_end_index);

            // we need to assemble full sw instruction
            let talk_file_instruction = [
                dmw3_consts::TALK_FILE_INSTRUCTION[0],
                dmw3_consts::TALK_FILE_INSTRUCTION[1],
                sw[0],
                sw[1],
            ];

            let stage_encounters_instruction = [
                dmw3_consts::STAGE_ENCOUNTERS_INSTRUCTION[0],
                dmw3_consts::STAGE_ENCOUNTERS_INSTRUCTION[1],
                sw[0],
                sw[1],
            ];

            let talk_file_set = buf[initsp_index..initp_end_index]
                .windows(4)
                .position(|x| x == talk_file_instruction)?;

            let instr = match executable {
                Executable::PAL => dmw3_consts::TALK_FILE_ADDIU,
                _ => dmw3_consts::LI_INSTRUCTION,
            };

            let res = buf[initsp_index..initsp_index + talk_file_set]
                .windows(2)
                .rev()
                .position(|x| x == instr)?;

            let instruction = initsp_index + talk_file_set - res - 2;

            let talk_file = u16::from_le_bytes([buf[instruction - 2], buf[instruction - 1]]);

            let entities = read_entities(&buf, stage, sw, initsp_index, initp_end_index);

            let stage_encounter_set = buf[initsp_index..initp_end_index]
                .chunks(4)
                .position(|v| {
                    v[0] == stage_encounters_instruction[0]
                        && v[1] == stage_encounters_instruction[1]
                        && v[3] == stage_encounters_instruction[3]
                })
                .map(|idx| Pointer::from_instruction(&buf[initsp_index..initsp_index + idx * 4]))
                .map(|stage_encounters_address| {
                    if stage_encounters_address.is_valid()
                        && stage_encounters_address.value >= stage.value
                    {
                        let index = stage_encounters_address.to_index_overlay(stage.value) as usize;

                        if index <= buf.len() {
                            let mut reader = Cursor::new(&buf[index..]);

                            let stage_encounters_obj = StageEncounters::read(&mut reader);

                            if let Ok(se) = stage_encounters_obj {
                                if se.areas[0].null()
                                    && se.areas[1].is_valid()
                                    && se.areas[2].is_valid()
                                    && se.areas[3].is_valid()
                                    && se.areas[4].is_valid()
                                {
                                    return Some(index);
                                }
                            }
                        }
                    }

                    None
                })
                .flatten();

            let mut stage_encounters_objects = Vec::new();
            if let Some(idx) = stage_encounter_set {
                let looper = |index: i32, modder: i32| -> Vec<StageEncountersObject> {
                    let mut stage_encounters_objects = Vec::new();
                    let mut i = match modder {
                        -1 => -1,
                        _ => 0,
                    };

                    loop {
                        let mut reader = Cursor::new(&buf[(index + i * 0x1c) as usize..]);

                        let stage_encounters_opt = StageEncounters::read(&mut reader);

                        let stage_encounters_obj = match stage_encounters_opt {
                            Ok(se) => se,
                            Err(_) => break,
                        };

                        if !(stage_encounters_obj.areas[0].null()
                            && stage_encounters_obj.areas[1].is_valid()
                            && stage_encounters_obj.areas[2].is_valid()
                            && stage_encounters_obj.areas[3].is_valid()
                            && stage_encounters_obj.areas[4].is_valid())
                        {
                            break;
                        }

                        let areas: Vec<_> = stage_encounters_obj
                            .areas
                            .iter()
                            .map(|p| {
                                p.is_valid().as_option()?;

                                let index = p.to_index_overlay(stage.value) as usize;

                                let mut reader = Cursor::new(&buf[index..]);

                                let area = StageEncounterArea::read(&mut reader).ok()?;

                                Some(Object {
                                    original: area.clone(),
                                    modified: area,
                                    index,
                                })
                            })
                            .collect();

                        let encounters: Vec<_> = areas
                            .iter()
                            .map(|area_opt| {
                                let area = area_opt.as_ref()?;

                                let ptr = area.original.teams[0];

                                ptr.is_valid().as_option()?;

                                let index = ptr.to_index_overlay(stage.value) as usize;

                                let mut reader = Cursor::new(&buf[index..]);

                                let mut stage_encounters = Vec::new();

                                for _ in 0..8 {
                                    let enc = StageEncounter::read(&mut reader).ok()?;

                                    stage_encounters.push(enc);
                                }

                                Some(ObjectArray {
                                    original: stage_encounters.clone(),
                                    modified: stage_encounters,
                                    index,
                                })
                            })
                            .collect();

                        stage_encounters_objects.push(StageEncountersObject {
                            stage_encounters_object: Object {
                                original: stage_encounters_obj.clone(),
                                modified: stage_encounters_obj,
                                index: (index + i * 0x1c) as usize,
                            },
                            stage_encounter_areas: areas,
                            stage_encounters: encounters,
                        });

                        i += modder;
                    }

                    stage_encounters_objects
                };

                let mut objs_behind = looper(idx as i32, -1);
                objs_behind.reverse();

                stage_encounters_objects.extend(objs_behind.into_iter());

                let objs_forward = looper(idx as i32, 1);

                stage_encounters_objects.extend(objs_forward.into_iter());
            }

            let environmental_object =
                read_environmentals(&buf, stage, sw, initsp_index, initp_end_index);
            let mask_objects_object =
                read_mask_objects(&buf, stage, sw, initsp_index, initp_end_index);
            let music = read_music_sets(&buf, sw, initsp_index, initp_end_index);

            let music_object = ObjectArray {
                original: music.clone(),
                modified: music,
                index: 0,
            };

            let stage_overrides = read_stage_overrides(&buf, stage, &stage_encounters_objects);

            // TODO: instead of always checking first 2 instructions before
            // I need to find the first lui (which is considerably suckier)
            Some(MapObject {
                file_name,
                buf: buf.clone(),
                mask_objects: mask_objects_object,
                environmentals: environmental_object,
                entities,
                map_color,
                background_file_index: background_object,
                talk_file,
                stage_encounters: stage_encounters_objects,
                stage_id,
                music: music_object,
                stage_overrides,
            })
        }
        .await;

        if let Some(map_object) = opt {
            result.push(map_object)
        }
    }

    result.sort_by(|a, b| a.file_name.cmp(&b.file_name));

    Ok(result)
}

async fn write_model_objects(
    path: &PathBuf,
    objects: &Vec<ModelObject>,
    model_path: &str,
) -> anyhow::Result<()> {
    let rom_name = path
        .file_name()
        .context("Failed to get file name")?
        .to_str()
        .context("Failed to convert to str")?;

    for model in objects {
        let mut new_model = File::create(format!(
            "extract/{}/{}/{}",
            rom_name, model_path, model.file_name,
        ))
        .await?;

        let buf: Vec<u8> = model.packed.clone().into();

        new_model.write_all(&buf).await?;
    }

    Ok(())
}

pub async fn read_model_objects(
    path: &PathBuf,
    model_path: &str,
    start_str: &str,
) -> anyhow::Result<Vec<ModelObject>> {
    let rom_name = path
        .file_name()
        .context("Failed to get file name")?
        .to_str()
        .context("Failed to convert to str")?;

    let mut model_itr = fs::read_dir(format!("extract/{}/{}/", rom_name, model_path)).await?;

    let mut result = Vec::new();

    while let Some(modelr) = model_itr.next().await {
        let model = modelr?;

        let f_name = model.file_name();

        let file_name = f_name.to_str().context("Failed to convert file name")?;

        if !file_name.starts_with(start_str) {
            continue;
        }

        let model_buf = fs::read(model.path()).await?;

        let packed = dmw3_pack::Packed::try_from(model_buf)?;

        let header_buf = match packed.iter().rev().find(|idx| {
            if packed.files[*idx].len() < 8 {
                return false;
            }

            let s = &packed.files[*idx];

            let len = u32::from_le_bytes([s[4], s[5], s[6], s[7]]) as usize;

            if (8 + len * 12) != packed.files[*idx].len() {
                return false;
            }

            let header = match Header::read(&mut Cursor::new(s)) {
                Ok(s) => s,
                Err(_) => return false,
            };

            match header
                .parts
                .iter()
                .find(|x| x.parent_index >= header._part_count)
            {
                Some(_) => false,
                None => true,
            }
        }) {
            Some(h) => h,
            _ => continue,
        };

        let file_name = String::from(
            model
                .path()
                .file_name()
                .context("Failed to get file name")?
                .to_str()
                .context("Failed to convert to str")?,
        );

        let header = Header::read(&mut Cursor::new(&packed.files[header_buf]))?;

        result.push(ModelObject {
            packed,
            file_name,
            header,
        })
    }

    result.sort_by(|a, b| a.file_name.cmp(&b.file_name));

    Ok(result)
}

pub async fn read_bufs(rom_name: &str, executable: &Executable) -> anyhow::Result<Bufs> {
    let (stats_buf, map_buf, main_buf, shops_buf, card_shops_buf, exp_buf, pack_select_buf) = tokio::try_join!(
        fs::read(format!("extract/{}/{}", rom_name, dmw3_consts::STATS_FILE)),
        fs::read(format!("extract/{}/{}", rom_name, dmw3_consts::MAP_FILE)),
        fs::read(format!("extract/{}/{}", rom_name, executable.as_str())),
        fs::read(format!("extract/{}/{}", rom_name, dmw3_consts::SHOPS_FILE)),
        fs::read(format!(
            "extract/{}/{}",
            rom_name,
            dmw3_consts::CARD_SHOPS_FILE
        )),
        fs::read(format!("extract/{}/{}", rom_name, dmw3_consts::EXP_FILE)),
        fs::read(format!(
            "extract/{}/{}",
            rom_name,
            dmw3_consts::PACK_SELECT_FILE
        ))
    )?;

    Ok(Bufs {
        stats_buf,
        main_buf,
        shops_buf,
        card_shops_buf,
        exp_buf,
        pack_select_buf,
        map_buf,
    })
}

pub fn read_sector_offsets(
    bufs: &Bufs,
    executable: &Executable,
) -> anyhow::Result<(ObjectArray<u32>, ObjectArray<u16>, Vec<u32>)> {
    let files_len = executable.to_sector_offsets_len();

    let mut sector_offsets: Vec<u32> = Vec::new();
    sector_offsets.reserve(files_len);

    let sector_offsets_index = executable.to_sector_offsets_address().to_index() as usize;

    for i in 0..files_len {
        sector_offsets.push(u32::from_le_bytes(
            bufs.main_buf[sector_offsets_index + i * 4..sector_offsets_index + i * 4 + 4]
                .try_into()?,
        ));
    }

    let mut file_sizes: Vec<u16> = Vec::new();
    file_sizes.reserve(files_len);

    for i in 0..files_len {
        file_sizes.push(u16::from_le_bytes(
            bufs.main_buf[sector_offsets_index + files_len * 4 + i * 2
                ..sector_offsets_index + files_len * 4 + i * 2 + 2]
                .try_into()?,
        ));
    }

    let sector_offsets_object = ObjectArray {
        original: sector_offsets.clone(),
        modified: sector_offsets.clone(),
        index: sector_offsets_index,
    };
    let file_sizes_object = ObjectArray {
        original: file_sizes.clone(),
        modified: file_sizes.clone(),
        index: sector_offsets_index + files_len * 4,
    };

    Ok((sector_offsets_object, file_sizes_object, sector_offsets))
}

pub async fn read_executable(rom_name: &str) -> anyhow::Result<Executable> {
    let mut itr = fs::read_dir(format!("extract/{}/", rom_name)).await?;

    let mut executable_opt = None;
    while let Some(x) = itr.next().await {
        let dir_entry = x?;

        match Executable::from_str(
            dir_entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow!("failed to convert to string"))?
                .as_str(),
        ) {
            Some(exec) => {
                executable_opt = Some(exec);
                break;
            }
            None => {}
        }
    }

    executable_opt.context("Can't find extracted executable")
}

pub async fn read_iso_project(path: &PathBuf) -> anyhow::Result<(IsoProject, Vec<mkpsxiso::File>)> {
    let iso_project = xml_file(path).await?;
    let file_map = iso_project.flatten()?;
    Ok((iso_project, file_map))
}

pub async fn read_cargo_tower_text(
    rom_name: &str,
    executable: &Executable,
) -> anyhow::Result<HashMap<Language, Vec<Packed>>> {
    let mut cargo_tower_text = HashMap::new();
    for lang in executable.languages() {
        let file = fs::read(format!(
            "extract/{}/{}",
            rom_name,
            lang.to_path("SDMG260.BIN")
        ))
        .await?;

        let unpacked_cutscenes = Packed::from(file);

        cargo_tower_text.insert(
            *lang,
            unpacked_cutscenes
                .files
                .into_iter()
                .map(|x| Packed::from_text(x))
                .collect::<Vec<_>>(),
        );
    }
    Ok(cargo_tower_text)
}

pub async fn read_text_files(
    rom_name: &str,
    executable: &Executable,
) -> anyhow::Result<HashMap<String, TextFileGroup>> {
    let mut text_files: HashMap<String, TextFileGroup> = HashMap::new();
    for sname in executable.text_files() {
        let mut files: HashMap<Language, TextFile> = HashMap::new();

        for lang in executable.languages() {
            let fsname = lang.to_file_name(sname);

            let file = fs::read(format!("extract/{}/{}", rom_name, lang.to_path(sname))).await?;

            let packed = Packed::from_text(file);

            files.insert(
                *lang,
                TextFile {
                    file: packed,
                    _file_name: fsname,
                },
            );
        }

        let group = TextFileGroup {
            files,
            mapped_items: HashMap::new(),
            mapped_bits: HashMap::new(),
            overwritten: HashSet::new(),
        };

        text_files.insert(String::from(*sname), group);
    }
    Ok(text_files)
}

pub async fn read_items(rom_name: &str, executable: &Executable) -> anyhow::Result<TextFileGroup> {
    let mut item_files: HashMap<Language, TextFile> = HashMap::new();

    for lang in executable.languages() {
        let fsname = lang.to_file_name(dmw3_consts::ITEM_NAMES);

        let file = fs::read(format!(
            "extract/{}/{}",
            rom_name,
            lang.to_path(dmw3_consts::ITEM_NAMES)
        ))
        .await?;

        let packed = Packed::from_text(file);

        item_files.insert(
            *lang,
            TextFile {
                file: packed,
                _file_name: fsname,
            },
        );
    }

    Ok(TextFileGroup {
        files: item_files,
        mapped_items: HashMap::new(),
        mapped_bits: HashMap::new(),
        overwritten: HashSet::new(),
    })
}

pub fn read_stage_pointer(bufs: &Bufs) -> Pointer {
    let stage_address = Pointer {
        value: dmw3_consts::STAGE_ADDRESS,
    };

    Pointer::from(
        &bufs.main_buf[stage_address.to_index() as usize..stage_address.to_index() as usize + 4],
    )
}

pub async fn read_objects(path: &PathBuf) -> anyhow::Result<Objects> {
    let rom_name = path
        .file_name()
        .context("Failed file name get")?
        .to_str()
        .context("Failed to_str conversion")?;

    let (iso_project, file_map) = read_iso_project(path).await?;

    let executable = read_executable(rom_name).await?;

    let bufs = read_bufs(rom_name, &executable).await?;

    let overlay_address = Pointer {
        value: dmw3_consts::OVERLAY_ADDRESS,
    };

    let overlay = Pointer::from(
        &bufs.main_buf
            [overlay_address.to_index() as usize..overlay_address.to_index() as usize + 4],
    );

    let stage = read_stage_pointer(&bufs);

    let (sector_offsets_object, file_sizes_object, sector_offsets) =
        read_sector_offsets(&bufs, &executable)?;

    let mut enemy_stats_reader = Cursor::new(&bufs.stats_buf);

    let mut enemy_stats_arr: Vec<dmw3_structs::EnemyStats> = Vec::new();

    loop {
        let stats = EnemyStats::read(&mut enemy_stats_reader)?;

        if stats.digimon_id == 0 {
            break;
        }

        enemy_stats_arr.push(stats);
    }

    let encounter_data_index = bufs
        .map_buf
        .windows(16)
        .position(|window| {
            window == b"\x66\x01\x00\x00\x0c\x00\x30\x03\x0f\x27\x10\x00\x7c\x00\x00\x00"
        })
        .context("failed to find encounter data index")?;

    let mut encounter_data_reader = Cursor::new(&bufs.map_buf[encounter_data_index..]);

    let mut encounter_data_arr: Vec<EncounterData> = Vec::new();

    loop {
        let encounter = EncounterData::read(&mut encounter_data_reader)?;

        // this check works because after Encounter array
        // goes Team array which starts with a non null ptr
        if encounter.digimon_id > 500 {
            break;
        }

        encounter_data_arr.push(encounter);
    }

    let mut enemy_party_data_arr = Vec::new();
    enemy_party_data_arr.reserve(335);

    let enemy_party_data_index = encounter_data_index + 0xc * encounter_data_arr.len();

    let mut enemy_party_reader = Cursor::new(&bufs.map_buf[enemy_party_data_index..]);

    for _ in 0..335 {
        enemy_party_data_arr.push(PartyData::read(&mut enemy_party_reader)?);
    }

    let mut party_exp_bits_arr = Vec::new();
    party_exp_bits_arr.reserve(335);

    let party_exp_bits = bufs
        .exp_buf
        .windows(24)
        .position(|window| window == dmw3_consts::PARTY_DV_EXP)
        .context("Can't find exp bits")?;

    let mut party_exp_bits_reader =
        Cursor::new(&bufs.exp_buf[party_exp_bits..party_exp_bits + 0xc * 335]);

    for _ in 0..335 {
        party_exp_bits_arr.push(PartyExpBits::read(&mut party_exp_bits_reader)?);
    }

    let shops_index = bufs
        .shops_buf
        .windows(8)
        .position(|window| window == b"\x00\x00\x00\x00\x0b\x00\x00\x00")
        .context("Can't find shops beginning")?
        + 4;

    let mut shops_reader = Cursor::new(&bufs.shops_buf[shops_index..]);

    let mut shops_arr: Vec<Shop> = Vec::new();
    shops_arr.reserve(dmw3_consts::SHOPS_LEN);

    for _ in 0..dmw3_consts::SHOPS_LEN {
        let shop = Shop::read(&mut shops_reader)?;

        shops_arr.push(shop);
    }

    let front_index = shops_arr
        .first()
        .context("No shops found")?
        .items
        .to_index_overlay(overlay.value as u32) as usize;

    let back_shop = shops_arr.last().context("No shops found")?;

    let back_index = (back_shop.item_count * 2
        + back_shop.items.to_index_overlay(overlay.value as u32)) as usize;

    let shop_items_arr: Vec<u16> = bufs.shops_buf[front_index..back_index]
        .to_vec()
        .chunks_exact(2)
        .map(|a| u16::from_ne_bytes([a[0], a[1]]))
        .collect();

    let item_shop_data_index = bufs
        .main_buf
        .windows(12)
        .position(|window| -> bool {
            window == b"\x64\x01\x65\x01\x66\x01\x67\x01\x00\x00\x00\x00"
        })
        .context("Can't find item shop data beginning")?;

    let mut item_shop_data_reader = Cursor::new(&bufs.main_buf[item_shop_data_index..]);

    let mut item_shop_data_arr: Vec<ItemShopData> = Vec::new();
    item_shop_data_arr.reserve(403);

    for _ in 0..403 {
        let item_shop_data = ItemShopData::read(&mut item_shop_data_reader)?;

        item_shop_data_arr.push(item_shop_data);
    }

    // the signature is the first InnData entry: stage_id 522, name_idx 1, price 8
    let inn_data_index = bufs
        .main_buf
        .windows(8)
        .position(|window| -> bool { window == b"\x0a\x02\x00\x00\x01\x00\x08\x00" })
        .context("Can't find inn data beginning")?;

    let mut inn_data_reader = Cursor::new(&bufs.main_buf[inn_data_index..]);

    let mut inn_data_arr: Vec<InnData> = Vec::new();

    loop {
        let inn_data = InnData::read(&mut inn_data_reader)?;

        // the array is followed by unrelated data, the first invalid stage id marks the end
        if inn_data.stage_id == 0 {
            break;
        }

        inn_data_arr.push(inn_data);
    }

    let card_shops_index = bufs
        .card_shops_buf
        .windows(8)
        .position(|window| window == b"\x31\x00\x00\x00\x00\x00\x00\x00")
        .context("Can't find card shops beginning")?;

    let mut card_shops_reader = Cursor::new(&bufs.card_shops_buf[card_shops_index..]);

    let mut card_shops_arr: Vec<CardShopData> = Vec::new();

    loop {
        let shop = CardShopData::read(&mut card_shops_reader)?;
        if shop.shop_id == -1 {
            break;
        }

        card_shops_arr.push(shop);
    }

    let card_shops_items_index = card_shops_arr
        .first()
        .context("No card shops found")?
        .items
        .to_index_overlay(overlay.value as u32) as usize;

    let card_shop_items_arr: Vec<u16> = bufs.card_shops_buf
        [card_shops_items_index..card_shops_items_index + 8 * 2 * card_shops_arr.len()]
        .to_vec()
        .chunks_exact(2)
        .map(|a| u16::from_ne_bytes([a[0], a[1]]))
        .collect();

    let card_pricing_index = bufs
        .card_shops_buf
        .chunks(4)
        .position(|window| window == b"\x0a\x00\x98\x08")
        .context("Can't find card pricing")?
        * 4;

    let mut card_pricing_reader = Cursor::new(&bufs.card_shops_buf[card_pricing_index..]);

    let mut card_pricing_arr: Vec<CardPricing> = Vec::new();

    loop {
        let pricing = CardPricing::read(&mut card_pricing_reader)?;

        if pricing.card_id == 0 {
            break;
        }

        card_pricing_arr.push(pricing);
    }

    let booster_data_index = bufs
        .card_shops_buf
        .windows(8)
        .position(|window| window == b"\x19\x01\x00\x00\x5b\x00\x00\x00")
        .context("Can't find booster data")?
        + 4;

    let mut booster_data_reader = Cursor::new(&bufs.card_shops_buf[booster_data_index..]);

    let mut booster_data_arr = Vec::new();

    loop {
        let booster = BoosterData::read(&mut booster_data_reader)?;
        if booster.booster_item_id == 0 {
            break;
        }

        booster_data_arr.push(booster);
    }

    let booster_data_items_index = booster_data_arr
        .first()
        .context("No booster data found")?
        .slots[0]
        .to_index_overlay(overlay.value as u32) as usize;

    let booster_data_items: Vec<u32> = bufs.card_shops_buf
        [booster_data_items_index..booster_data_items_index + 16 * 6 * 4 * booster_data_arr.len()]
        .to_vec()
        .chunks_exact(4)
        .map(|a| u32::from_ne_bytes([a[0], a[1], a[2], a[3]]))
        .collect();

    let digivolution_data_index = bufs
        .main_buf
        .windows(16)
        .position(|window| -> bool {
            window == b"\x7f\x01\x30\x00\x2c\x00\x29\x00\x22\x00\x21\x00\x01\x00\x55\x00"
        })
        .context("Can't find digivolution data beginning")?;

    let mut digivolution_data_reader = Cursor::new(&bufs.main_buf[digivolution_data_index..]);

    let mut rookie_data_arr: Vec<DigivolutionData> = Vec::new();
    rookie_data_arr.reserve(dmw3_consts::ROOKIE_COUNT);

    for _ in 0..dmw3_consts::ROOKIE_COUNT {
        let rookie_data = DigivolutionData::read(&mut digivolution_data_reader)?;

        rookie_data_arr.push(rookie_data);
    }

    let mut digivolution_data_arr: Vec<DigivolutionData> = Vec::new();
    digivolution_data_arr.reserve(dmw3_consts::DIGIVOLUTION_COUNT);

    for _ in 0..dmw3_consts::DIGIVOLUTION_COUNT {
        let digivolution_data = DigivolutionData::read(&mut digivolution_data_reader)?;

        digivolution_data_arr.push(digivolution_data);
    }

    let mut move_data_arr: Vec<MoveData> = Vec::new();
    move_data_arr.reserve(444);

    let move_data_index = bufs
        .main_buf
        .windows(18)
        .position(|window| -> bool {
            window == b"\x00\x00\x3c\x00\x02\x02\x6e\x01\x01\x01\x01\x01\x01\x00\x02\x39\x05\x01"
        })
        .context("Can't find move data beginning")?;

    let mut move_data_reader = Cursor::new(&bufs.main_buf[move_data_index..]);

    // hardcoding this for now
    for _ in 0..443 {
        let move_data = MoveData::read(&mut move_data_reader)?;

        move_data_arr.push(move_data);
    }

    let parties_index = bufs
        .main_buf
        .windows(9)
        .position(|window| window == dmw3_consts::PACKS)
        .context("Can't find parties")?;

    let default_packs: Vec<u32> = dmw3_consts::PACKS.iter().map(|x| *x as u32).collect();
    let mut default_pack_preview: Vec<u8> = Vec::new();
    for mon in dmw3_consts::PACKS {
        // yes this is ugly, no I don't care
        default_pack_preview.push(*mon);
        default_pack_preview.extend(b"\x00\x00\x00");
    }

    let pack_select_preview_index = bufs
        .pack_select_buf
        .windows(36)
        .position(|window| window == default_pack_preview)
        .context("Can't find parties preview")?;

    // dword aligned
    let starting_folder_index = parties_index + 12;
    let mut starting_folder_reader =
        Cursor::new(&bufs.main_buf[starting_folder_index..starting_folder_index + 4 * 40]);
    let mut starting_folder = Vec::new();
    for _ in 0..40 {
        let card = starting_folder_reader.read_le::<u32>()?;
        starting_folder.push(card);
    }

    let mut dv_cond_arr: Vec<DigivolutionConditions> = Vec::new();
    dv_cond_arr.reserve(dmw3_consts::ROOKIE_COUNT);

    let dv_cond_index = bufs
        .exp_buf
        .windows(8)
        .position(|x| x == b"\x09\x00\x00\x00\x00\x00\x01\x00")
        .context("Can't find DV conditions beginning")?;

    let mut dv_cond_reader = Cursor::new(&bufs.exp_buf[dv_cond_index..]);

    for _ in 0..dmw3_consts::ROOKIE_COUNT {
        let dv_cond = DigivolutionConditions::read(&mut dv_cond_reader)?;

        dv_cond_arr.push(dv_cond);
    }

    let stage_load_data_index = executable
        .to_stage_load_data_address()
        .to_index_overlay(overlay.value as u32) as usize;

    let mut stage_load_data_arr: Vec<StageLoadData> = Vec::new();
    stage_load_data_arr.reserve(executable.to_stage_load_data_length());

    let mut stage_load_data_reader = Cursor::new(&bufs.map_buf[stage_load_data_index..]);

    for _ in 0..executable.to_stage_load_data_length() {
        let stage_load_data = StageLoadData::read(&mut stage_load_data_reader)?;

        stage_load_data_arr.push(stage_load_data);
    }

    let items = read_items(rom_name, &executable).await?;

    let text_files = read_text_files(rom_name, &executable).await?;

    let cargo_tower_text = read_cargo_tower_text(rom_name, &executable).await?;

    let screen_name_mapping_index = bufs
        .map_buf
        .chunks(4)
        .position(|chunk| chunk == SCREEN_NAME_MAPPING)
        .context("failed to find screen name mapping")?;

    let mut screen_name_mapping_reader =
        Cursor::new(&bufs.map_buf[(screen_name_mapping_index * 4)..]);

    let mut screen_name_mapping: Vec<ScreenNameMapping> = Vec::new();

    for _ in 0..240 {
        let mapping = ScreenNameMapping::read(&mut screen_name_mapping_reader)?;

        screen_name_mapping.push(mapping);
    }

    let quest_ranges_index = bufs
        .main_buf
        .windows(12)
        .position(|x| x == b"\x02\x12\x04\x17\x04\x2c\x14\x17\x18\x25\x27\x2a")
        .context("missing quest ranges")?;

    let mut quest_ranges_reader =
        Cursor::new(&bufs.main_buf[quest_ranges_index..(quest_ranges_index + 33 * 2)]);

    let mut quest_ranges = Vec::new();

    for _ in 0..33 {
        quest_ranges.push(QuestRange::read(&mut quest_ranges_reader)?);
    }

    let charisma_reqs_index = bufs
        .main_buf
        .windows(16)
        .position(|x| x == b"\x3c\x00\x00\x00\x96\x00\x00\x00\xd2\x00\x00\x00\x1d\x01\x00\x00")
        .context("missing charisma reqs")?;

    let mut charisma_reqs_reader =
        Cursor::new(&bufs.main_buf[charisma_reqs_index..(charisma_reqs_index + 4 * 15)]);

    let mut charisma_reqs = Vec::new();

    for _ in 0..15 {
        charisma_reqs.push(charisma_reqs_reader.read_le::<u32>()?);
    }

    let complex_steps_index = bufs
        .main_buf
        .windows(12)
        .position(|x| x == executable.complex_step_signature())
        .context("missing complex steps")?;

    let mut complex_steps_reader = Cursor::new(&bufs.main_buf[complex_steps_index..]);

    let mut complex_steps = Vec::new();

    loop {
        let step = ComplexScriptConditionStep::read(&mut complex_steps_reader)?;

        if step.id == 0xff {
            break;
        }

        complex_steps.push(step);
    }

    let mut auction_sets = Vec::<AuctionSet>::new();
    for item_set in AUCTION_ITEMS_SETS {
        let is_bytes = item_set.to_le_bytes();
        let index = bufs
            .map_buf
            .chunks_exact(4)
            .position(|x| x == &[is_bytes[0], is_bytes[1], 0x04, 0x34])
            .context("missing auction item")?
            * 4;

        let item = item_set & 0x1ff;
        let c_type = item_set >> 8 & 0xfffe;

        auction_sets.push(AuctionSet {
            item: ScriptConditionStep::Step {
                value: item,
                condition_type: ScriptConditionType::Item(c_type as u8),
                // flag here doesn't matter
                flag: 0,
            },
            index,
        });
    }

    let auction_items = ObjectArray {
        original: auction_sets.clone(),
        modified: auction_sets,
        index: 0,
    };

    let mut bits_checks = Vec::new();
    let mut bits_adds = Vec::new();
    let mut bits_subtracts = Vec::new();

    let bits_checks_index = bufs
        .main_buf
        .windows(BITS_SUBTRACTS.len())
        .position(|x| x == BITS_SUBTRACTS)
        .context("can't find bits checks")?;

    let mut bits_reader = Cursor::new(&bufs.main_buf[bits_checks_index..]);

    for _ in 0..10 {
        bits_checks.push(bits_reader.read_le::<u32>()?);
    }

    for _ in 0..8 {
        bits_adds.push(bits_reader.read_le::<u32>()?);
    }

    for _ in 0..10 {
        bits_subtracts.push(bits_reader.read_le::<u32>()?);
    }

    let bits_checks_len = bits_checks.len();
    let bits_adds_len = bits_adds.len();

    let bits_checks_object = ObjectArray {
        original: bits_checks.clone(),
        modified: bits_checks,
        index: bits_checks_index,
    };

    let bits_adds_object = ObjectArray {
        original: bits_adds.clone(),
        modified: bits_adds,
        index: bits_checks_index + bits_checks_len * 0x4,
    };

    let bits_subtracts_object = ObjectArray {
        original: bits_subtracts.clone(),
        modified: bits_subtracts,
        index: bits_checks_index + bits_checks_len * 0x4 + bits_adds_len * 0x4,
    };

    let enemy_stats_arr_copy = enemy_stats_arr.clone();
    let encounter_data_arr_copy = encounter_data_arr.clone();
    let enemy_party_data_arr_copy = enemy_party_data_arr.clone();
    let rookie_data_copy = rookie_data_arr.clone();
    let digivolution_data_copy = digivolution_data_arr.clone();
    let dv_cond_copy = dv_cond_arr.clone();

    let enemy_stats_object = ObjectArray {
        original: enemy_stats_arr,
        modified: enemy_stats_arr_copy,
        index: 0,
    };

    let encounters_object = ObjectArray {
        original: encounter_data_arr,
        modified: encounter_data_arr_copy,
        index: encounter_data_index,
    };

    let enemy_parties_object = ObjectArray {
        original: enemy_party_data_arr,
        modified: enemy_party_data_arr_copy,
        index: enemy_party_data_index,
    };

    let party_exp_bits_object = ObjectArray {
        original: party_exp_bits_arr.clone(),
        modified: party_exp_bits_arr,
        index: party_exp_bits,
    };

    let parties_object: ObjectArray<u8> = ObjectArray {
        original: dmw3_consts::PACKS.into(),
        modified: dmw3_consts::PACKS.into(),
        index: parties_index,
    };

    let party_previewes_object: ObjectArray<u32> = ObjectArray {
        original: default_packs.clone(),
        modified: default_packs.clone(),
        index: pack_select_preview_index,
    };

    let quest_ranges_object: ObjectArray<_> = ObjectArray {
        original: quest_ranges.clone(),
        modified: quest_ranges,
        index: quest_ranges_index,
    };

    let charisma_reqs_object: ObjectArray<u32> = ObjectArray {
        original: charisma_reqs.clone(),
        modified: charisma_reqs,
        index: charisma_reqs_index,
    };

    let complex_steps_object: ObjectArray<_> = ObjectArray {
        original: complex_steps.clone(),
        modified: complex_steps,
        index: complex_steps_index,
    };

    let starting_folder_object = ObjectArray {
        original: starting_folder.clone(),
        modified: starting_folder.clone(),
        index: starting_folder_index,
    };

    let rookie_data_object: ObjectArray<DigivolutionData> = ObjectArray {
        original: rookie_data_arr,
        modified: rookie_data_copy,
        index: digivolution_data_index,
    };

    let digivolution_data_object: ObjectArray<DigivolutionData> = ObjectArray {
        original: digivolution_data_arr,
        modified: digivolution_data_copy,
        index: digivolution_data_index + 0x58 * 8,
    };

    let shops_object: ObjectArray<Shop> = ObjectArray {
        original: shops_arr.clone(),
        modified: shops_arr.clone(),
        index: shops_index,
    };

    let shop_items_object: ObjectArray<u16> = ObjectArray {
        original: shop_items_arr.clone(),
        modified: shop_items_arr.clone(),
        index: front_index,
    };

    let card_shops_object: ObjectArray<CardShopData> = ObjectArray {
        original: card_shops_arr.clone(),
        modified: card_shops_arr.clone(),
        index: card_shops_index,
    };

    let card_shop_items_object: ObjectArray<u16> = ObjectArray {
        original: card_shop_items_arr.clone(),
        modified: card_shop_items_arr.clone(),
        index: card_shops_items_index,
    };

    let card_pricing_object: ObjectArray<CardPricing> = ObjectArray {
        original: card_pricing_arr.clone(),
        modified: card_pricing_arr.clone(),
        index: card_pricing_index,
    };

    let booster_data_object: ObjectArray<BoosterData> = ObjectArray {
        original: booster_data_arr.clone(),
        modified: booster_data_arr.clone(),
        index: booster_data_index,
    };

    let booster_data_items_object: ObjectArray<u32> = ObjectArray {
        original: booster_data_items.clone(),
        modified: booster_data_items.clone(),
        index: booster_data_items_index,
    };

    let item_shop_data_object: ObjectArray<ItemShopData> = ObjectArray {
        original: item_shop_data_arr.clone(),
        modified: item_shop_data_arr.clone(),
        index: item_shop_data_index,
    };

    let inn_data_object: ObjectArray<InnData> = ObjectArray {
        original: inn_data_arr.clone(),
        modified: inn_data_arr.clone(),
        index: inn_data_index,
    };

    let move_data_object: ObjectArray<MoveData> = ObjectArray {
        original: move_data_arr.clone(),
        modified: move_data_arr.clone(),
        index: move_data_index,
    };

    let dv_cond_object: ObjectArray<DigivolutionConditions> = ObjectArray {
        original: dv_cond_arr,
        modified: dv_cond_copy,
        index: dv_cond_index,
    };

    let map_objects = read_map_objects(
        path,
        &stage_load_data_arr,
        &stage,
        &file_map,
        &sector_offsets,
        &executable,
    )
    .await?;

    let model_objects = read_model_objects(path, executable.to_model_path(), "M").await?;
    let stage_model_objects =
        read_model_objects(path, executable.to_stage_model_path(), "MEFT1").await?;

    Ok(Objects {
        executable,
        file_map,
        iso_project,
        stage,
        cargo_tower_text,
        model_objects,
        stage_model_objects,
        sector_offsets: sector_offsets_object,
        file_sizes: file_sizes_object,
        // overlay_address_pointer: overlay,
        bufs,
        enemy_stats: enemy_stats_object,
        encounters: encounters_object,
        enemy_parties: enemy_parties_object,
        party_exp_bits: party_exp_bits_object,

        parties: parties_object,
        pack_previews: party_previewes_object,

        quest_ranges: quest_ranges_object,
        charisma_reqs: charisma_reqs_object,
        complex_steps: complex_steps_object,

        rookie_data: rookie_data_object,
        digivolution_data: digivolution_data_object,

        shops: shops_object,
        shop_items: shop_items_object,

        card_shops: card_shops_object,
        card_shop_items: card_shop_items_object,
        card_pricing: card_pricing_object,
        booster_data: booster_data_object,
        booster_data_items: booster_data_items_object,
        starting_folder: starting_folder_object,

        item_shop_data: item_shop_data_object,
        inn_data: inn_data_object,
        move_data: move_data_object,
        dv_cond: dv_cond_object,
        map_objects,

        screen_name_mapping,

        text_files,
        items,

        auction_items,

        bits_checks: bits_checks_object,
        bits_adds: bits_adds_object,
        bits_subtracts: bits_subtracts_object,
    })
}

async fn write_map_objects(
    path: &PathBuf,
    objects: &mut Vec<MapObject>,
    stage: &Pointer,
) -> anyhow::Result<()> {
    let rom_name = path
        .file_name()
        .context("Failed to get file name")?
        .to_str()
        .context("Failed to convert to str")?;

    for object in objects {
        let buf = &mut object.buf;

        if let Some(environmentals) = &mut object.environmentals {
            environmentals.write_buf(buf)?;
        }

        if let Some(map_entities) = &mut object.entities {
            rebuild_entities(map_entities, stage);

            map_entities.entities.write_buf(buf)?;
            map_entities.entity_logics.write_buf(buf)?;
            map_entities.scripts_conditions.write_buf(buf)?;
            map_entities.entity_conditions.write_buf(buf)?;
        }

        if let Some(map_color) = &mut object.map_color {
            map_color.write_buf(buf)?;
        }

        for se_obj in &mut object.stage_encounters {
            se_obj.stage_encounters_object.write_buf(buf)?;

            for opt in &mut se_obj.stage_encounter_areas {
                if let Some(area) = opt {
                    area.write_buf(buf)?;
                }
            }

            for opt in &mut se_obj.stage_encounters {
                if let Some(encounter) = opt {
                    encounter.write_buf(buf)?;
                }
            }
        }

        if let Some(stage_overrides) = object.stage_overrides.as_ref() {
            stage_overrides.write_buf(buf)?;
        }

        object.music.write_buf(buf)?;

        object.background_file_index.write_buf(buf)?;

        // write file
        let mut new_file =
            File::create(format!("extract/{}/AAA/PRO/{}", rom_name, object.file_name)).await?;

        new_file.write_all(buf).await?;
    }

    Ok(())
}

pub async fn fix_lba(path: &PathBuf, objects: &mut Objects) -> anyhow::Result<()> {
    let mut new_xml = objects.iso_project.clone();
    new_xml.remove_offsets()?;

    let xml_string = quick_xml::se::to_string(&new_xml)?;

    let xml_path = path
        .file_name()
        .context("failed to get file_name")?
        .to_str()
        .map(|x| format!("extract/{}/new.xml", x))
        .context("failed to convert file name to string")?;

    let mut new_xml = async_std::fs::File::create(xml_path).await?;
    new_xml.write_all(&xml_string.into_bytes()[..]).await?;
    new_xml.sync_all().await?;

    let lba = get_lba(path).await?;

    for i in 0..objects.sector_offsets.modified.len() {
        let offset = objects.sector_offsets.modified[i];

        if offset == 0 {
            continue;
        }

        let file = objects
            .file_map
            .iter()
            .find(|x| x.offs == Some(offset))
            .context("missing file")?;

        let (modified_offset, modified_size) = lba
            .entries
            .iter()
            .find_map(|x| match x {
                Entry::File {
                    name,
                    length,
                    lba,
                    _timecode: _,
                    _bytes: _,
                    _source: _,
                } => match name.split(";").next()? == file.name {
                    true => Some((*lba, *length)),
                    false => None,
                },
                Entry::Xa {
                    name,
                    length,
                    lba,
                    _timecode: _,
                    _bytes: _,
                    _source: _,
                } => match name.split(";").next()? == file.name {
                    true => Some((*lba, *length)),
                    false => None,
                },
                _ => None,
            })
            .context("can't find matching file")?;

        objects.sector_offsets.modified[i] = modified_offset;
        objects.file_sizes.modified[i] = modified_size as u16;
    }

    // write sector offsets
    objects
        .sector_offsets
        .write_buf(&mut objects.bufs.main_buf)?;
    objects.file_sizes.write_buf(&mut objects.bufs.main_buf)?;

    let rom_name = path
        .file_name()
        .context("Failed to get file name")?
        .to_str()
        .context("Failed to convert to str")?;

    let mut new_main_executable = async_std::fs::File::create(format!(
        "extract/{}/{}",
        rom_name,
        objects.executable.as_str()
    ))
    .await?;

    new_main_executable
        .write_all(&objects.bufs.main_buf)
        .await?;

    Ok(())
}

pub async fn write_objects(path: &PathBuf, objects: &mut Objects) -> anyhow::Result<()> {
    objects.enemy_stats.write_buf(&mut objects.bufs.stats_buf)?;
    objects.encounters.write_buf(&mut objects.bufs.map_buf)?;
    objects.parties.write_buf(&mut objects.bufs.main_buf)?;
    objects.rookie_data.write_buf(&mut objects.bufs.main_buf)?;
    objects
        .digivolution_data
        .write_buf(&mut objects.bufs.main_buf)?;
    objects.shop_items.write_buf(&mut objects.bufs.shops_buf)?;
    objects.shops.write_buf(&mut objects.bufs.shops_buf)?;
    objects
        .item_shop_data
        .write_buf(&mut objects.bufs.main_buf)?;
    objects.inn_data.write_buf(&mut objects.bufs.main_buf)?;
    objects
        .card_shops
        .write_buf(&mut objects.bufs.card_shops_buf)?;
    objects
        .card_shop_items
        .write_buf(&mut objects.bufs.card_shops_buf)?;
    objects
        .card_pricing
        .write_buf(&mut objects.bufs.card_shops_buf)?;
    objects
        .booster_data
        .write_buf(&mut objects.bufs.card_shops_buf)?;
    objects
        .booster_data_items
        .write_buf(&mut objects.bufs.card_shops_buf)?;
    objects
        .starting_folder
        .write_buf(&mut objects.bufs.main_buf)?;
    objects.move_data.write_buf(&mut objects.bufs.main_buf)?;
    objects.dv_cond.write_buf(&mut objects.bufs.exp_buf)?;
    objects
        .pack_previews
        .write_buf(&mut objects.bufs.pack_select_buf)?;
    objects.quest_ranges.write_buf(&mut objects.bufs.main_buf)?;
    objects
        .charisma_reqs
        .write_buf(&mut objects.bufs.main_buf)?;
    objects
        .complex_steps
        .write_buf(&mut objects.bufs.main_buf)?;
    objects
        .party_exp_bits
        .write_buf(&mut objects.bufs.exp_buf)?;
    objects.auction_items.write_buf(&mut objects.bufs.map_buf)?;
    objects.bits_checks.write_buf(&mut objects.bufs.main_buf)?;
    objects.bits_adds.write_buf(&mut objects.bufs.main_buf)?;
    objects
        .bits_subtracts
        .write_buf(&mut objects.bufs.main_buf)?;

    let rom_name = path
        .file_name()
        .context("Failed to get file name")?
        .to_str()
        .context("Failed to convert to str")?;

    let mut new_main_executable = File::create(format!(
        "extract/{}/{}",
        rom_name,
        objects.executable.as_str()
    ))
    .await?;

    let mut new_stats =
        File::create(format!("extract/{}/{}", rom_name, dmw3_consts::STATS_FILE)).await?;

    let mut new_shops =
        File::create(format!("extract/{}/{}", rom_name, dmw3_consts::SHOPS_FILE)).await?;

    let mut new_card_shops = File::create(format!(
        "extract/{}/{}",
        rom_name,
        dmw3_consts::CARD_SHOPS_FILE
    ))
    .await?;

    let mut new_exp =
        File::create(format!("extract/{}/{}", rom_name, dmw3_consts::EXP_FILE)).await?;

    let mut new_map =
        File::create(format!("extract/{}/{}", rom_name, dmw3_consts::MAP_FILE)).await?;

    let mut new_pack_select = File::create(format!(
        "extract/{}/{}",
        rom_name,
        dmw3_consts::PACK_SELECT_FILE
    ))
    .await?;

    for sname in objects.executable.text_files().iter() {
        for lang in objects.executable.languages() {
            let text_file = objects
                .text_files
                .get(*sname)
                .context("Failed to get text file")?
                .files
                .get(lang)
                .context("Failed to get language")?;

            let mut new_file =
                File::create(format!("extract/{}/{}", rom_name, lang.to_path(sname))).await?;

            let bytes: Vec<u8> = text_file.file.clone().to_bytes_text();

            new_file.write_all(&bytes).await?
        }
    }

    for lang in objects.executable.languages() {
        let files = objects
            .cargo_tower_text
            .get(lang)
            .context("missing language")?
            .iter()
            .map(|x| x.to_bytes_text())
            .collect::<Vec<_>>();

        let packed = Packed { files };

        let mut new_file = File::create(format!(
            "extract/{}/{}",
            rom_name,
            lang.to_path("SDMG260.BIN")
        ))
        .await?;

        let bytes: Vec<u8> = packed.into();

        new_file.write_all(&bytes).await?
    }

    new_main_executable
        .write_all(&objects.bufs.main_buf)
        .await?;

    new_stats.write_all(&objects.bufs.stats_buf).await?;

    new_shops.write_all(&objects.bufs.shops_buf).await?;

    new_card_shops
        .write_all(&objects.bufs.card_shops_buf)
        .await?;

    new_exp.write_all(&objects.bufs.exp_buf).await?;

    new_map.write_all(&objects.bufs.map_buf).await?;

    new_pack_select
        .write_all(&objects.bufs.pack_select_buf)
        .await?;

    write_map_objects(path, &mut objects.map_objects, &objects.stage).await?;

    write_model_objects(
        path,
        &objects.model_objects,
        objects.executable.to_model_path(),
    )
    .await?;
    write_model_objects(
        path,
        &objects.stage_model_objects,
        objects.executable.to_stage_model_path(),
    )
    .await?;

    Ok(())
}
