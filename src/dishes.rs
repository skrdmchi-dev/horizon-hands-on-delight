//! Complete Farmer's Delight recipe & food-color catalog for Hands-On Delight's
//! diegetic Recipe Book, Cooking Pot, Cutting Board, Skillet, and Stove stations.

pub(crate) struct DishRecipe {
    pub result: &'static str,
    pub label: &'static str,
    pub count: u32,
    pub base: &'static str,
    pub additions: &'static [&'static [&'static str]],
}

pub(crate) struct PotRecipe {
    pub result: &'static str,
    pub label: &'static str,
    pub container: &'static str,
    pub broth_rgb: u32,
    pub ingredients: &'static [&'static [&'static str]],
}

pub(crate) struct CutRecipe {
    pub input: &'static str,
    pub result: &'static str,
    pub label: &'static str,
    pub count: u32,
    pub extra: Option<(&'static str, u32)>,
    pub tool_kind: &'static str, // "knife" | "axe"
    pub chops: u8,
}

pub(crate) struct FryRecipe {
    pub input: &'static str,
    pub result: &'static str,
    pub label: &'static str,
}

const CABBAGE: &[&str] = &["farmersdelight:cabbage", "farmersdelight:cabbage_leaf"];
const TOMATO: &[&str] = &["farmersdelight:tomato"];
const ONION: &[&str] = &["farmersdelight:onion"];
const CARROT: &[&str] = &["minecraft:carrot"];
const POTATO: &[&str] = &["minecraft:potato"];
const BREAD: &[&str] = &["minecraft:bread"];
const COOKED_CHICKEN: &[&str] = &["minecraft:cooked_chicken", "farmersdelight:cooked_chicken_cuts"];
const RAW_CHICKEN: &[&str] = &["minecraft:chicken", "farmersdelight:chicken_cuts"];
const COOKED_BEEF: &[&str] = &["minecraft:cooked_beef", "farmersdelight:beef_patty"];
const RAW_BEEF: &[&str] = &["minecraft:beef", "farmersdelight:minced_beef"];
const COOKED_BACON: &[&str] = &["farmersdelight:cooked_bacon"];
const RAW_PORK: &[&str] = &["minecraft:porkchop", "farmersdelight:bacon"];
const COOKED_MUTTON: &[&str] = &["minecraft:cooked_mutton", "farmersdelight:cooked_mutton_chops"];
const RAW_MUTTON: &[&str] = &["minecraft:mutton", "farmersdelight:mutton_chops"];
const FRIED_EGG: &[&str] = &["farmersdelight:fried_egg"];
const EGG: &[&str] = &["minecraft:egg"];
const RICE: &[&str] = &["farmersdelight:rice"];
const COOKED_RICE: &[&str] = &["farmersdelight:cooked_rice"];
const MILK: &[&str] = &["minecraft:milk_bucket", "farmersdelight:milk_bottle"];
const APPLE: &[&str] = &["minecraft:apple"];
const SUGAR: &[&str] = &["minecraft:sugar"];
const MELON: &[&str] = &["minecraft:melon_slice"];
const BERRIES: &[&str] = &["minecraft:sweet_berries"];
const PUMPKIN_SLICE: &[&str] = &["farmersdelight:pumpkin_slice"];
const BEETROOT: &[&str] = &["minecraft:beetroot"];
const CRIMSON_FUNGUS: &[&str] = &["minecraft:crimson_fungus"];
const WARPED_FUNGUS: &[&str] = &["minecraft:warped_fungus"];
const MUSHROOM: &[&str] = &["minecraft:brown_mushroom", "minecraft:red_mushroom"];
const ICE: &[&str] = &["minecraft:ice"];
const PASTA: &[&str] = &["farmersdelight:raw_pasta"];
const TOMATO_SAUCE: &[&str] = &["farmersdelight:tomato_sauce"];
const COCOA: &[&str] = &["minecraft:cocoa_beans"];
const BONE: &[&str] = &["minecraft:bone"];
const GLOW_BERRIES: &[&str] = &["minecraft:glow_berries"];
const COD: &[&str] = &["minecraft:cod", "farmersdelight:cod_slice"];
const SALMON: &[&str] = &["minecraft:salmon", "farmersdelight:salmon_slice"];
const KELP: &[&str] = &["minecraft:kelp", "minecraft:dried_kelp"];
const WHEAT: &[&str] = &["minecraft:wheat"];

/// Cooking Pot recipes shown in the diegetic Recipe Book (real Farmer's Delight meals).
pub(crate) const POT_RECIPES: &[PotRecipe] = &[
    PotRecipe {
        result: "farmersdelight:tomato_sauce",
        label: "Tomato Sauce",
        container: "minecraft:bowl",
        broth_rgb: 0xD43B24,
        ingredients: &[TOMATO, TOMATO],
    },
    PotRecipe {
        result: "farmersdelight:cooked_rice",
        label: "Cooked Rice",
        container: "minecraft:bowl",
        broth_rgb: 0xEAE4D3,
        ingredients: &[RICE],
    },
    PotRecipe {
        result: "farmersdelight:apple_cider",
        label: "Apple Cider",
        container: "minecraft:glass_bottle",
        broth_rgb: 0xD98B2B,
        ingredients: &[APPLE, APPLE, SUGAR],
    },
    PotRecipe {
        result: "farmersdelight:hot_cocoa",
        label: "Hot Cocoa",
        container: "minecraft:glass_bottle",
        broth_rgb: 0x6B3A24,
        ingredients: &[MILK, SUGAR, COCOA, COCOA],
    },
    PotRecipe {
        result: "farmersdelight:beef_stew",
        label: "Beef Stew",
        container: "minecraft:bowl",
        broth_rgb: 0x9C4724,
        ingredients: &[RAW_BEEF, CARROT, POTATO],
    },
    PotRecipe {
        result: "farmersdelight:chicken_soup",
        label: "Chicken Soup",
        container: "minecraft:bowl",
        broth_rgb: 0xE2AE4B,
        ingredients: &[RAW_CHICKEN, CARROT, CABBAGE, ONION],
    },
    PotRecipe {
        result: "farmersdelight:vegetable_soup",
        label: "Vegetable Soup",
        container: "minecraft:bowl",
        broth_rgb: 0x7BA13E,
        ingredients: &[CARROT, POTATO, BEETROOT, CABBAGE],
    },
    PotRecipe {
        result: "farmersdelight:fish_stew",
        label: "Fish Stew",
        container: "minecraft:bowl",
        broth_rgb: 0xC95A2E,
        ingredients: &[COD, TOMATO_SAUCE, ONION],
    },
    PotRecipe {
        result: "farmersdelight:fried_rice",
        label: "Fried Rice",
        container: "minecraft:bowl",
        broth_rgb: 0xD8A84E,
        ingredients: &[RICE, EGG, CARROT, ONION],
    },
    PotRecipe {
        result: "farmersdelight:pumpkin_soup",
        label: "Pumpkin Soup",
        container: "minecraft:bowl",
        broth_rgb: 0xE57A1F,
        ingredients: &[PUMPKIN_SLICE, CABBAGE, RAW_PORK, MILK],
    },
    PotRecipe {
        result: "farmersdelight:baked_cod_stew",
        label: "Baked Cod Stew",
        container: "minecraft:bowl",
        broth_rgb: 0xD99748,
        ingredients: &[COD, POTATO, EGG, TOMATO],
    },
    PotRecipe {
        result: "farmersdelight:noodle_soup",
        label: "Noodle Soup",
        container: "minecraft:bowl",
        broth_rgb: 0xDFB654,
        ingredients: &[PASTA, FRIED_EGG, KELP, RAW_PORK],
    },
    PotRecipe {
        result: "farmersdelight:pasta_with_meatballs",
        label: "Pasta w/ Meatballs",
        container: "minecraft:bowl",
        broth_rgb: 0xCE4328,
        ingredients: &[RAW_BEEF, PASTA, TOMATO_SAUCE],
    },
    PotRecipe {
        result: "farmersdelight:pasta_with_mutton_chop",
        label: "Pasta w/ Mutton",
        container: "minecraft:bowl",
        broth_rgb: 0xC94C2E,
        ingredients: &[RAW_MUTTON, PASTA, TOMATO_SAUCE],
    },
    PotRecipe {
        result: "farmersdelight:mushroom_rice",
        label: "Mushroom Rice",
        container: "minecraft:bowl",
        broth_rgb: 0xB58D64,
        ingredients: &[MUSHROOM, MUSHROOM, RICE, CARROT],
    },
    PotRecipe {
        result: "farmersdelight:ratatouille",
        label: "Ratatouille",
        container: "minecraft:bowl",
        broth_rgb: 0xD14E28,
        ingredients: &[TOMATO, ONION, BEETROOT, CARROT],
    },
    PotRecipe {
        result: "farmersdelight:vegetable_noodles",
        label: "Vegetable Noodles",
        container: "minecraft:bowl",
        broth_rgb: 0x8BA642,
        ingredients: &[CARROT, MUSHROOM, PASTA, CABBAGE],
    },
    PotRecipe {
        result: "farmersdelight:bone_broth",
        label: "Bone Broth",
        container: "minecraft:bowl",
        broth_rgb: 0xD6C79C,
        ingredients: &[BONE, GLOW_BERRIES],
    },
    PotRecipe {
        result: "farmersdelight:dumplings",
        label: "Dumplings",
        container: "",
        broth_rgb: 0xE8D4A2,
        ingredients: &[&["farmersdelight:wheat_dough"], CABBAGE, ONION, RAW_BEEF],
    },
    PotRecipe {
        result: "farmersdelight:cabbage_rolls",
        label: "Cabbage Rolls",
        container: "",
        broth_rgb: 0x7BA648,
        ingredients: &[CABBAGE, RAW_BEEF],
    },
    PotRecipe {
        result: "farmersdelight:glow_berry_custard",
        label: "Glow Berry Custard",
        container: "minecraft:glass_bottle",
        broth_rgb: 0xF2B84B,
        ingredients: &[GLOW_BERRIES, MILK, EGG, SUGAR],
    },
    PotRecipe {
        result: "farmersdelight:dog_food",
        label: "Dog Food",
        container: "minecraft:bowl",
        broth_rgb: 0x8C5134,
        ingredients: &[&["minecraft:rotten_flesh"], BONE, RAW_BEEF, RICE],
    },
];

/// Cutting Board assembled dishes (sandwiches, rolls, salads, sticks).
pub(crate) const DISHES: &[DishRecipe] = &[
    DishRecipe {
        result: "farmersdelight:chicken_sandwich",
        label: "Chicken Sandwich",
        count: 1,
        base: "minecraft:bread",
        additions: &[COOKED_CHICKEN, CABBAGE, CARROT],
    },
    DishRecipe {
        result: "farmersdelight:hamburger",
        label: "Hamburger",
        count: 1,
        base: "minecraft:bread",
        additions: &[COOKED_BEEF, CABBAGE, TOMATO, ONION],
    },
    DishRecipe {
        result: "farmersdelight:bacon_sandwich",
        label: "Bacon Sandwich",
        count: 1,
        base: "minecraft:bread",
        additions: &[COOKED_BACON, CABBAGE, TOMATO],
    },
    DishRecipe {
        result: "farmersdelight:egg_sandwich",
        label: "Egg Sandwich",
        count: 1,
        base: "minecraft:bread",
        additions: &[FRIED_EGG, FRIED_EGG],
    },
    DishRecipe {
        result: "farmersdelight:mutton_wrap",
        label: "Mutton Wrap",
        count: 1,
        base: "minecraft:bread",
        additions: &[COOKED_MUTTON, CABBAGE, ONION],
    },
    DishRecipe {
        result: "farmersdelight:stuffed_potato",
        label: "Stuffed Potato",
        count: 1,
        base: "minecraft:baked_potato",
        additions: &[COOKED_BEEF, MILK],
    },
    DishRecipe {
        result: "farmersdelight:kelp_roll",
        label: "Kelp Roll",
        count: 1,
        base: "minecraft:dried_kelp",
        additions: &[COOKED_RICE, CARROT, CARROT],
    },
    DishRecipe {
        result: "farmersdelight:mixed_salad",
        label: "Mixed Salad",
        count: 1,
        base: "minecraft:bowl",
        additions: &[CABBAGE, TOMATO, BEETROOT],
    },
    DishRecipe {
        result: "farmersdelight:fruit_salad",
        label: "Fruit Salad",
        count: 1,
        base: "minecraft:bowl",
        additions: &[APPLE, MELON, MELON, BERRIES, BERRIES, PUMPKIN_SLICE],
    },
    DishRecipe {
        result: "farmersdelight:nether_salad",
        label: "Nether Salad",
        count: 1,
        base: "minecraft:bowl",
        additions: &[CRIMSON_FUNGUS, WARPED_FUNGUS],
    },
    DishRecipe {
        result: "farmersdelight:barbecue_stick",
        label: "Barbecue Stick",
        count: 1,
        base: "minecraft:stick",
        additions: &[TOMATO, ONION, COOKED_CHICKEN],
    },
    DishRecipe {
        result: "farmersdelight:melon_popsicle",
        label: "Melon Popsicle",
        count: 1,
        base: "minecraft:stick",
        additions: &[MELON, MELON, MELON, MELON, ICE],
    },
    DishRecipe {
        result: "farmersdelight:salmon_roll",
        label: "Salmon Roll",
        count: 2,
        base: "farmersdelight:cooked_rice",
        additions: &[&["farmersdelight:salmon_slice"], &["farmersdelight:salmon_slice"]],
    },
    DishRecipe {
        result: "farmersdelight:cod_roll",
        label: "Cod Roll",
        count: 2,
        base: "farmersdelight:cooked_rice",
        additions: &[&["farmersdelight:cod_slice"], &["farmersdelight:cod_slice"]],
    },
    DishRecipe {
        result: "farmersdelight:egg_sandwich",
        label: "Egg Sandwich",
        count: 1,
        base: "farmersdelight:fried_egg",
        additions: &[BREAD, FRIED_EGG],
    },
];

/// Cutting Board chop recipes (multi-chop hands-on cutting!).
pub(crate) const CUT_RECIPES: &[CutRecipe] = &[
    CutRecipe { input: "minecraft:beef", result: "farmersdelight:minced_beef", label: "Minced Beef", count: 2, extra: None, tool_kind: "knife", chops: 3 },
    CutRecipe { input: "minecraft:porkchop", result: "farmersdelight:bacon", label: "Raw Bacon", count: 2, extra: None, tool_kind: "knife", chops: 3 },
    CutRecipe { input: "minecraft:chicken", result: "farmersdelight:chicken_cuts", label: "Chicken Cuts", count: 2, extra: Some(("minecraft:bone_meal", 1)), tool_kind: "knife", chops: 2 },
    CutRecipe { input: "minecraft:cooked_chicken", result: "farmersdelight:cooked_chicken_cuts", label: "Cooked Chicken Cuts", count: 2, extra: Some(("minecraft:bone_meal", 1)), tool_kind: "knife", chops: 2 },
    CutRecipe { input: "minecraft:mutton", result: "farmersdelight:mutton_chops", label: "Raw Mutton Chops", count: 2, extra: None, tool_kind: "knife", chops: 2 },
    CutRecipe { input: "minecraft:cooked_mutton", result: "farmersdelight:cooked_mutton_chops", label: "Cooked Mutton Chops", count: 2, extra: None, tool_kind: "knife", chops: 2 },
    CutRecipe { input: "minecraft:cod", result: "farmersdelight:cod_slice", label: "Raw Cod Slice", count: 2, extra: Some(("minecraft:bone_meal", 1)), tool_kind: "knife", chops: 2 },
    CutRecipe { input: "minecraft:cooked_cod", result: "farmersdelight:cooked_cod_slice", label: "Cooked Cod Slice", count: 2, extra: Some(("minecraft:bone_meal", 1)), tool_kind: "knife", chops: 2 },
    CutRecipe { input: "minecraft:salmon", result: "farmersdelight:salmon_slice", label: "Raw Salmon Slice", count: 2, extra: Some(("minecraft:bone_meal", 1)), tool_kind: "knife", chops: 2 },
    CutRecipe { input: "minecraft:cooked_salmon", result: "farmersdelight:cooked_salmon_slice", label: "Cooked Salmon Slice", count: 2, extra: Some(("minecraft:bone_meal", 1)), tool_kind: "knife", chops: 2 },
    CutRecipe { input: "farmersdelight:cabbage", result: "farmersdelight:cabbage_leaf", label: "Cabbage Leaf", count: 2, extra: None, tool_kind: "knife", chops: 2 },
    CutRecipe { input: "minecraft:pumpkin", result: "farmersdelight:pumpkin_slice", label: "Pumpkin Slice", count: 4, extra: None, tool_kind: "knife", chops: 3 },
    CutRecipe { input: "farmersdelight:kelp_roll", result: "farmersdelight:kelp_roll_slice", label: "Kelp Roll Slice", count: 3, extra: None, tool_kind: "knife", chops: 3 },
    CutRecipe { input: "farmersdelight:ham", result: "minecraft:porkchop", label: "Porkchop", count: 2, extra: Some(("minecraft:bone", 1)), tool_kind: "knife", chops: 3 },
    CutRecipe { input: "farmersdelight:smoked_ham", result: "minecraft:cooked_porkchop", label: "Cooked Porkchop", count: 2, extra: Some(("minecraft:bone", 1)), tool_kind: "knife", chops: 3 },
    CutRecipe { input: "farmersdelight:apple_pie", result: "farmersdelight:apple_pie_slice", label: "Apple Pie Slice", count: 4, extra: None, tool_kind: "knife", chops: 2 },
    CutRecipe { input: "farmersdelight:sweet_berry_cheesecake", result: "farmersdelight:sweet_berry_cheesecake_slice", label: "Cheesecake Slice", count: 4, extra: None, tool_kind: "knife", chops: 2 },
    CutRecipe { input: "farmersdelight:chocolate_pie", result: "farmersdelight:chocolate_pie_slice", label: "Chocolate Pie Slice", count: 4, extra: None, tool_kind: "knife", chops: 2 },
    CutRecipe { input: "minecraft:cake", result: "farmersdelight:cake_slice", label: "Cake Slice", count: 7, extra: None, tool_kind: "knife", chops: 3 },
    CutRecipe { input: "minecraft:oak_log", result: "minecraft:stripped_oak_log", label: "Stripped Oak Log", count: 1, extra: Some(("farmersdelight:tree_bark", 1)), tool_kind: "axe", chops: 2 },
    CutRecipe { input: "minecraft:spruce_log", result: "minecraft:stripped_spruce_log", label: "Stripped Spruce Log", count: 1, extra: Some(("farmersdelight:tree_bark", 1)), tool_kind: "axe", chops: 2 },
    CutRecipe { input: "minecraft:birch_log", result: "minecraft:stripped_birch_log", label: "Stripped Birch Log", count: 1, extra: Some(("farmersdelight:tree_bark", 1)), tool_kind: "axe", chops: 2 },
    CutRecipe { input: "minecraft:jungle_log", result: "minecraft:stripped_jungle_log", label: "Stripped Jungle Log", count: 1, extra: Some(("farmersdelight:tree_bark", 1)), tool_kind: "axe", chops: 2 },
    CutRecipe { input: "minecraft:acacia_log", result: "minecraft:stripped_acacia_log", label: "Stripped Acacia Log", count: 1, extra: Some(("farmersdelight:tree_bark", 1)), tool_kind: "axe", chops: 2 },
    CutRecipe { input: "minecraft:dark_oak_log", result: "minecraft:stripped_dark_oak_log", label: "Stripped Dark Oak Log", count: 1, extra: Some(("farmersdelight:tree_bark", 1)), tool_kind: "axe", chops: 2 },
];

/// Skillet & Stove frying recipes.
pub(crate) const FRY_RECIPES: &[FryRecipe] = &[
    FryRecipe { input: "minecraft:beef", result: "minecraft:cooked_beef", label: "Steak" },
    FryRecipe { input: "farmersdelight:minced_beef", result: "farmersdelight:beef_patty", label: "Beef Patty" },
    FryRecipe { input: "minecraft:porkchop", result: "minecraft:cooked_porkchop", label: "Cooked Porkchop" },
    FryRecipe { input: "farmersdelight:bacon", result: "farmersdelight:cooked_bacon", label: "Cooked Bacon" },
    FryRecipe { input: "minecraft:chicken", result: "minecraft:cooked_chicken", label: "Cooked Chicken" },
    FryRecipe { input: "farmersdelight:chicken_cuts", result: "farmersdelight:cooked_chicken_cuts", label: "Cooked Chicken Cuts" },
    FryRecipe { input: "minecraft:mutton", result: "minecraft:cooked_mutton", label: "Cooked Mutton" },
    FryRecipe { input: "farmersdelight:mutton_chops", result: "farmersdelight:cooked_mutton_chops", label: "Cooked Mutton Chops" },
    FryRecipe { input: "minecraft:egg", result: "farmersdelight:fried_egg", label: "Fried Egg" },
    FryRecipe { input: "minecraft:cod", result: "minecraft:cooked_cod", label: "Cooked Cod" },
    FryRecipe { input: "farmersdelight:cod_slice", result: "farmersdelight:cooked_cod_slice", label: "Cooked Cod Slice" },
    FryRecipe { input: "minecraft:salmon", result: "minecraft:cooked_salmon", label: "Cooked Salmon" },
    FryRecipe { input: "farmersdelight:salmon_slice", result: "farmersdelight:cooked_salmon_slice", label: "Cooked Salmon Slice" },
    FryRecipe { input: "minecraft:potato", result: "minecraft:baked_potato", label: "Baked Potato" },
    FryRecipe { input: "minecraft:kelp", result: "minecraft:dried_kelp", label: "Dried Kelp" },
    FryRecipe { input: "minecraft:rabbit", result: "minecraft:cooked_rabbit", label: "Cooked Rabbit" },
    FryRecipe { input: "farmersdelight:ham", result: "farmersdelight:smoked_ham", label: "Smoked Ham" },
];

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
    if partial { MatchResult::Partial } else { MatchResult::None }
}

pub(crate) fn find_cut(input: &str) -> Option<&'static CutRecipe> {
    CUT_RECIPES.iter().find(|r| r.input == input)
}

pub(crate) fn find_fry(input: &str) -> Option<&'static FryRecipe> {
    FRY_RECIPES.iter().find(|r| r.input == input)
}

pub(crate) fn is_knife(id: &str) -> bool {
    id.ends_with("_knife") || id.contains(":knife")
}

pub(crate) fn is_axe(id: &str) -> bool {
    id.ends_with("_axe")
}

pub(crate) fn is_tool_for(id: &str, tool_kind: &str) -> bool {
    match tool_kind {
        "knife" => is_knife(id),
        "axe" => is_axe(id),
        _ => is_knife(id) || is_axe(id),
    }
}

pub(crate) fn is_container(id: &str) -> bool {
    matches!(id, "minecraft:bowl" | "minecraft:glass_bottle" | "minecraft:bucket")
}

/// Whether an item can be used at the given station (for the compact filtered bottom hotbar!).
pub(crate) fn usable_at_station(kind: u8, id: &str) -> bool {
    match kind {
        crate::net::KIND_POT => {
            // Cooking Pot: any pot recipe ingredient, container (bowl/bottle), or farmersdelight food
            if is_container(id) {
                return true;
            }
            if POT_RECIPES.iter().any(|r| r.ingredients.iter().any(|alts| alts.contains(&id))) {
                return true;
            }
            matches!(
                id,
                "minecraft:apple" | "minecraft:sugar" | "minecraft:carrot" | "minecraft:potato"
                    | "minecraft:beetroot" | "minecraft:egg" | "minecraft:beef" | "minecraft:porkchop"
                    | "minecraft:chicken" | "minecraft:mutton" | "minecraft:cod" | "minecraft:salmon"
                    | "minecraft:brown_mushroom" | "minecraft:red_mushroom" | "minecraft:bone"
                    | "minecraft:milk_bucket" | "minecraft:cocoa_beans" | "minecraft:glow_berries"
                    | "minecraft:sweet_berries" | "minecraft:wheat" | "minecraft:kelp"
                    | "minecraft:rotten_flesh" | "minecraft:rabbit" | "minecraft:honey_bottle"
            ) || id.starts_with("farmersdelight:")
        }
        crate::net::KIND_BOARD => {
            // Cutting Board: knives, axes, cuttable inputs, or dish base/additions
            if is_knife(id) || is_axe(id) {
                return true;
            }
            if CUT_RECIPES.iter().any(|r| r.input == id) {
                return true;
            }
            DISHES.iter().any(|d| d.base == id || d.additions.iter().any(|alts| alts.contains(&id)))
        }
        crate::net::KIND_SKILLET | crate::net::KIND_STOVE => {
            // Skillet / Stove: fryable raw foods
            FRY_RECIPES.iter().any(|r| r.input == id)
        }
        _ => false,
    }
}

/// Vibrant broth/food color in 0xRRGGBB (inspired by Hands-On Delight's `FoodColors`).
pub(crate) fn item_color(id: &str) -> u32 {
    if let Some(p) = POT_RECIPES.iter().find(|r| r.result == id) {
        return p.broth_rgb;
    }
    match id {
        "farmersdelight:tomato" | "farmersdelight:tomato_sauce" | "minecraft:beetroot" => 0xD93E28,
        "minecraft:apple" | "minecraft:sweet_berries" => 0xD95333,
        "minecraft:carrot" | "farmersdelight:pumpkin_slice" | "minecraft:pumpkin" => 0xE67E22,
        "minecraft:potato" | "minecraft:baked_potato" | "minecraft:bread" | "farmersdelight:raw_pasta" | "farmersdelight:wheat_dough" => 0xDFBA6F,
        "farmersdelight:cabbage" | "farmersdelight:cabbage_leaf" | "minecraft:kelp" | "minecraft:dried_kelp" => 0x62A844,
        "farmersdelight:onion" | "farmersdelight:rice" | "farmersdelight:cooked_rice" | "minecraft:bone" => 0xE5DCC2,
        "minecraft:milk_bucket" | "farmersdelight:milk_bottle" | "minecraft:sugar" => 0xF5F2E8,
        "minecraft:egg" | "farmersdelight:fried_egg" | "minecraft:glow_berries" => 0xF2CE5E,
        "minecraft:cocoa_beans" | "minecraft:brown_mushroom" => 0x7A472A,
        "minecraft:beef" | "farmersdelight:minced_beef" | "minecraft:porkchop" | "farmersdelight:bacon" | "minecraft:mutton" | "farmersdelight:mutton_chops" => 0xC2483E,
        "minecraft:cooked_beef" | "farmersdelight:beef_patty" | "farmersdelight:cooked_bacon" | "minecraft:cooked_porkchop" | "minecraft:cooked_mutton" => 0x8A4A28,
        "minecraft:chicken" | "farmersdelight:chicken_cuts" => 0xE6B5A3,
        "minecraft:cooked_chicken" | "farmersdelight:cooked_chicken_cuts" => 0xC47C3D,
        "minecraft:cod" | "farmersdelight:cod_slice" | "minecraft:salmon" | "farmersdelight:salmon_slice" => 0xD67E66,
        _ => 0xC8964A,
    }
}

/// Blend an ingredient list into an appetizing average soup RGB color.
/// Exact `PotBehavior`: starts clear biome water blue (`0x3F76E4`) with `RAW_TINT = 0.25`,
/// smoothly transitioning into rich vibrant soup color as `cook_frac` advances `0.0 -> 1.0`!
pub(crate) fn blend_broth_color(items: &[String], meal_id: &str, cook_frac: f32) -> u32 {
    if !meal_id.is_empty() {
        return item_color(meal_id);
    }
    if items.is_empty() {
        return 0x3F76E4; // clear biome water blue!
    }
    let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
    for it in items {
        let c = item_color(it);
        r += (c >> 16) & 0xFF;
        g += (c >> 8) & 0xFF;
        b += c & 0xFF;
    }
    let n = items.len() as u32;
    let fr = (r / n) as f32;
    let fg = (g / n) as f32;
    let fb = (b / n) as f32;
    // Exact `PotBehavior.RAW_TINT`: water starts blue (`0x3F76E4`), subtly tinted by raw food at 0%,
    // and smoothly deepens to 100% rich soup color as `cook_frac` goes 0 -> 1!
    let t = (0.22 + 0.78 * cook_frac.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let wr = 0x3Fu32 as f32;
    let wg = 0x76u32 as f32;
    let wb = 0xE4u32 as f32;
    let out_r = (wr + (fr - wr) * t).round().clamp(0.0, 255.0) as u32;
    let out_g = (wg + (fg - wg) * t).round().clamp(0.0, 255.0) as u32;
    let out_b = (wb + (fb - wb) * t).round().clamp(0.0, 255.0) as u32;
    (out_r << 16) | (out_g << 8) | out_b
}

/// Exact Hands-On Delight Recipe Book cook time in seconds (matching `PotLogic.PACE=1.5` & `SkilletCooking.PACE=1.5`).
pub(crate) fn pot_cook_secs(result_id: &str) -> u16 {
    match result_id {
        "farmersdelight:tomato_sauce" | "farmersdelight:cooked_rice" | "farmersdelight:hot_cocoa" => 3,
        _ => 7,
    }
}

pub(crate) fn pretty_name(id: &str) -> String {
    let raw = id.split(':').nth(1).unwrap_or(id);
    raw.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(first) => first.to_uppercase().collect::<String>() + ch.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[allow(dead_code)]
pub(crate) fn _keep_consts() {
    let _ = (WHEAT, SALMON);
}
