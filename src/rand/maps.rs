use std::collections::{HashMap, HashSet};

use crate::{
    json::{GroupStrategy, Maps, MusicPool},
    lang::Language,
    objects::{ObjectArray, StageOverridesObject, TextFileGroup},
    rand::{shops::shoppable, Objects},
    util::{self, shuffle, uniform_random_vector, unique_vec},
};
use anyhow::{anyhow, Context};
use dmw3_structs::{ComplexScriptConditionStep, ScriptConditionStep, ScriptConditionType};
use rand_xoshiro::rand_core::RngCore;
use rand_xoshiro::Xoshiro256StarStar;

use crate::json::Randomizer;

const HIDDEN_BITS_1_INDEX: usize = 1;
const HIDDEN_BITS_2_INDEX: usize = 7;

pub fn type_script_add_item(condition_type: ScriptConditionType) -> bool {
    matches!(condition_type, dmw3_structs::ScriptConditionType::Item(_))
}

pub fn type_script_add_bits(
    condition_type: ScriptConditionType,
    value: u16,
    complex_steps: &ObjectArray<ComplexScriptConditionStep>,
) -> Option<u8> {
    match condition_type {
        ScriptConditionType::Complex => complex_steps.modified.iter().find_map(|x| {
            let cs_op = x.operation_and_type & 0b00001111;
            let cs_type = x.operation_and_type & 0b11110000;

            (x.id == value as u8 && cs_type == 32 && cs_op == 1).then_some(x.value)
        }),
        _ => None,
    }
}

pub fn patch(
    preset: &Randomizer,
    objects: &mut Objects,
    rng: &mut Xoshiro256StarStar,
) -> anyhow::Result<()> {
    let maps = &preset.maps;

    if maps.color {
        color(objects, rng);
    }

    if maps.backgrounds {
        backgrounds(preset, objects, rng)?;
    }

    if maps.item_boxes {
        item_boxes(preset, objects, rng)?;
    }

    if maps.bits_box_randomization {
        randomize_bits_box_amounts(maps, objects, rng);

        if maps.hidden_bits {
            update_hidden_bits_text(objects)?;
        }
    }

    if maps.item_boxes || maps.bits_box_randomization {
        item_box_conversations(preset, objects)?;
    }

    if maps.inn_prices {
        randomize_inn_prices(maps, objects, rng);
    }

    if maps.fight_backgrounds {
        random_fight_backgrounds(preset, objects, rng);
    }

    if maps.ironmon_charisma {
        ironmon_charisma(objects);
    }

    if maps.music {
        music(objects, preset, rng)?;
    }

    if maps.battle_music {
        battle_music(objects, preset, rng)?;
    }

    if maps.mobius_desert {
        random_mobius_desert(objects, preset, rng)?;
    }

    Ok(())
}

fn random_fight_backgrounds_ungrouped(objects: &mut Objects, rng: &mut Xoshiro256StarStar) {
    for map in &mut objects.map_objects {
        for se_obj in &mut map.stage_encounters {
            for opt in &mut se_obj.stage_encounters {
                if let Some(encounters_obj) = opt {
                    for encounter in &mut encounters_obj.modified {
                        encounter.stage = rng.next_u32() % 0x39;
                    }
                }
            }
        }
    }
}

fn random_fight_backgrounds_grouped(
    preset: &Randomizer,
    objects: &mut Objects,
    rng: &mut Xoshiro256StarStar,
) {
    let mut generated = HashMap::new();

    for map in &mut objects.map_objects {
        for se_obj in &mut map.stage_encounters {
            for opt in &mut se_obj.stage_encounters {
                if let Some(encounters_obj) = opt {
                    for encounter in &mut encounters_obj.modified {
                        encounter.stage = match generated.get(&encounter.team_id) {
                            Some(x) => *x,
                            None => {
                                let nv = rng.next_u32() % 0x39;

                                generated.insert(encounter.team_id, nv);

                                nv
                            }
                        };
                    }
                }
            }
        }

        if preset.maps.group_strategy == GroupStrategy::Map {
            generated.clear();
        }
    }
}

fn random_fight_backgrounds(
    preset: &Randomizer,
    objects: &mut Objects,
    rng: &mut Xoshiro256StarStar,
) {
    if preset.maps.group_strategy == GroupStrategy::None {
        random_fight_backgrounds_ungrouped(objects, rng);
    } else {
        random_fight_backgrounds_grouped(preset, objects, rng);
    }
}

fn color(objects: &mut Objects, rng: &mut Xoshiro256StarStar) {
    for map in &mut objects.map_objects {
        if let Some(color_object) = &mut map.map_color {
            color_object.modified.red = (rng.next_u64() % 256) as u8;
            color_object.modified.green = (rng.next_u64() % 256) as u8;
            color_object.modified.blue = (rng.next_u64() % 256) as u8;
        }
    }
}

fn backgrounds(
    preset: &Randomizer,
    objects: &mut Objects,
    rng: &mut Xoshiro256StarStar,
) -> anyhow::Result<()> {
    let possible_arr = unique_vec(
        objects
            .map_objects
            .iter()
            .map(|x| x.background_file_index.original),
    );

    let maps_with_bgs = objects.map_objects.len();

    let mut shuffled_bgs =
        util::uniform_random_vector(&possible_arr, maps_with_bgs, preset.shuffles, rng);

    for map in &mut objects.map_objects {
        map.background_file_index.modified = shuffled_bgs.pop().context("no bgs left")?;
    }

    Ok(())
}

fn item_boxes(
    preset: &Randomizer,
    objects: &mut Objects,
    rng: &mut Xoshiro256StarStar,
) -> anyhow::Result<()> {
    let pool: Vec<_> = shoppable(objects, &preset.maps.item_boxes_items_only)
        .into_iter()
        .collect();

    let bits_steps: Vec<u16> = objects
        .complex_steps
        .modified
        .iter()
        .filter(|x| {
            let cs_op = x.operation_and_type & 0b00001111;
            let cs_type = x.operation_and_type & 0b11110000;

            cs_type == 32 && cs_op == 1
        })
        .map(|x| x.id as u16)
        .collect();

    let odds = preset.maps.bits_box_odds;

    for map in &mut objects.map_objects {
        if let Some(entities) = &mut map.entities {
            for mapped_entity in &mut entities.mapped {
                if !dmw3_consts::ITEM_BOX_SPRITES.contains(&mapped_entity.data.sprite)
                    || mapped_entity.logics.is_empty()
                {
                    continue;
                }

                for logic in &mut mapped_entity.logics {
                    if logic.conversation == 0 {
                        break;
                    }

                    for script in &mut logic.scripts {
                        let (value, condition_type, _) = match script {
                            ScriptConditionStep::Step {
                                value,
                                condition_type,
                                flag,
                            } => (value, condition_type, flag),
                            ScriptConditionStep::EndStep => {
                                unreachable!("EndStep shouldn't be in mapped")
                            }
                        };

                        if !type_script_add_item(*condition_type)
                            && type_script_add_bits(*condition_type, *value, &objects.complex_steps)
                                .is_none()
                        {
                            continue;
                        }

                        let make_bits = odds > 0
                            && rng.next_u64() % 100 < odds as u64
                            && !bits_steps.is_empty();

                        if make_bits {
                            *condition_type = ScriptConditionType::Complex;
                            *value =
                                bits_steps[(rng.next_u64() % bits_steps.len() as u64) as usize];
                        } else {
                            *condition_type = ScriptConditionType::Item(130);
                            *value = pool[(rng.next_u64() % pool.len() as u64) as usize];
                        }

                        break;
                    }
                }
            }
        }
    }

    Ok(())
}

fn randomize_inn_prices(maps: &Maps, objects: &mut Objects, rng: &mut Xoshiro256StarStar) {
    let (min, max) = match maps.min_inn_price <= maps.max_inn_price {
        true => (maps.min_inn_price, maps.max_inn_price),
        false => (maps.max_inn_price, maps.min_inn_price),
    };
    let range = (max as i32 - min as i32 + 1) as u64;

    for inn_data in &mut objects.inn_data.modified {
        inn_data.price = (min as i32 + (rng.next_u64() % range) as i32) as i16;
    }
}

fn item_box_conversations(preset: &Randomizer, objects: &mut Objects) -> anyhow::Result<()> {
    let maps = &preset.maps;

    for map in &mut objects.map_objects {
        if let Some(entities) = &mut map.entities {
            for mapped_entity in &mut entities.mapped {
                if !dmw3_consts::ITEM_BOX_SPRITES.contains(&mapped_entity.data.sprite)
                    || mapped_entity.logics.is_empty()
                {
                    continue;
                }

                for logic in &mut mapped_entity.logics {
                    if logic.conversation == 0 {
                        break;
                    }

                    for script in &mut logic.scripts {
                        let (value, condition_type, _) = match script {
                            ScriptConditionStep::Step {
                                value,
                                condition_type,
                                flag,
                            } => (value, condition_type, flag),
                            ScriptConditionStep::EndStep => {
                                unreachable!("EndStep shouldn't be in mapped")
                            }
                        };

                        let bits_index =
                            type_script_add_bits(*condition_type, *value, &objects.complex_steps);

                        let (key, bits, texts) = if let Some(index) = bits_index {
                            let index = index as usize;

                            let amount = *objects
                                .bits_adds
                                .modified
                                .get(index)
                                .context("missing bits add amount")?;

                            let texts = objects
                                .executable
                                .languages()
                                .iter()
                                .map(|lang| {
                                    (
                                        *lang,
                                        lang.to_received_bits(amount.min(u16::MAX as u32) as u16),
                                    )
                                })
                                .collect::<Vec<_>>();

                            (index as u16, true, texts)
                        } else if maps.item_boxes && type_script_add_item(*condition_type) {
                            let item = *value;

                            let texts = objects
                                .items
                                .files
                                .iter()
                                .map(|(lang, file)| {
                                    (
                                        *lang,
                                        lang.to_received_item(
                                            file.file.files[item as usize].clone(),
                                        ),
                                    )
                                })
                                .collect::<Vec<_>>();

                            (item, false, texts)
                        } else {
                            continue;
                        };

                        overwrite_conversation(
                            &mut objects.text_files,
                            &objects.file_map,
                            &objects.sector_offsets.original,
                            map.talk_file,
                            &mut logic.conversation,
                            key,
                            &texts,
                            bits,
                        )?;

                        break;
                    }
                }
            }
        }
    }

    Ok(())
}

fn randomize_bits_box_amounts(maps: &Maps, objects: &mut Objects, rng: &mut Xoshiro256StarStar) {
    let (min, max) = match maps.bits_box_min <= maps.bits_box_max {
        true => (maps.bits_box_min, maps.bits_box_max),
        false => (maps.bits_box_max, maps.bits_box_min),
    };
    let range = (max - min) as u64 + 1;

    for (index, amount) in objects.bits_adds.modified.iter_mut().enumerate() {
        // Hidden bits are only randomized when explicitly enabled.
        if !maps.hidden_bits && is_hidden_bits_amount(index) {
            continue;
        }

        *amount = min + (rng.next_u64() % range) as u32;
    }
}

fn is_hidden_bits_amount(index: usize) -> bool {
    matches!(index, HIDDEN_BITS_1_INDEX | HIDDEN_BITS_2_INDEX)
}

fn update_hidden_bits_conversation(
    objects: &mut Objects,
    group_name: &str,
    conversation: usize,
    bits_index: usize,
    make_text: impl Fn(&Language, u32) -> Vec<u8>,
) -> anyhow::Result<()> {
    let amount = *objects
        .bits_adds
        .modified
        .get(bits_index)
        .with_context(|| format!("missing bits amount at index {bits_index}"))?;

    let Some(group) = objects.text_files.get_mut(group_name) else {
        return Ok(());
    };

    for (lang, text_file) in &mut group.files {
        if let Some(text) = text_file.file.files.get_mut(conversation) {
            *text = make_text(lang, amount);
        }
    }

    Ok(())
}

fn update_hidden_bits_text(objects: &mut Objects) -> anyhow::Result<()> {
    // Hidden bits #1: TALK05, conversation 6, amount at bits add index 1.
    update_hidden_bits_conversation(
        objects,
        "STALK05.BIN",
        6,
        HIDDEN_BITS_1_INDEX,
        |lang, bits| lang.to_hidden_bits_1(bits),
    )?;

    // Hidden bits #2: TALK08, conversation 47, amount at bits add index 7.
    update_hidden_bits_conversation(
        objects,
        "STALK08.BIN",
        47,
        HIDDEN_BITS_2_INDEX,
        |lang, bits| lang.to_hidden_bits_2(bits),
    )?;

    Ok(())
}

fn overwrite_conversation(
    text_files: &mut HashMap<String, TextFileGroup>,
    file_map: &[crate::mkpsxiso::File],
    sector_offsets: &[u32],
    talk_file: u16,
    conversation: &mut usize,
    key: u16,
    texts: &[(Language, Vec<u8>)],
    bits: bool,
) -> anyhow::Result<()> {
    let real_file = file_map
        .iter()
        .find(|x| x.offs == Some(sector_offsets[talk_file as usize]))
        .context("failed to find real file")?;

    let sname = &real_file.name[1..];

    let group = text_files.get_mut(sname).context("failed to get mut")?;

    let mapped = match bits {
        true => &group.mapped_bits,
        false => &group.mapped_items,
    };

    // already exists (rare)
    if let Some(idx) = mapped.get(&key) {
        *conversation = *idx as usize;

        return Ok(());
    }

    let language = group
        .files
        .keys()
        .next()
        .copied()
        .context("text file with no languages")?;

    let append_idx = group
        .files
        .get(&language)
        .context("missing lang")?
        .file
        .files
        .len();

    if group.overwritten.contains(&(*conversation as u32)) {
        // index already overwritten
        for (lang, talk_file) in &mut group.files {
            let text = texts
                .iter()
                .find(|(text_lang, _)| text_lang == lang)
                .context("missing text for lang")?
                .1
                .clone();

            talk_file.file.files.push(text);
        }

        *conversation = append_idx;

        let mapped = match bits {
            true => &mut group.mapped_bits,
            false => &mut group.mapped_items,
        };

        mapped.insert(key, append_idx as u16);
    } else {
        // index is safe for overwrite
        for (lang, talk_file) in &mut group.files {
            let text = texts
                .iter()
                .find(|(text_lang, _)| text_lang == lang)
                .context("missing text for lang")?
                .1
                .clone();

            talk_file.file.files[*conversation] = text;
        }

        group.overwritten.insert(*conversation as u32);

        let mapped = match bits {
            true => &mut group.mapped_bits,
            false => &mut group.mapped_items,
        };

        mapped.insert(key, *conversation as u16);
    }

    Ok(())
}

fn ironmon_charisma(objects: &mut Objects) {
    // objects.charisma_reqs.modified = vec![
    // 1, 150, 210, 285, 378, 492, 630, 795, 990, 1218, 1482, 1785, 2049, 2277, 2472,
    // ];
    objects.charisma_reqs.modified = vec![1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];
}

pub fn music_pool(objects: &mut Objects, music_pool: MusicPool) -> Vec<(u16, u16)> {
    let mut pool = Vec::new();

    for map_object in &mut objects.map_objects {
        if music_pool != MusicPool::Battle {
            for music_set in &mut map_object.music.original {
                pool.push((music_set.sep_track, music_set.sep_file));
            }
        }

        if music_pool != MusicPool::Overworld {
            for se_obj in &mut map_object.stage_encounters {
                for opt in &mut se_obj.stage_encounters {
                    if let Some(encounters_obj) = opt {
                        for encounter in &mut encounters_obj.original {
                            if encounter.team_id != 0 {
                                let sep_file = (encounter.music >> 16) as u16;
                                let sep_track = (encounter.music >> 18) as u16 & 0x7f;

                                pool.push((sep_track, sep_file));
                            }
                        }
                    }
                }
            }
        }
    }

    unique_vec(pool)
}

fn music(
    objects: &mut Objects,
    preset: &Randomizer,
    rng: &mut Xoshiro256StarStar,
) -> anyhow::Result<()> {
    let mut pool = music_pool(objects, preset.maps.music_pool);

    let pool_len = objects
        .map_objects
        .iter()
        .fold(0, |pv, cv| pv + cv.music.original.len());

    let mut randomized = uniform_random_vector(&mut pool, pool_len, preset.shuffles, rng);

    for map_object in &mut objects.map_objects {
        for music_set in &mut map_object.music.modified {
            let (sep_track, sep_file) = randomized.pop().context("missing seps")?;

            music_set.sep_track = sep_track;
            music_set.sep_file = sep_file;
        }
    }

    Ok(())
}

fn battle_music_ungrouped(
    preset: &Randomizer,
    objects: &mut Objects,
    rng: &mut Xoshiro256StarStar,
) -> anyhow::Result<()> {
    let pool = music_pool(objects, preset.maps.battle_music_pool);

    let pool_len = objects.map_objects.iter().fold(0, |pv, cv| {
        pv + cv.stage_encounters.iter().fold(0, |pv_se, cv| {
            pv_se
                + cv.stage_encounters.iter().fold(0, |pv_e, cv| {
                    if cv.is_some() {
                        return pv_e + 1;
                    }

                    pv_e
                })
        })
    });

    let mut randomized = uniform_random_vector(&pool, pool_len, preset.shuffles, rng);

    for map in &mut objects.map_objects {
        for se_obj in &mut map.stage_encounters {
            for opt in &mut se_obj.stage_encounters {
                if let Some(encounters_obj) = opt {
                    for encounter in &mut encounters_obj.modified {
                        let (_, sep_file) = randomized.pop().context("missing music")?;

                        encounter.music = (sep_file as u32) << 16;
                    }
                }
            }
        }
    }

    Ok(())
}

fn battle_music_grouped(preset: &Randomizer, objects: &mut Objects, rng: &mut Xoshiro256StarStar) {
    let mut generated = HashMap::new();

    let pool = music_pool(objects, preset.maps.battle_music_pool);
    let pool_len = pool.len() as u32;

    for map in &mut objects.map_objects {
        for se_obj in &mut map.stage_encounters {
            for opt in &mut se_obj.stage_encounters {
                if let Some(encounters_obj) = opt {
                    for encounter in &mut encounters_obj.modified {
                        encounter.music = match generated.get(&encounter.team_id) {
                            Some(x) => *x,
                            None => {
                                let nv = rng.next_u32() % pool_len;
                                let (_, sep_file) = pool[nv as usize];

                                let music = (sep_file as u32) << 16;

                                generated.insert(encounter.team_id, music);

                                music
                            }
                        };
                    }
                }
            }
        }

        if preset.maps.group_strategy == GroupStrategy::Map {
            generated.clear();
        }
    }
}

fn battle_music(
    objects: &mut Objects,
    preset: &Randomizer,
    rng: &mut Xoshiro256StarStar,
) -> anyhow::Result<()> {
    if preset.maps.battle_music_group_strategy == GroupStrategy::None {
        battle_music_ungrouped(preset, objects, rng)?;
    } else {
        battle_music_grouped(preset, objects, rng);
    }

    Ok(())
}

#[derive(Debug, Default)]
struct Gates {
    north: Vec<(i16, i16)>,
    east: Vec<(i16, i16)>,
    south: Vec<(i16, i16)>,
    west: Vec<(i16, i16)>,
}

impl Gates {
    fn arr_from_direction(&mut self, direction: u16) -> &mut Vec<(i16, i16)> {
        match direction {
            5 => &mut self.east,
            7 => &mut self.south,
            1 => &mut self.west,
            _ => &mut self.north,
        }
    }

    fn shuffle_all(&mut self, shuffles: u8, rng: &mut Xoshiro256StarStar) {
        shuffle(&mut self.north, shuffles, rng);
        shuffle(&mut self.east, shuffles, rng);
        shuffle(&mut self.south, shuffles, rng);
        shuffle(&mut self.west, shuffles, rng);
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Copy, Clone, Debug)]
enum Gate {
    Reserved,
    Empty,
    To((i16, i16)),
}

#[derive(Clone, Debug, Copy)]
struct Node {
    id: (i16, i16),
    north: Gate,
    east: Gate,
    south: Gate,
    west: Gate,
}

impl Node {
    fn gate_from_direction(&mut self, direction: u16) -> &mut Gate {
        match direction {
            5 => &mut self.east,
            7 => &mut self.south,
            1 => &mut self.west,
            3 => &mut self.north,
            _ => &mut self.north,
        }
    }

    fn get_empty(&self) -> Vec<u16> {
        let mut rv = Vec::new();

        if self.east == Gate::Empty {
            rv.push(5);
        }

        if self.south == Gate::Empty {
            rv.push(7);
        }

        if self.west == Gate::Empty {
            rv.push(1);
        }

        if self.north == Gate::Empty {
            rv.push(3);
        }

        rv
    }
}

struct MobiusState {
    gates: Gates,
    nodes: Vec<Node>,
    node_index: HashMap<(i16, i16), usize>,
    visited: HashSet<(i16, i16)>,
}

impl MobiusState {
    fn new() -> Self {
        Self {
            gates: Gates::default(),
            nodes: Vec::new(),
            node_index: HashMap::new(),
            visited: HashSet::new(),
        }
    }

    fn insert_node(&mut self, node: Node) {
        let idx = self.nodes.len();
        self.node_index.insert(node.id, idx);
        self.nodes.push(node);
    }

    fn find_node(&self, id: (i16, i16)) -> Option<Node> {
        self.node_index.get(&id).map(|&i| self.nodes[i])
    }

    fn find_node_mut(&mut self, id: (i16, i16)) -> Option<&mut Node> {
        self.node_index
            .get(&id)
            .copied()
            .map(|i| &mut self.nodes[i])
    }

    fn update_node(&mut self, node: Node) -> anyhow::Result<()> {
        let &i = self.node_index.get(&node.id).context("node not found")?;
        self.nodes[i] = node;
        Ok(())
    }

    fn random_node_id(&self, rng: &mut Xoshiro256StarStar) -> (i16, i16) {
        self.nodes[(rng.next_u32() as usize) % self.nodes.len()].id
    }
}

fn build_mobius_state(
    overrides: &StageOverridesObject,
    mirage_id: u16,
    s_noise_id: u16,
    preset: &Randomizer,
) -> MobiusState {
    let mut state = MobiusState::new();

    for (i, stage_override) in overrides.stage_overrides.iter().enumerate() {
        let var1 = stage_override.original.var1;
        let var2 = stage_override.original.var2;

        if var1 == 0 && var2 == 0 {
            continue;
        }

        let mut node = Node {
            id: (var1, var2),
            north: Gate::Empty,
            east: Gate::Empty,
            south: Gate::Empty,
            west: Gate::Empty,
        };

        for env_override in &overrides.environmental_overrides[i] {
            let direction = env_override.original.next_stage_direction;
            let stage_id = env_override.original.next_stage_id;

            if stage_id == mirage_id {
                // Mirage Tower always unmoved
                *node.gate_from_direction(direction) = Gate::Reserved;
            } else if stage_id == s_noise_id && !preset.maps.mobius_desert_single_exit {
                // If S Noise Desert and single exit disabled
                *node.gate_from_direction(direction) = Gate::Reserved;
            } else {
                // Otherwise add gate
                state.gates.arr_from_direction(direction).push((var1, var2));
            }
        }

        state.insert_node(node);
    }

    state
}

fn apply_node_gates(
    overrides: &mut StageOverridesObject,
    state: &mut MobiusState,
    opposite_id: u16,
) -> anyhow::Result<()> {
    for i in 0..overrides.stage_overrides.len() {
        let var1 = overrides.stage_overrides[i].original.var1;
        let var2 = overrides.stage_overrides[i].original.var2;

        if var1 == 0 && var2 == 0 {
            continue;
        }

        let node = state.find_node_mut((var1, var2)).context("missing node")?;

        for env_override in &mut overrides.environmental_overrides[i] {
            if let Gate::To((v1, v2)) =
                node.gate_from_direction(env_override.original.next_stage_direction)
            {
                env_override.modified.var1 = *v1;
                env_override.modified.var2 = *v2;
                env_override.modified.next_stage_id = opposite_id;
            }
        }
    }

    Ok(())
}

fn traverse(
    mut node: Node,
    own: &mut MobiusState,
    other: &mut MobiusState,
    rng: &mut Xoshiro256StarStar,
    shuffles: u8,
) -> anyhow::Result<()> {
    own.visited.insert(node.id);

    loop {
        let mut empty = node.get_empty();

        shuffle(&mut empty, shuffles, rng);

        let Some(&direction) = empty.last() else {
            break;
        };

        let opposite = (direction + 4) % 8;

        let gates = own.gates.arr_from_direction(direction);
        let idx = gates
            .iter()
            .position(|&x| x == node.id)
            .context("failed to find gate")?;
        gates.remove(idx);

        let (next_id, double_connect) = match other.gates.arr_from_direction(opposite).pop() {
            Some(id) => (id, true),
            None => (other.random_node_id(rng), false),
        };

        *node.gate_from_direction(direction) = Gate::To(next_id);

        if double_connect {
            *other
                .find_node_mut(next_id)
                .context("missing gate non random")?
                .gate_from_direction(opposite) = Gate::To(node.id);
        }

        own.update_node(node)?;

        if !other.visited.contains(&next_id) {
            let next_node = other.find_node(next_id).context("next node not found")?;
            traverse(next_node, other, own, rng, shuffles)?;

            node = own.find_node(node.id).context("own node not found")?;
        }
    }

    Ok(())
}

fn random_mobius_desert_helper(
    objects: &mut Objects,
    preset: &Randomizer,
    rng: &mut Xoshiro256StarStar,
    mobius_1_id: u16,
    mobius_2_id: u16,
    mirage_id: u16,
    s_noise_id: u16,
) -> anyhow::Result<()> {
    let m1_overrides = objects
        .map_objects
        .iter()
        .find(|x| x.stage_id == mobius_1_id)
        .context("failed to find mobius 1")?
        .stage_overrides
        .as_ref()
        .context("no stage overrides")?;

    let m2_overrides = objects
        .map_objects
        .iter()
        .find(|x| x.stage_id == mobius_2_id)
        .context("failed to find mobius 2")?
        .stage_overrides
        .as_ref()
        .context("no stage overrides")?;

    let mut m1 = build_mobius_state(m1_overrides, mirage_id, s_noise_id, preset);
    let mut m2 = build_mobius_state(m2_overrides, mirage_id, s_noise_id, preset);

    if preset.maps.mobius_desert_single_exit {
        m1.find_node_mut((1, 1))
            .context("missing mobius entrance")?
            .east = Gate::Reserved;

        let idx = m1
            .gates
            .east
            .iter()
            .position(|x| *x == (1, 1))
            .context("missing inserted gate")?;

        m1.gates.east.remove(idx);
    }

    m1.gates.shuffle_all(preset.shuffles, rng);
    m2.gates.shuffle_all(preset.shuffles, rng);

    let entrance = m1.find_node((1, 1)).context("missing mobius entrance")?;
    traverse(entrance, &mut m1, &mut m2, rng, preset.shuffles)?;

    let m1_overrides = objects
        .map_objects
        .iter_mut()
        .find(|x| x.stage_id == mobius_1_id)
        .context("failed to find mobius 1")?
        .stage_overrides
        .as_mut()
        .context("no stage overrides")?;

    apply_node_gates(m1_overrides, &mut m1, mobius_2_id)?;

    let m2_overrides = objects
        .map_objects
        .iter_mut()
        .find(|x| x.stage_id == mobius_2_id)
        .context("failed to find mobius 2")?
        .stage_overrides
        .as_mut()
        .context("no stage overrides")?;

    apply_node_gates(m2_overrides, &mut m2, mobius_1_id)?;

    Ok(())
}

fn random_mobius_desert(
    objects: &mut Objects,
    preset: &Randomizer,
    rng: &mut Xoshiro256StarStar,
) -> anyhow::Result<()> {
    let id_map = objects
        .map_objects
        .iter()
        .filter(|x| {
            vec![
                "WSTAG635.PRO".to_string(), // mobius 1 asuka
                "WSTAG636.PRO".to_string(), // mobius 1 amaterasu
                "WSTAG640.PRO".to_string(), // mobius 2 asuka
                "WSTAG641.PRO".to_string(), // mobius 2 amaterasu
                "WSTAG630.PRO".to_string(), // s noise 1 asuka
                "WSTAG631.PRO".to_string(), // s noise 1 amaterasu
                "WSTAG645.PRO".to_string(), // mirage tower 1 asuka
                "WSTAG646.PRO".to_string(), // mirage tower 1 amaterasu
            ]
            .contains(&x.file_name)
        })
        .map(|x| (x.file_name.clone(), x.stage_id))
        .collect::<HashMap<String, u16>>();

    if id_map.len() != 8 {
        return Err(anyhow!("missing map objects"));
    }

    let mut nrng = rng.clone();

    // asuka
    random_mobius_desert_helper(
        objects,
        preset,
        match preset.maps.mobius_desert_mirror_servers {
            true => &mut nrng,
            _ => &mut *rng,
        },
        id_map["WSTAG635.PRO"],
        id_map["WSTAG640.PRO"],
        id_map["WSTAG645.PRO"],
        id_map["WSTAG630.PRO"],
    )?;

    // amaterasu
    random_mobius_desert_helper(
        objects,
        preset,
        rng,
        id_map["WSTAG636.PRO"],
        id_map["WSTAG641.PRO"],
        id_map["WSTAG646.PRO"],
        id_map["WSTAG631.PRO"],
    )?;

    Ok(())
}
