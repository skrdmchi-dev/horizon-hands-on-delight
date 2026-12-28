//! Farmer's Delight board-assembled dishes (Hands-On Delight cutting board assembly).

pub(crate) struct DishRecipe {
    pub result: &'static str,
    pub count: u32,
    pub base: &'static str,
    pub additions: &'static [&'static [&'static str]],
}

const CABBAGE: &[&str] = &["farmersdelight:cabbage", "farmersdelight:cabbage_leaf"];
const TOMATO: &[&str] = &["farmersdelight:tomato"];
const ONION: &[&str] = &["farmersdelight:onion"];
const CARROT: &[&str] = &["minecraft:carrot"];
const BREAD: &[&str] = &["minecraft:bread"];
const COOKED_CHICKEN: &[&str] = &["minecraft:cooked_chicken", "farmersdelight:cooked_chicken_cuts"];
const COOKED_BEEF: &[&str] = &["minecraft:cooked_beef", "farmersdelight:beef_patty"];
const COOKED_BACON: &[&str] = &["farmersdelight:cooked_bacon"];
const COOKED_MUTTON: &[&str] = &["minecraft:cooked_mutton", "farmersdelight:cooked_mutton_chops"];
const FRIED_EGG: &[&str] = &["farmersdelight:fried_egg"];
const COOKED_RICE: &[&str] = &["farmersdelight:cooked_rice"];
const MILK: &[&str] = &["minecraft:milk_bucket", "farmersdelight:milk_bottle"];
const APPLE: &[&str] = &["minecraft:apple"];
const MELON: &[&str] = &["minecraft:melon_slice"];
const BERRIES: &[&str] = &["minecraft:sweet_berries"];
const PUMPKIN_SLICE: &[&str] = &["farmersdelight:pumpkin_slice"];
const BEETROOT: &[&str] = &["minecraft:beetroot"];
const CRIMSON_FUNGUS: &[&str] = &["minecraft:crimson_fungus"];
const WARPED_FUNGUS: &[&str] = &["minecraft:warped_fungus"];
const ICE: &[&str] = &["minecraft:ice"];

/// Core Farmer's Delight crafted food dishes assembled directly on the cutting board.
pub(crate) const DISHES: &[DishRecipe] = &[
    DishRecipe {
        result: "farmersdelight:chicken_sandwich",
        count: 1,
        base: "minecraft:bread",
        additions: &[COOKED_CHICKEN, CABBAGE, CARROT],
    },
    DishRecipe {
        result: "farmersdelight:hamburger",
        count: 1,
        base: "minecraft:bread",
        additions: &[COOKED_BEEF, CABBAGE, TOMATO, ONION],
    },
    DishRecipe {
        result: "farmersdelight:bacon_sandwich",
        count: 1,
        base: "minecraft:bread",
        additions: &[COOKED_BACON, CABBAGE, TOMATO],
    },
    DishRecipe {
        result: "farmersdelight:egg_sandwich",
        count: 1,
        base: "minecraft:bread",
        additions: &[FRIED_EGG, FRIED_EGG],
    },
    DishRecipe {
        result: "farmersdelight:mutton_wrap",
        count: 1,
        base: "minecraft:bread",
        additions: &[COOKED_MUTTON, CABBAGE, ONION],
    },
    DishRecipe {
        result: "farmersdelight:stuffed_potato",
        count: 1,
        base: "minecraft:baked_potato",
        additions: &[COOKED_BEEF, MILK],
    },
    DishRecipe {
        result: "farmersdelight:kelp_roll",
        count: 1,
        base: "minecraft:dried_kelp",
        additions: &[COOKED_RICE, CARROT, CARROT],
    },
    DishRecipe {
        result: "farmersdelight:mixed_salad",
        count: 1,
        base: "minecraft:bowl",
        additions: &[CABBAGE, TOMATO, BEETROOT],
    },
    DishRecipe {
        result: "farmersdelight:fruit_salad",
        count: 1,
        base: "minecraft:bowl",
        additions: &[APPLE, MELON, MELON, BERRIES, BERRIES, PUMPKIN_SLICE],
    },
    DishRecipe {
        result: "farmersdelight:nether_salad",
        count: 1,
        base: "minecraft:bowl",
        additions: &[CRIMSON_FUNGUS, WARPED_FUNGUS],
    },
    DishRecipe {
        result: "farmersdelight:barbecue_stick",
        count: 1,
        base: "minecraft:stick",
        additions: &[TOMATO, ONION, COOKED_CHICKEN],
    },
    DishRecipe {
        result: "farmersdelight:melon_popsicle",
        count: 1,
        base: "minecraft:stick",
        additions: &[MELON, MELON, MELON, MELON, ICE],
    },
    DishRecipe {
        result: "farmersdelight:salmon_roll",
        count: 2,
        base: "farmersdelight:cooked_rice",
        additions: &[&["farmersdelight:salmon_slice"], &["farmersdelight:salmon_slice"]],
    },
    DishRecipe {
        result: "farmersdelight:cod_roll",
        count: 2,
        base: "farmersdelight:cooked_rice",
        additions: &[&["farmersdelight:cod_slice"], &["farmersdelight:cod_slice"]],
    },
    DishRecipe {
        result: "farmersdelight:egg_sandwich",
        count: 1,
        base: "farmersdelight:fried_egg",
        additions: &[BREAD, FRIED_EGG],
    },
];

/// Check if `parts` (starting with base + added items) is a valid prefix of any dish recipe,
/// or an exact completed match.
pub(crate) enum MatchResult {
    Complete(&'static DishRecipe),
    Partial,
    None,
}

pub(crate) fn match_board(parts: &[String]) -> MatchResult {
    let Some(base) = parts.first() else {
        return MatchResult::None;
    };
    let rest = &parts[1..];
    let mut partial = false;
    for recipe in DISHES {
        if recipe.base != base {
            continue;
        }
        if rest.len() > recipe.additions.len() {
            continue;
        }
        // Multiset greedy matching of rest against recipe.additions
        let mut used = vec![false; recipe.additions.len()];
        let mut ok = true;
        for item in rest {
            if let Some(idx) = recipe
                .additions
                .iter()
                .enumerate()
                .position(|(i, alts)| !used[i] && alts.iter().any(|a| *a == item.as_str()))
            {
                used[idx] = true;
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            if rest.len() == recipe.additions.len() {
                return MatchResult::Complete(recipe);
            }
            partial = true;
        }
    }
    if partial {
        MatchResult::Partial
    } else {
        MatchResult::None
    }
}
