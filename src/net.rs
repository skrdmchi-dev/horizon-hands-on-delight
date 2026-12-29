//! Client <-> Server typed payload packets for Hands-On Delight's diegetic cooking stations.

use mod_api::PayloadCodec;

pub(crate) const KIND_POT: u8 = 0;
pub(crate) const KIND_BOARD: u8 = 1;
pub(crate) const KIND_SKILLET: u8 = 2;
pub(crate) const KIND_STOVE: u8 = 3;

pub(crate) const OP_ADD_INV_SLOT: u8 = 0;
pub(crate) const OP_POP_LAST: u8 = 1;
pub(crate) const OP_STIR: u8 = 2;
pub(crate) const OP_CHOP: u8 = 3;
pub(crate) const OP_FLIP_OR_TAKE: u8 = 4;
pub(crate) const OP_SCOOP_MEAL: u8 = 5;
pub(crate) const OP_FILL_RECIPE: u8 = 6;
pub(crate) const OP_CLOSE: u8 = 7;

/// Server -> Client live station snapshot (opens/updates focus mode AND ambient 3D world view).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct StationSync {
    pub open_focus: bool,
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Horizontal facing: 0=north, 1=east, 2=south, 3=west
    pub facing: u8,
    pub heated: bool,
    pub cook_time: u16,
    pub cook_total: u16,
    pub stir_stars: u8,
    /// 0..1000 progress toward next stir star
    pub stir_meter: u16,
    /// 0..1000 current liquid swirl speed
    pub swirl: u16,
    pub chop_done: u8,
    pub chop_total: u8,
    /// 0..1000 frying doneness on bottom/top sides
    pub fry_down: u16,
    pub fry_up: u16,
    pub flipped: bool,
    pub broth_rgb: i32,
    pub meal_count: u8,
    pub meal_id: String,
    pub container_id: String,
    pub items: Vec<String>,
    /// Filtered usable inventory slots for the focused player (empty in ambient broadcasts).
    pub bar_slots: Vec<u16>,
    pub bar_items: Vec<String>,
    pub bar_counts: Vec<u8>,
}

/// Client -> Server diegetic interaction packet.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct StationAction {
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub op: u8,
    pub arg: u16,
    pub recipe_id: String,
}
