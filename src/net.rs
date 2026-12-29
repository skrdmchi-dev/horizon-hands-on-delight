//! Typed Client <-> Server network payloads for Hands-On Delight (1:1 Pocky Diegesis parity).

use mod_api::PayloadCodec;

pub(crate) const KIND_POT: u8 = 1;
pub(crate) const KIND_BOARD: u8 = 2;
pub(crate) const KIND_SKILLET: u8 = 3;
pub(crate) const KIND_STOVE: u8 = 4;

// Client -> Server operations
/// Place 1 (or stack if `x_norm != 0`) from inventory slot `arg` into/onto the station.
pub(crate) const OP_ADD_INV_SLOT: u8 = 1;
/// Move the wooden ladle to `(x_norm/1000, z_norm/1000)` at client tick `client_ticks` (real StirSkill!).
pub(crate) const OP_STIR: u8 = 2;
/// Scoop finished meal from Cooking Pot (arg = container inv slot or u16::MAX to auto-use bowl from inv; x_norm != 0 = scoop all).
pub(crate) const OP_SCOOP_MEAL: u8 = 3;
/// Chop mark `arg` on Cutting Board using explicit tool slot `x_norm` (or carried/inventory tool — NEVER free without a real tool!).
pub(crate) const OP_CHOP: u8 = 4;
/// Toss/flip Skillet (or take cooked food if `fry_ready`). `x_norm` = toss strength 0..1000.
pub(crate) const OP_TOSS_OR_TAKE: u8 = 5;
/// Click recipe in book to fill 1 set (or batch if `x_norm != 0`).
pub(crate) const OP_FILL_RECIPE: u8 = 6;
/// Take top item/layer off the station back into inventory.
pub(crate) const OP_POP_LAST: u8 = 7;
/// Close station focus.
pub(crate) const OP_CLOSE: u8 = 8;
/// Assemble completed layered dish on Cutting Board (requires knife if dish needs one!).
pub(crate) const OP_ASSEMBLE: u8 = 9;
/// Carve/stick held tool upright into empty Cutting Board.
pub(crate) const OP_CARVE_TOOL: u8 = 10;

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct StationAction {
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub op: u8,
    pub arg: u16,
    pub x_norm: i16,
    pub z_norm: i16,
    pub client_ticks: f32,
    pub recipe_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub(crate) struct StationSync {
    pub open_focus: bool,
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub facing: u8,
    pub heated: bool,
    /// Pot cooking ticks & total
    pub cook_time: u16,
    pub cook_total: u16,
    /// Continuous StirSkill stars * 100 (0..=300)
    pub stir_stars_x100: u16,
    /// Whether the pot is currently being stirred (`now < stir_until`)
    pub stirred: bool,
    /// Synced ladle tip position in normalized [-1000..=1000]
    pub spoon_x: i16,
    pub spoon_z: i16,
    /// Cutting Board chop progress & server-generated cut mark positions/angles (exact `BoardLogic.restart`!)
    pub chop_done: u8,
    pub chop_total: u8,
    /// Each entry is 0..=1000 (fraction along item length 0.2..=0.8)
    pub mark_spots: Vec<i16>,
    /// Each entry is angle in tenths of a degree
    pub mark_angles: Vec<i16>,
    /// Required tool kind for current board item ("knife", "axe", "pickaxe", "shovel", "shears", or "")
    pub needed_tool: String,
    /// Whether layered board items currently match a finished dish
    pub board_dish_ready: String,
    /// Skillet two-sided frying progress (0..=1000 each) + ready flag + toss counter + stack count
    pub fry_down: u16,
    pub fry_up: u16,
    pub fry_ready: bool,
    pub toss_seq: u16,
    pub skillet_count: u8,
    /// Stove 6-spot individual grilling progress (0..=255 each), ready bitmask, and per-spot flip counters
    pub stove_down: Vec<u8>,
    pub stove_up: Vec<u8>,
    pub stove_ready: u8,
    pub stove_toss_seq: Vec<u16>,
    /// Blended pot broth RGB (0xRRGGBB)
    pub broth_rgb: i32,
    pub meal_count: u8,
    pub meal_id: String,
    pub container_id: String,
    /// Pot preview dish result (matched recipe output, if any)
    pub preview_id: String,
    /// Active item ids in/on station
    pub items: Vec<String>,
    /// Filtered usable inventory bar synced from server
    pub bar_slots: Vec<u16>,
    pub bar_items: Vec<String>,
    pub bar_counts: Vec<u8>,
    /// Diegesis `+N` receive animation trigger whenever cook finishes/takes an item at the station
    pub reward_seq: u16,
    pub reward_id: String,
    pub reward_count: u8,
}
