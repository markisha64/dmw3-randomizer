use dioxus::prelude::*;

use crate::gui::{checkbox, help, number_field, slider, theme};
use crate::json::{GroupStrategy, MusicPool, Preset, ShopItems};

#[component]
pub fn maps() -> Element {
    let mut state = use_context::<Signal<Preset>>();
    let read_state = state();

    let enabled = read_state.randomizer.maps.enabled;

    let color = read_state.randomizer.maps.color;
    let backgrounds = read_state.randomizer.maps.backgrounds;
    let fight_backgrounds = read_state.randomizer.maps.fight_backgrounds;
    let item_boxes = read_state.randomizer.maps.item_boxes;
    let bits_box_odds = read_state.randomizer.maps.bits_box_odds;
    let bits_box_randomization = read_state.randomizer.maps.bits_box_randomization;
    let bits_box_min = read_state.randomizer.maps.bits_box_min;
    let bits_box_max = read_state.randomizer.maps.bits_box_max;
    let hidden_bits = read_state.randomizer.maps.hidden_bits;
    let ironmon_charisma = read_state.randomizer.maps.ironmon_charisma;
    let inn_prices = read_state.randomizer.maps.inn_prices;
    let min_inn_price = read_state.randomizer.maps.min_inn_price;
    let max_inn_price = read_state.randomizer.maps.max_inn_price;

    let mobius_desert = read_state.randomizer.maps.mobius_desert;
    let mobius_desert_single_exit = read_state.randomizer.maps.mobius_desert_single_exit;
    let mobius_desert_mirror_servers = read_state.randomizer.maps.mobius_desert_mirror_servers;

    let selected_group_strategy = read_state.randomizer.maps.group_strategy;

    let selected = read_state.randomizer.maps.item_boxes_items_only.clone();

    let music = read_state.randomizer.maps.music;
    let selected_music_pool = read_state.randomizer.maps.music_pool.clone();

    let battle_music = read_state.randomizer.maps.battle_music;
    let battle_music_group_strategy = read_state.randomizer.maps.battle_music_group_strategy;
    let selected_battle_music_pool = read_state.randomizer.maps.battle_music_pool.clone();

    let group_help = "None => fully random\nMap => group based on overworld map\nParty => group based on party id";

    rsx! {
        div {
            class: "space-y-3",
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Maps",
                    id: "maps.enabled",
                    checked: enabled,
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.enabled = x;
                    }
                }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Color",
                    id: "maps.color",
                    checked: color,
                    disabled: !enabled,
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.color = x;
                    }
                },
                checkbox::checkbox {
                    label: "Backgrounds",
                    id: "maps.backgrounds",
                    checked: backgrounds,
                    disabled: !enabled,
                    tooltip: "Randomize map colorations (can crash)",
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.backgrounds = x;
                    }
                }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Fight Backgrounds",
                    id: "maps.fight_backgrounds",
                    checked: fight_backgrounds,
                    disabled: !enabled,
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.fight_backgrounds = x;
                    }
                }
                label {
                    r#for: "maps.group_strategy",
                    class: theme::LABEL,
                    "Group Strategy"
                }
                select {
                    id: "maps.group_strategy",
                    class: theme::SELECT,
                    disabled: !enabled || !fight_backgrounds,
                    onchange: move |x: Event<FormData>| {
                        state.write().randomizer.maps.group_strategy = GroupStrategy::from(x.data.value().parse::<u8>().unwrap_or(0));
                    },
                    option {
                        value: "0",
                        selected: selected_group_strategy == GroupStrategy::None,
                        "None"
                    }
                    option {
                        value: "1",
                        selected: selected_group_strategy == GroupStrategy::Map,
                        "Map"
                    }
                    option {
                        value: "2",
                        selected: selected_group_strategy == GroupStrategy::Party,
                        "Party"
                    }
                }
                help::help { text: group_help }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Item boxes",
                    id: "maps.item_boxes",
                    checked: item_boxes,
                    disabled: !enabled,
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.item_boxes = x;
                    }
                }
                label {
                    r#for: "maps.item_boxes_items_only",
                    class: theme::LABEL,
                    "Items"
                }
                select {
                    id: "maps.item_boxes_items_only",
                    class: theme::SELECT,
                    disabled: !enabled || !item_boxes,
                    onchange: move |x: Event<FormData>| {
                        state.write().randomizer.maps.item_boxes_items_only = ShopItems::from(x.data.value().parse::<u8>().unwrap_or(0));
                    },
                    option {
                        value: "0",
                        selected: selected == ShopItems::Buyable,
                        "Buyable"
                    }
                    option {
                        value: "1",
                        selected: selected == ShopItems::Sellable,
                        "Sellable"
                    }
                    option {
                        value: "2",
                        selected: selected == ShopItems::Ironmon,
                        "Ironmon"
                    }
                }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                slider::slider {
                    label: "Bits Box Odds",
                    id: "maps.bits_box_odds",
                    value: bits_box_odds as i64,
                    min: 0,
                    max: 100,
                    disabled: !enabled || !item_boxes,
                    tooltip: "Chance (in percent) for an item box to contain bits",
                    oninput: move |x: Event<FormData>| {
                        let odds = match x.data.value().parse::<i64>() {
                            Ok(odds) => odds.clamp(0, 100),
                            _ => bits_box_odds as i64
                        };

                        state.write().randomizer.maps.bits_box_odds = odds as u8;
                    }
                }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Bits in boxes",
                    id: "maps.bits_box_randomization",
                    checked: bits_box_randomization,
                    disabled: !enabled,
                    tooltip: "Randomize the bits amount in the limited bits box slots",
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.bits_box_randomization = x;
                    }
                }
                number_field::number_field {
                    label: "Min bits",
                    id: "maps.bits_box_min",
                    min: 0,
                    max: 999_999,
                    value: bits_box_min as i64,
                    disabled: !enabled || !bits_box_randomization,
                    onchange: move |x: i64| {
                        state.write().randomizer.maps.bits_box_min = x as u32;
                    }
                }
                number_field::number_field {
                    label: "Max bits",
                    id: "maps.bits_box_max",
                    min: 0,
                    max: 999_999,
                    value: bits_box_max as i64,
                    disabled: !enabled || !bits_box_randomization,
                    onchange: move |x: i64| {
                        state.write().randomizer.maps.bits_box_max = x as u32;
                    }
                }
                checkbox::checkbox {
                    label: "Hidden bits",
                    id: "maps.hidden_bits",
                    checked: hidden_bits,
                    disabled: !enabled || !bits_box_randomization,
                    tooltip: "Also randomize the two hidden bits amounts and their messages",
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.hidden_bits = x;
                    }
                }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Ironmon charisma",
                    id: "maps.ironmon_charisma",
                    checked: ironmon_charisma,
                    disabled: !enabled,
                    tooltip: "Custom charisma values meant for ironmon",
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.ironmon_charisma = x;
                    }
                }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Inn prices",
                    id: "maps.inn_prices",
                    checked: inn_prices,
                    disabled: !enabled,
                    tooltip: "Randomize the price of every inn",
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.inn_prices = x;
                    }
                }
                number_field::number_field {
                    label: "Min price",
                    id: "maps.min_inn_price",
                    min: 0,
                    max: max_inn_price as i64,
                    value: min_inn_price as i64,
                    disabled: !enabled || !inn_prices,
                    onchange: move |x: i64| {
                        state.write().randomizer.maps.min_inn_price = x as i16;
                    }
                }
                number_field::number_field {
                    label: "Max price",
                    id: "maps.max_inn_price",
                    min: min_inn_price as i64,
                    max: 32767,
                    value: max_inn_price as i64,
                    disabled: !enabled || !inn_prices,
                    onchange: move |x: i64| {
                        state.write().randomizer.maps.max_inn_price = x as i16;
                    }
                }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Music",
                    id: "maps.randomize_music",
                    checked: music,
                    disabled: !enabled,
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.music = x;
                    }
                }
                label {
                    r#for: "maps.music_pool",
                    class: theme::LABEL,
                    "Music Pool"
                }
                select {
                    id: "maps.music_pool",
                    class: theme::SELECT,
                    disabled: !enabled,
                    onchange: move |x: Event<FormData>| {
                        state.write().randomizer.maps.music_pool = MusicPool::from(x.data.value().parse::<u8>().unwrap_or(0));
                    },
                    option {
                        value: "0",
                        selected: selected_music_pool == MusicPool::Overworld,
                        "Overworld"
                    }
                    option {
                        value: "1",
                        selected: selected_music_pool == MusicPool::Battle,
                        "Battle"
                    }
                    option {
                        value: "2",
                        selected: selected_music_pool == MusicPool::Both,
                        "Both"
                    }
                }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Battle Music",
                    id: "maps.randomize_battle_music",
                    checked: battle_music,
                    disabled: !enabled,
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.battle_music = x;
                    }
                }
                label {
                    r#for: "maps.battle_music_pool",
                    class: theme::LABEL,
                    "Music Pool"
                }
                select {
                    id: "maps.battle_music_pool",
                    class: theme::SELECT,
                    disabled: !enabled,
                    onchange: move |x: Event<FormData>| {
                        state.write().randomizer.maps.battle_music_pool = MusicPool::from(x.data.value().parse::<u8>().unwrap_or(0));
                    },
                    option {
                        value: "0",
                        selected: selected_battle_music_pool == MusicPool::Overworld,
                        "Overworld"
                    }
                    option {
                        value: "1",
                        selected: selected_battle_music_pool == MusicPool::Battle,
                        "Battle"
                    }
                    option {
                        value: "2",
                        selected: selected_battle_music_pool == MusicPool::Both,
                        "Both"
                    }
                }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                label {
                    r#for: "maps.battle_music_group_strategy",
                    class: theme::LABEL,
                    "Group Strategy"
                }
                select {
                    id: "maps.battle_music_group_strategy",
                    class: theme::SELECT,
                    disabled: !enabled || !battle_music,
                    onchange: move |x: Event<FormData>| {
                        state.write().randomizer.maps.battle_music_group_strategy = GroupStrategy::from(x.data.value().parse::<u8>().unwrap_or(0));
                    },
                    option {
                        value: "0",
                        selected: battle_music_group_strategy == GroupStrategy::None,
                        "None"
                    }
                    option {
                        value: "1",
                        selected: battle_music_group_strategy == GroupStrategy::Map,
                        "Map"
                    }
                    option {
                        value: "2",
                        selected: battle_music_group_strategy == GroupStrategy::Party,
                        "Party"
                    }
                }
                help::help { text: group_help }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Mobius Desert",
                    id: "maps.randomize_mobius_desert",
                    checked: mobius_desert,
                    disabled: !enabled,
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.mobius_desert = x;
                    }
                }
            }
            div {
                class: "flex flex-wrap items-center gap-x-5 gap-y-2",
                checkbox::checkbox {
                    label: "Single Exit",
                    id: "maps.randomize_mobius_desert_single_exit",
                    checked: mobius_desert_single_exit,
                    disabled: !enabled || !mobius_desert,
                    tooltip: "Usually there are 4 exits back to S Noise Desert",
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.mobius_desert_single_exit = x;
                    }
                }
                checkbox::checkbox {
                    label: "Mirror Servers",
                    id: "maps.randomize_mobius_desert_mirror_servers",
                    checked: mobius_desert_mirror_servers,
                    disabled: !enabled || !mobius_desert,
                    onchange: move |x: bool| {
                        state.write().randomizer.maps.mobius_desert_mirror_servers = x;
                    }
                }
            }
        }
    }
}
