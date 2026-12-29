//! Hands-On Delight for Horizon (MIT, Copyright 2026 Pocky; Horizon port).
//! 1:1 mechanical & visual port of Hands-On Delight's Cooking Pot, Cutting Board, Skillet, and Stove:
//! - Pot (`PotLogic` + `PotCooking` + `StirSkill`): food put in by hand WAITS for you to grab and
//!   move the wooden ladle in smooth circles (`STIR_TICKS = 40`, batch speed `1.5 / sqrt(batch)`,
//!   real `StirSkill` 0..3★ meter awarding +0% / +25% / +50% bonus servings). Zero auto-stir!
//! - Cutting Board (`BoardLogic` + `BoardBehavior`): one dashed white cut mark at a time, live 3D
//!   knife tracking cursor & snapping to marks, STRICT real tool requirement (never bypassed even in
//!   Creative!), `CHOP_GAP = 3`, off-mark knock sound, layered dish assembly, tool carving.
//! - Skillet (`SkilletCooking` + `SkilletBehavior`): two-sided frying (`sideTicks = skilletTicks *
//!   sqrt(batch) / 1.5 / 2`), waits for handle flick/click toss (`TURN_GAP = 8`), real 3D airborne
//!   180° flip + progressive searing, stays in pan when done until taken by hand.

mod be_render;
mod book3d;
mod dishes;
mod net;
mod render3d;
mod station_ui;
mod stir_skill;

use dishes::{MatchResult, match_board};
use mod_api::{
    BlockEntityRef, CameraPoseEvent, ClientHost, ClientTickPostEvent, Compound, ComputeFovEvent,
    Flow, GuiLayerPreEvent, Hand, Hooks, Host, HostSide, HostTransaction, Identifier,
    InteractionResult, ItemStack, LevelRef, LevelTickPreEvent, ParticleKey, ParticleOptions,
    PayloadId, PlayerRef, Registrar, RegistrationContext, RenderHandEvent, RightClickBlockEvent,
    ScreenCharTypedPreEvent, ScreenClosingEvent, ScreenKeyPressedPreEvent,
    ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenMouseScrolledPreEvent, ScreenRenderPostEvent,
    ScreenTransparentBackgroundEvent, ServerHost, SoundSource, StandaloneModelsEvent,
    SubmitCustomGeometryEvent, Tag, ToClient,
};
use net::{
    KIND_BOARD, KIND_POT, KIND_SKILLET, KIND_STOVE, OP_ADD_INV_SLOT, OP_ASSEMBLE, OP_CARVE_TOOL,
    OP_CHOP, OP_CLOSE, OP_FILL_RECIPE, OP_POP_LAST, OP_SCOOP_MEAL, OP_STIR, OP_TOSS_OR_TAKE,
    StationAction, StationSync,
};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::Instant;
use stir_skill::StirSkill;

const POT_ID: &str = "farmersdelight:cooking_pot";
const BOARD_ID: &str = "farmersdelight:cutting_board";
const SKILLET_ID: &str = "farmersdelight:skillet";
const STOVE_ID: &str = "farmersdelight:stove";

const BOARD_PARTS: &str = "HandsOnParts";
const POT_MEAL: &str = "farmersdelight:meal";
const POT_CONTAINER: &str = "farmersdelight:container";

// NBT bridge keys read by `horizon-farmers-delight` `pot.rs` & `extras.rs`
const HO_BY_HAND: &str = "HandsOnByHand";
const HO_ATTENDED: &str = "HandsOnAttendedTick";
const HO_STIR_UNTIL: &str = "HandsOnStirUntil";
const HO_STIR_GRADE: &str = "HandsOnStirGrade";
const HO_SERVER_TICK: &str = "HandsOnServerTick";

/// Exact `PotLogic.STIR_TICKS` (40 ticks = 2.0s)
const STIR_TICKS: u64 = 40;
/// Exact `BoardLogic.CHOP_GAP` (3 ticks)
const CHOP_GAP: u64 = 3;
/// Exact `SkilletCooking.TURN_GAP` (8 ticks)
const TURN_GAP: u64 = 8;
/// Exact `StoveCooking.TURN_GAP` (6 ticks)
const STOVE_TURN_GAP: u64 = 6;
/// Exact `SkilletCooking.BATCH` (16 items)
const SKILLET_BATCH: u32 = 16;

static SYNC_CLIENT: OnceLock<ToClient<StationSync>> = OnceLock::new();
static PENDING_ACTIONS: LazyLock<Mutex<Vec<(PlayerRef, StationAction)>>> =
    LazyLock::new(Default::default);
static LAST_MAIN_HANDLED: LazyLock<Mutex<HashMap<u64, Instant>>> =
    LazyLock::new(Default::default);

struct Particles {
    bubble: ParticleKey,
    smoke: ParticleKey,
    happy: ParticleKey,
}
static PARTICLES: OnceLock<Particles> = OnceLock::new();

#[derive(Clone)]
struct StationRuntime {
    kind: u8,
    // Pot (`PotLogic` + `StirSkill`)
    skill: StirSkill,
    stir_until: u64,
    last_stir_sound_tick: u64,
    spoon_x: i16,
    spoon_z: i16,
    by_hand: bool,
    // Cutting Board (`BoardLogic`)
    chop_done: u8,
    chop_total: u8,
    last_chop_tick: u64,
    mark_spots: Vec<i16>,
    mark_angles: Vec<i16>,
    // Skillet (`SkilletCooking` / `Frying`)
    fry_down: f32,
    fry_up: f32,
    fry_ready: bool,
    last_turn_tick: u64,
    last_wait_pop_tick: u64,
    toss_seq: u16,
    // Stove 6-spot (`StoveCooking` / `Grill`)
    stove_down: [f32; 6],
    stove_up: [f32; 6],
    stove_ready: [bool; 6],
    stove_by_hand: [bool; 6],
    stove_last_turn: [u64; 6],
    stove_wait_pop: [u64; 6],
    stove_toss_seq: [u16; 6],
    // Diegesis `+N` arrival toast/fly animation trigger
    reward_seq: u16,
    reward_id: String,
    reward_count: u8,
    // Shared viewer tracking
    last_touch_tick: u64,
    viewers: Vec<PlayerRef>,
}

impl Default for StationRuntime {
    fn default() -> Self {
        Self {
            kind: 0,
            skill: StirSkill::default(),
            stir_until: 0,
            last_stir_sound_tick: 0,
            spoon_x: 0,
            spoon_z: 0,
            by_hand: false,
            chop_done: 0,
            chop_total: 0,
            last_chop_tick: 0,
            mark_spots: Vec::new(),
            mark_angles: Vec::new(),
            fry_down: 0.0,
            fry_up: 0.0,
            fry_ready: false,
            last_turn_tick: 0,
            last_wait_pop_tick: 0,
            toss_seq: 0,
            stove_down: [0.0; 6],
            stove_up: [0.0; 6],
            stove_ready: [false; 6],
            stove_by_hand: [false; 6],
            stove_last_turn: [0; 6],
            stove_wait_pop: [0; 6],
            stove_toss_seq: [0; 6],
            reward_seq: 0,
            reward_id: String::new(),
            reward_count: 0,
            last_touch_tick: 0,
            viewers: Vec::new(),
        }
    }
}

static RUNTIME: LazyLock<Mutex<HashMap<(String, [i32; 3]), StationRuntime>>> =
    LazyLock::new(Default::default);
/// Per-dimension server tick clock (1 increment = 1 real 50ms game tick per dimension,
/// preventing multi-dimension `level_tick_pre` calls from advancing ticks 3x too fast!).
static SERVER_TICKS: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Default::default);

fn dim_tick(dim: &str) -> u64 {
    SERVER_TICKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(dim)
        .copied()
        .unwrap_or(0)
}

fn advance_dim_tick(dim: &str) -> u64 {
    let mut map = SERVER_TICKS.lock().unwrap_or_else(|e| e.into_inner());
    let entry = map.entry(dim.to_owned()).or_insert(0);
    *entry += 1;
    *entry
}

fn block_id(state: &str) -> &str {
    state.split('[').next().unwrap_or(state)
}

fn facing_code(state: &str) -> u8 {
    if state.contains("facing=east") {
        1
    } else if state.contains("facing=south") {
        2
    } else if state.contains("facing=west") {
        3
    } else {
        0
    }
}

fn mark_main(pid: u64) {
    LAST_MAIN_HANDLED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(pid, Instant::now());
}

fn recent_main(pid: u64) -> bool {
    LAST_MAIN_HANDLED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&pid)
        .is_some_and(|t| t.elapsed().as_millis() < 200)
}

fn play_sound(
    host: &mut dyn ServerHost,
    level: LevelRef,
    sound: &str,
    pos: [i32; 3],
    volume: f32,
    pitch: f32,
) {
    let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.7, pos[2] as f64 + 0.5];
    let _ = level.play_sound(host, sound, at, SoundSource::Blocks, volume, pitch);
}

fn spawn_fx(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], key: ParticleKey, count: i32) {
    let opts = ParticleOptions::simple(key);
    let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.72, pos[2] as f64 + 0.5];
    let _ = level.send_particles(host, &opts, None, at, [0.16, 0.06, 0.16], 0.02, count);
}

fn stack_from_id(host: &dyn Host, id: &str, count: u32) -> Option<ItemStack> {
    let ident = Identifier::parse(id).ok()?;
    let key = host.item_key(&ident)?;
    ItemStack::new(key, count)
}

fn single_copy(stack: &ItemStack) -> Option<ItemStack> {
    ItemStack::new(stack.item(), 1)
}

fn give_or_drop(
    host: &mut dyn ServerHost,
    level: LevelRef,
    player: PlayerRef,
    pos: [i32; 3],
    stack: ItemStack,
) {
    if player.give_stack(host, stack.clone()).is_err() {
        let _ = level.pop_resource(host, [pos[0], pos[1] + 1, pos[2]], stack);
    }
}

fn record_reward(dim: &str, pos: [i32; 3], item_id: &str, count: u32) {
    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    let entry = rt.entry((dim.to_owned(), pos)).or_default();
    entry.reward_seq = entry.reward_seq.wrapping_add(1).max(1);
    entry.reward_id = item_id.to_owned();
    entry.reward_count = count.clamp(1, 99) as u8;
}

fn get_slot(host: &dyn Host, be: BlockEntityRef, slot: u32) -> Option<ItemStack> {
    be.item_slot(host, slot).ok().flatten().filter(|s| s.count() > 0)
}

fn set_slot(host: &mut dyn ServerHost, be: BlockEntityRef, slot: u32, item: Option<ItemStack>) -> bool {
    host.transaction(|h, tx| be.set_item_slot(h, tx, slot, item).map_err(|_| ()))
        .unwrap_or(false)
}

fn ensure_slots(host: &mut dyn ServerHost, be: BlockEntityRef, count: u32) {
    for i in 0..count {
        if be.item_slot(&*host, i).is_err() {
            set_slot(host, be, i, None);
        }
    }
}

fn read_int(c: &Compound, key: &str) -> i32 {
    match c.get(&key.into()) {
        Some(Tag::Int(n)) => *n,
        _ => 0,
    }
}

fn read_str(c: &Compound, key: &str) -> String {
    match c.get(&key.into()) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

fn read_parts(c: &Compound) -> Vec<String> {
    let raw = read_str(c, BOARD_PARTS);
    if raw.is_empty() {
        Vec::new()
    } else {
        raw.split('|').filter(|s| !s.is_empty()).map(str::to_owned).collect()
    }
}

fn write_parts_patch(parts: &[String]) -> Compound {
    let mut patch = Compound::default();
    patch.insert(BOARD_PARTS.into(), Tag::String(parts.join("|").as_str().into()));
    patch
}

fn read_pot_meal(host: &dyn Host, data: &Compound) -> Option<ItemStack> {
    match data.get(&POT_MEAL.into()) {
        Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(host, c),
        _ => None,
    }
}

fn read_pot_container(host: &dyn Host, data: &Compound, meal: Option<&ItemStack>) -> Option<ItemStack> {
    match data.get(&POT_CONTAINER.into()) {
        Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(host, c),
        _ => meal.and_then(|m| {
            host.item_crafting_remainder(m)
                .filter(|s| s.count() > 0)
                .or_else(|| {
                    let mid = m.item().id(host);
                    let cid = dishes::POT_RECIPES
                        .iter()
                        .find(|r| r.result == mid.as_str() && !r.container.is_empty())
                        .map(|r| r.container)?;
                    stack_from_id(host, cid, 1)
                })
        }),
    }
}

fn find_campfire_result(host: &dyn Host, level: LevelRef, stack: &ItemStack) -> Option<(ItemStack, i32)> {
    // Fast O(1) lookup for all vanilla + Farmer's Delight fryables (exact 600t campfire -> 120t FD skillet -> 4.0s at PACE=1.5!)
    let id = stack.item().id(host);
    if let Some(fry) = dishes::find_fry(id.as_str())
        && let Some(out) = stack_from_id(host, fry.result, 1)
    {
        return Some((out, 600));
    }
    const KIND: &str = "minecraft:campfire_cooking";
    if let Some(one) = ItemStack::new(stack.item(), 1)
        && let Ok(ident) = Identifier::parse(KIND)
        && let Ok(Some(found)) = level.recipe_for(host, &ident, &mod_api::RecipeInput::Single(one))
    {
        return Some((found.output, 600));
    }
    None
}

fn is_heated(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3], kind: u8) -> bool {
    if kind == KIND_STOVE {
        return level
            .block_state(host, pos)
            .and_then(|b| host.block_state_string(b))
            .is_some_and(|s| s.contains("lit=true"));
    }
    let is_lit = |b: mod_api::BlockState| {
        host.block_state_string(b)
            .is_some_and(|s| !s.contains("lit=false"))
    };
    let is_heat_block = |b: mod_api::BlockState| {
        if host.block_in_tag(b.block(), "farmersdelight:heat_sources") == Some(true) {
            return is_lit(b);
        }
        let Some(bs) = host.block_state_string(b) else { return false };
        let id = block_id(&bs);
        if id == STOVE_ID || id.contains("campfire") || id.contains("furnace") {
            return bs.contains("lit=true");
        }
        id.contains("fire") || id.contains("lava") || id.contains("magma") || id.contains("blaze_burner")
    };
    let below = [pos[0], pos[1] - 1, pos[2]];
    let Some(b1) = level.block_state(host, below) else { return false };
    if is_heat_block(b1) {
        return true;
    }
    if host.block_in_tag(b1.block(), "farmersdelight:heat_conductors") == Some(true) {
        let below2 = [pos[0], pos[1] - 2, pos[2]];
        if let Some(b2) = level.block_state(host, below2) {
            return is_heat_block(b2);
        }
    }
    false
}

/// Exact `BoardLogic.restart()` cut mark generation (`SPOT_FROM=0.22..SPOT_TO=0.78`, `SPOT_JITTER=0.18`).
/// Spots step left-to-right across the item while cut lines run front-to-back (~90 deg +/- 8 deg),
/// slicing cleanly perpendicular across meats, fish, pies, loaves, and kelp rolls!
fn generate_cut_marks(chops: u8, seed: u64) -> (Vec<i16>, Vec<i16>) {
    let count = chops.max(1) as usize;
    let room = (0.78f32 - 0.22f32) / count as f32;
    let mut spots = Vec::with_capacity(count);
    let mut angles = Vec::with_capacity(count);
    let mut rng = seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut next_f = || -> f32 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        ((rng & 0xFFFF) as f32) / 65535.0
    };
    for i in 0..count {
        let base = 0.22 + room * (i as f32 + 0.5);
        let jitter = (next_f() * 2.0 - 1.0) * room * 0.18;
        let spot = (base + jitter).clamp(0.20, 0.80);
        let angle_deg = 90.0 + (next_f() * 2.0 - 1.0) * 8.0; // across the food (front-to-back +/- 8 deg)
        spots.push((spot * 1000.0).round() as i16);
        angles.push((angle_deg * 10.0).round() as i16);
    }
    (spots, angles)
}

fn take_from_inv_slot(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    slot: u32,
    want_count: u32,
) -> Option<(String, ItemStack)> {
    let slots = player.inventory_slots(&*host)?;
    let (_, stack) = slots.into_iter().find(|(s, _)| *s == slot)?;
    if stack.count() == 0 {
        return None;
    }
    let id = stack.item().id(&*host).as_str().to_owned();
    let take_n = want_count.min(stack.count()).max(1);
    let taken = ItemStack::new(stack.item(), take_n)?;
    if !player.is_creative(&*host).unwrap_or(false) {
        let left = stack.shrink(take_n);
        let _ = player.set_inventory_slot(host, slot, left);
    }
    Some((id, taken))
}

fn take_matching_inv(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    candidates: &[&str],
) -> Option<(String, ItemStack)> {
    let slots = player.inventory_slots(&*host)?;
    for (slot, stack) in slots {
        if stack.count() == 0 {
            continue;
        }
        let id = stack.item().id(&*host).as_str().to_owned();
        if candidates.iter().any(|c| *c == id) {
            return take_from_inv_slot(host, player, slot, 1);
        }
    }
    None
}

fn match_pot_preview(items: &[String]) -> Option<&'static dishes::PotRecipe> {
    if items.is_empty() {
        return None;
    }
    dishes::POT_RECIPES.iter().find(|r| {
        if r.ingredients.len() != items.len() {
            return false;
        }
        let mut used = vec![false; items.len()];
        for alts in r.ingredients {
            if let Some(pos) = items
                .iter()
                .enumerate()
                .position(|(i, id)| !used[i] && alts.iter().any(|a| *a == id.as_str()))
            {
                used[pos] = true;
            } else {
                return false;
            }
        }
        true
    })
}

fn sync_pot_nbt(host: &mut dyn ServerHost, be: BlockEntityRef, pos: [i32; 3], tick: u64, rt: &StationRuntime) {
    let mut patch = Compound::default();
    patch.insert(HO_BY_HAND.into(), Tag::Int(i32::from(rt.by_hand)));
    patch.insert(HO_ATTENDED.into(), Tag::Long(if rt.viewers.is_empty() { rt.last_touch_tick as i64 } else { tick as i64 }));
    patch.insert(HO_STIR_UNTIL.into(), Tag::Long(rt.stir_until as i64));
    patch.insert(HO_STIR_GRADE.into(), Tag::Int(i32::from(rt.skill.grade(tick as i64))));
    patch.insert(HO_SERVER_TICK.into(), Tag::Long(tick as i64));
    let _ = be.merge_data(host, patch);
    host.block_entity_sync(pos);
}

fn set_skillet_by_hand(host: &mut dyn ServerHost, be: BlockEntityRef, pos: [i32; 3], on: bool) {
    let mut patch = Compound::default();
    patch.insert(HO_BY_HAND.into(), Tag::Int(i32::from(on)));
    let _ = be.merge_data(host, patch);
    host.block_entity_sync(pos);
}

fn set_stove_mask(host: &mut dyn ServerHost, be: BlockEntityRef, pos: [i32; 3], by_hand: &[bool; 6]) {
    let mut mask = 0i32;
    for (i, &on) in by_hand.iter().enumerate() {
        if on {
            mask |= 1 << i;
        }
    }
    let mut patch = Compound::default();
    patch.insert("HandsOnStoveMask".into(), Tag::Int(mask));
    let _ = be.merge_data(host, patch);
    host.block_entity_sync(pos);
}

fn build_sync(
    host: &dyn ServerHost,
    level: LevelRef,
    dim: &str,
    pos: [i32; 3],
    kind: u8,
    open_focus: bool,
    viewer: Option<PlayerRef>,
) -> Option<StationSync> {
    let bs = level.block_state(host, pos).and_then(|b| host.block_state_string(b))?;
    let be = host.block_entity(level, pos)?;
    let tag = be.data(host).unwrap_or_default();
    let heated = is_heated(host, level, pos, kind);
    let facing = facing_code(&bs);
    let tick = dim_tick(dim);

    let rt = RUNTIME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(dim.to_owned(), pos))
        .cloned()
        .unwrap_or_default();

    let mut items = Vec::new();
    let mut meal_id = String::new();
    let mut meal_count = 0u8;
    let mut container_id = String::new();
    let mut preview_id = String::new();
    let mut cook_time = 0u16;
    let mut cook_total = 0u16;
    let mut chop_done = rt.chop_done;
    let mut chop_total = rt.chop_total;
    let mut mark_spots = rt.mark_spots.clone();
    let mut mark_angles = rt.mark_angles.clone();
    let mut needed_tool = String::new();
    let mut board_dish_ready = String::new();

    match kind {
        KIND_POT => {
            for slot in 0..6u32 {
                if let Some(st) = get_slot(host, be, slot) {
                    items.push(st.item().id(host).as_str().to_owned());
                }
            }
            cook_time = read_int(&tag, "CookTime").max(0) as u16;
            cook_total = read_int(&tag, "CookTimeTotal").max(0) as u16;
            if let Some(m) = read_pot_meal(host, &tag) {
                meal_id = m.item().id(host).as_str().to_owned();
                meal_count = m.count().min(64) as u8;
                if let Some(cont) = read_pot_container(host, &tag, Some(&m)) {
                    container_id = cont.item().id(host).as_str().to_owned();
                }
            } else if let Some(out) = get_slot(host, be, 7) {
                // Container-free meals (e.g. dumplings, cabbage rolls) or already-bowled meals in OUTPUT slot 7!
                meal_id = out.item().id(host).as_str().to_owned();
                meal_count = out.count().min(64) as u8;
                container_id.clear();
            }
            if let Some(prev) = match_pot_preview(&items) {
                preview_id = prev.result.to_owned();
                if cook_total == 0 {
                    cook_total = 200;
                }
            }
        }
        KIND_BOARD => {
            let parts = read_parts(&tag);
            if !parts.is_empty() {
                items = parts.clone();
                chop_done = 0;
                chop_total = 0;
                mark_spots.clear();
                mark_angles.clear();
                if let MatchResult::Complete(dish) = match_board(&parts) {
                    board_dish_ready = dish.result.to_owned();
                }
            } else if let Some(st) = get_slot(host, be, 0) {
                let id = st.item().id(host).as_str().to_owned();
                if let Some(cut) = dishes::find_cut(&id) {
                    chop_total = cut.chops;
                    needed_tool = cut.tool_kind.to_owned();
                    if mark_spots.len() != cut.chops as usize {
                        let (sp, an) = generate_cut_marks(cut.chops, tick ^ (pos[0] as u64 * 31 + pos[2] as u64));
                        mark_spots = sp;
                        mark_angles = an;
                    }
                } else {
                    chop_done = 0;
                    chop_total = 0;
                    mark_spots.clear();
                    mark_angles.clear();
                }
                items.push(id);
            } else {
                chop_done = 0;
                chop_total = 0;
                mark_spots.clear();
                mark_angles.clear();
            }
        }
        KIND_SKILLET => {
            if let Some(st) = get_slot(host, be, 0) {
                items.push(st.item().id(host).as_str().to_owned());
            }
        }
        KIND_STOVE => {
            // Fixed 6-entry array (`""` for empty spots) so client knows exact cast-iron grate slot indices!
            for slot in 0..6u32 {
                if let Some(st) = get_slot(host, be, slot) {
                    items.push(st.item().id(host).as_str().to_owned());
                } else {
                    items.push(String::new());
                }
            }
        }
        _ => {}
    }

    let cook_frac = if cook_total > 0 {
        (cook_time as f32 / cook_total as f32).clamp(0.0, 1.0)
    } else if meal_count > 0 {
        1.0
    } else {
        0.0
    };
    let broth_rgb = if kind == KIND_POT {
        dishes::blend_broth_color(&items, &meal_id, cook_frac) as i32
    } else {
        0
    };

    let mut bar_slots = Vec::new();
    let mut bar_items = Vec::new();
    let mut bar_counts = Vec::new();
    if let Some(p) = viewer
        && let Some(slots) = p.inventory_slots(host)
    {
        for (slot, stack) in slots {
            if slot >= 36 || stack.count() == 0 {
                continue;
            }
            let id = stack.item().id(host).as_str().to_owned();
            if dishes::usable_at_station(kind, &id) {
                bar_slots.push(slot as u16);
                bar_items.push(id);
                bar_counts.push(stack.count().min(99) as u8);
            }
        }
    }

    let skillet_count = if kind == KIND_SKILLET {
        get_slot(host, be, 0).map_or(0, |s| s.count().min(64) as u8)
    } else {
        0
    };
    let mut stove_down = [0u8; 6];
    let mut stove_up = [0u8; 6];
    let mut stove_ready = 0u8;
    for i in 0..6 {
        stove_down[i] = (rt.stove_down[i] * 255.0).round().clamp(0.0, 255.0) as u8;
        stove_up[i] = (rt.stove_up[i] * 255.0).round().clamp(0.0, 255.0) as u8;
        if rt.stove_ready[i] {
            stove_ready |= 1 << i;
        }
    }

    let stars_f = rt.skill.stars(tick as i64);
    Some(StationSync {
        open_focus,
        kind,
        x: pos[0],
        y: pos[1],
        z: pos[2],
        facing,
        heated,
        cook_time,
        cook_total,
        stir_stars_x100: (stars_f * 100.0).round().clamp(0.0, 300.0) as u16,
        stirred: tick < rt.stir_until,
        spoon_x: rt.spoon_x,
        spoon_z: rt.spoon_z,
        chop_done,
        chop_total,
        mark_spots,
        mark_angles,
        needed_tool,
        board_dish_ready,
        fry_down: (rt.fry_down * 1000.0).round().clamp(0.0, 1000.0) as u16,
        fry_up: (rt.fry_up * 1000.0).round().clamp(0.0, 1000.0) as u16,
        fry_ready: rt.fry_ready,
        toss_seq: rt.toss_seq,
        skillet_count,
        stove_down: stove_down.to_vec(),
        stove_up: stove_up.to_vec(),
        stove_ready,
        stove_toss_seq: rt.stove_toss_seq.to_vec(),
        broth_rgb,
        meal_count,
        meal_id,
        container_id,
        preview_id,
        items,
        bar_slots,
        bar_items,
        bar_counts,
        reward_seq: rt.reward_seq,
        reward_id: rt.reward_id.clone(),
        reward_count: rt.reward_count,
    })
}

fn broadcast_station(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    pos: [i32; 3],
    kind: u8,
    focus_player: Option<PlayerRef>,
) {
    let Some(tx) = SYNC_CLIENT.get() else { return };
    let viewers: Vec<PlayerRef> = {
        let rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
        rt.get(&(dim.to_owned(), pos))
            .map(|e| e.viewers.clone())
            .unwrap_or_default()
    };
    if let Some(p) = focus_player
        && let Some(sync) = build_sync(&*host, level, dim, pos, kind, true, Some(p))
    {
        let _ = tx.send(host, p, &sync);
    }
    for v in &viewers {
        if focus_player == Some(*v) {
            continue;
        }
        if let Some(sync) = build_sync(&*host, level, dim, pos, kind, false, Some(*v)) {
            let _ = tx.send(host, *v, &sync);
        }
    }
    if let Some(ambient) = build_sync(&*host, level, dim, pos, kind, false, None) {
        let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        let _ = tx.send_near(host, level, at, 24.0, focus_player, &ambient);
    }
}

fn handle_pot_action(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    player: PlayerRef,
    pos: [i32; 3],
    tick: u64,
    act: &StationAction,
) {
    let Some(be) = host.block_entity(level, pos) else { return };
    ensure_slots(host, be, 8);

    match act.op {
        OP_ADD_INV_SLOT => {
            let empty_slot = (0..6u32).find(|&s| get_slot(&*host, be, s).is_none());
            let Some(target_slot) = empty_slot else { return };
            let want = if act.x_norm != 0 { 16 } else { 1 };
            let Some((id, taken)) = take_from_inv_slot(host, player, act.arg as u32, want) else {
                return;
            };
            if dishes::is_container(&id) {
                if get_slot(&*host, be, 6).is_none() {
                    set_slot(host, be, 6, Some(taken));
                    host.block_entity_sync(pos);
                } else {
                    give_or_drop(host, level, player, pos, taken);
                }
                return;
            }
            if set_slot(host, be, target_slot, Some(taken)) {
                let snap = {
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.kind = KIND_POT;
                    entry.by_hand = true;
                    entry.clone()
                };
                sync_pot_nbt(host, be, pos, tick, &snap);
                play_sound(host, level, "handson_delight:pot.plop", pos, 0.72, 1.0);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.bubble, 6);
                }
            }
        }
        OP_FILL_RECIPE => {
            let Some(rec) = dishes::POT_RECIPES.iter().find(|r| r.result == act.recipe_id) else {
                return;
            };
            let mut added = 0u32;
            for alts in rec.ingredients {
                let Some(empty_slot) = (0..6u32).find(|&s| get_slot(&*host, be, s).is_none()) else {
                    break;
                };
                if let Some((_, one)) = take_matching_inv(host, player, alts) {
                    if set_slot(host, be, empty_slot, Some(one)) {
                        added += 1;
                    }
                }
            }
            if added > 0 {
                let snap = {
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.kind = KIND_POT;
                    entry.by_hand = true;
                    entry.clone()
                };
                sync_pot_nbt(host, be, pos, tick, &snap);
                play_sound(host, level, "handson_delight:pot.plop", pos, 0.78, 1.0);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.bubble, 8);
                }
            }
        }
        OP_STIR => {
            // Exact `PotLogic.ACTION_STIR`: ladle moved to `(x, z)` in [-1..1] by player's hand!
            let x = (act.x_norm as f32 / 1000.0).clamp(-1.0, 1.0);
            let z = (act.z_norm as f32 / 1000.0).clamp(-1.0, 1.0);
            let heated = is_heated(&*host, level, pos, KIND_POT);
            let mut pot_items = Vec::new();
            for slot in 0..6u32 {
                if let Some(st) = get_slot(&*host, be, slot) {
                    pot_items.push(st.item().id(&*host).as_str().to_owned());
                }
            }
            let pot_data = be.data(&*host).unwrap_or_default();
            let cooking_now = heated
                && (read_int(&pot_data, "CookTimeTotal") > 0 || match_pot_preview(&pot_items).is_some());

            let (snap, play_stir_sfx, leveled_star) = {
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                let entry = rt.entry((dim.to_owned(), pos)).or_default();
                entry.kind = KIND_POT;
                entry.by_hand = true;
                let prev_grade = entry.skill.grade(tick as i64);
                entry.stir_until = tick + STIR_TICKS;
                entry.spoon_x = act.x_norm.clamp(-1000, 1000);
                entry.spoon_z = act.z_norm.clamp(-1000, 1000);
                entry.skill.record_move(
                    tick as i64,
                    act.client_ticks,
                    x,
                    z,
                    cooking_now,
                    3,
                );
                let new_grade = entry.skill.grade(tick as i64);
                let sfx = tick.saturating_sub(entry.last_stir_sound_tick) >= 7;
                if sfx {
                    entry.last_stir_sound_tick = tick;
                }
                (entry.clone(), sfx, (new_grade > prev_grade).then_some(new_grade))
            };
            sync_pot_nbt(host, be, pos, tick, &snap);
            if play_stir_sfx {
                play_sound(host, level, "handson_delight:pot.stir", pos, 0.55, 1.0);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.bubble, 2);
                }
            }
            if let Some(stars) = leveled_star {
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.happy, 5);
                }
                play_sound(
                    host,
                    level,
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.4,
                    0.9 + stars as f32 * 0.22,
                );
            }
        }
        OP_SCOOP_MEAL => {
            let data = be.data(&*host).unwrap_or_default();
            let scoop_all = act.x_norm != 0;
            // First check MEAL NBT (unbowled soup/stew waiting in pot); if empty, also check OUTPUT slot 7!
            if let Some(mut meal) = read_pot_meal(&*host, &data) {
                let meal_id_str = meal.item().id(&*host).as_str().to_owned();
                let needed = read_pot_container(&*host, &data, Some(&meal))
                    .map(|c| c.item().id(&*host).as_str().to_owned())
                    .unwrap_or_default();
                let mut scooped = 0u32;
                loop {
                    if meal.count() == 0 {
                        break;
                    }
                    if !needed.is_empty() {
                        let consumed = if act.arg != u16::MAX {
                            take_from_inv_slot(host, player, act.arg as u32, 1)
                                .filter(|(id, _)| *id == needed)
                                .is_some()
                        } else {
                            take_matching_inv(host, player, &[needed.as_str()]).is_some()
                        };
                        if !consumed {
                            break;
                        }
                    }
                    if let Some(one) = single_copy(&meal) {
                        give_or_drop(host, level, player, pos, one);
                        scooped += 1;
                    }
                    if let Some(rem) = meal.clone().shrink(1) {
                        meal = rem;
                        if let Some(tag) = meal.to_nbt(&*host) {
                            let mut next = Compound::default();
                            next.insert(POT_MEAL.into(), Tag::Compound(tag));
                            let _ = be.merge_data(host, next);
                            host.block_entity_sync(pos);
                        }
                        if !scoop_all {
                            break;
                        }
                    } else {
                        // Exact `pot.rs:350`: empty compound merges into nothing, so `Tag::Int(0)` clears MEAL!
                        let mut next = Compound::default();
                        next.insert(POT_MEAL.into(), Tag::Int(0));
                        next.insert(POT_CONTAINER.into(), Tag::Int(0));
                        let _ = be.merge_data(host, next);
                        host.block_entity_sync(pos);
                        break;
                    }
                }
                if scooped > 0 {
                    record_reward(dim, pos, &meal_id_str, scooped);
                    play_sound(host, level, "handson_delight:pot.scoop", pos, 0.8, 1.0);
                    if let Some(p) = PARTICLES.get() {
                        spawn_fx(host, level, pos, p.happy, 4);
                    }
                } else if !needed.is_empty() {
                    // Player lacks the required bowl/bottle: soft knock refusal!
                    play_sound(host, level, "minecraft:block.wood.hit", pos, 0.4, 1.5);
                }
            } else if let Some(out) = get_slot(&*host, be, 7) {
                let out_id = out.item().id(&*host).as_str().to_owned();
                let take_n = if scoop_all { out.count() } else { 1 };
                if let Some(give) = ItemStack::new(out.item(), take_n) {
                    let rem = out.clone().shrink(take_n);
                    set_slot(host, be, 7, rem);
                    host.block_entity_sync(pos);
                    give_or_drop(host, level, player, pos, give);
                    record_reward(dim, pos, &out_id, take_n);
                    play_sound(host, level, "handson_delight:pot.scoop", pos, 0.8, 1.0);
                    if let Some(p) = PARTICLES.get() {
                        spawn_fx(host, level, pos, p.happy, 4);
                    }
                }
            }
        }
        OP_POP_LAST => {
            for slot in (0..6u32).rev() {
                if let Some(st) = get_slot(&*host, be, slot) {
                    set_slot(host, be, slot, None);
                    host.block_entity_sync(pos);
                    give_or_drop(host, level, player, pos, st);
                    play_sound(host, level, "minecraft:entity.item.pickup", pos, 0.5, 1.1);
                    break;
                }
            }
        }
        _ => {}
    }
}

/// Find the matching tool slot for `tool_kind` (preferring explicit carried `preferred_slot`).
/// STRICT 1:1 `BoardLogic.chop`: NEVER bypassed even in Creative Mode!
fn find_cutting_tool(
    host: &dyn ServerHost,
    player: PlayerRef,
    tool_kind: &str,
    preferred_slot: Option<u32>,
) -> Option<(u32, ItemStack)> {
    let slots = player.inventory_slots(host)?;
    if let Some(pref) = preferred_slot {
        if let Some((s, st)) = slots.iter().find(|(s, _)| *s == pref)
            && st.count() > 0
            && dishes::is_tool_for(st.item().id(host).as_str(), tool_kind)
        {
            return Some((*s, st.clone()));
        }
        // If the player explicitly held a WRONG item on their cursor, do NOT silently switch tools!
        return None;
    }
    for (s, st) in slots {
        if st.count() > 0 && dishes::is_tool_for(st.item().id(host).as_str(), tool_kind) {
            return Some((s, st));
        }
    }
    None
}

fn handle_board_action(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    player: PlayerRef,
    pos: [i32; 3],
    tick: u64,
    act: &StationAction,
) {
    let Some(be) = host.block_entity(level, pos) else { return };
    ensure_slots(host, be, 1);

    match act.op {
        OP_CARVE_TOOL => {
            let tag = be.data(&*host).unwrap_or_default();
            if !read_parts(&tag).is_empty() || get_slot(&*host, be, 0).is_some() {
                return;
            }
            let Some((id, one)) = take_from_inv_slot(host, player, act.arg as u32, 1) else {
                return;
            };
            if !dishes::is_knife(&id) && !dishes::is_axe(&id) {
                give_or_drop(host, level, player, pos, one);
                return;
            }
            if set_slot(host, be, 0, Some(one)) {
                let mut patch = Compound::default();
                patch.insert("IsItemCarved".into(), Tag::Byte(1));
                let _ = be.merge_data(host, patch);
                host.block_entity_sync(pos);
                play_sound(host, level, "farmersdelight:block.cutting_board.carve_tool", pos, 0.9, 0.9);
            }
        }
        OP_ADD_INV_SLOT => {
            // Exact `BoardLogic.place`: tools never get placed as food on the board!
            if let Some(slots) = player.inventory_slots(&*host)
                && let Some((_, st)) = slots.iter().find(|(s, _)| *s == act.arg as u32)
            {
                let id_ident = st.item().id(&*host);
                let id = id_ident.as_str();
                if dishes::is_knife(id) || dishes::is_axe(id) {
                    return;
                }
            }
            let Some((id, one)) = take_from_inv_slot(host, player, act.arg as u32, 1) else {
                return;
            };
            let tag = be.data(&*host).unwrap_or_default();
            let mut parts = read_parts(&tag);

            if parts.is_empty() && get_slot(&*host, be, 0).is_none() {
                if let Some(cut) = dishes::find_cut(&id) {
                    set_slot(host, be, 0, Some(one));
                    let mut patch = Compound::default();
                    patch.insert("IsItemCarved".into(), Tag::Byte(0));
                    let _ = be.merge_data(host, patch);
                    host.block_entity_sync(pos);
                    let (spots, angles) = generate_cut_marks(cut.chops, tick ^ (pos[0] as u64 * 131 + pos[2] as u64));
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.kind = KIND_BOARD;
                    entry.chop_done = 0;
                    entry.chop_total = cut.chops;
                    entry.mark_spots = spots;
                    entry.mark_angles = angles;
                    play_sound(host, level, "farmersdelight:block.cutting_board.place_item", pos, 0.8, 1.1);
                    return;
                }
                let trial = vec![id.clone()];
                if matches!(match_board(&trial), MatchResult::Partial) {
                    let _ = be.merge_data(host, write_parts_patch(&trial));
                    set_slot(host, be, 0, Some(one));
                    host.block_entity_sync(pos);
                    play_sound(host, level, "farmersdelight:block.cutting_board.place_item", pos, 0.8, 1.1);
                    return;
                }
                set_slot(host, be, 0, Some(one));
                host.block_entity_sync(pos);
                play_sound(host, level, "farmersdelight:block.cutting_board.place_item", pos, 0.8, 1.1);
                return;
            }

            if parts.is_empty()
                && let Some(cur) = get_slot(&*host, be, 0)
            {
                parts.push(cur.item().id(&*host).as_str().to_owned());
            }
            let mut trial = parts.clone();
            trial.push(id.clone());
            match match_board(&trial) {
                MatchResult::Complete(recipe) => {
                    let _ = be.merge_data(host, write_parts_patch(&[]));
                    set_slot(host, be, 0, None);
                    host.block_entity_sync(pos);
                    if let Some(out) = stack_from_id(&*host, recipe.result, recipe.count) {
                        give_or_drop(host, level, player, pos, out);
                        record_reward(dim, pos, recipe.result, recipe.count);
                    }
                    play_sound(host, level, "minecraft:entity.player.levelup", pos, 0.45, 1.4);
                    if let Some(p) = PARTICLES.get() {
                        spawn_fx(host, level, pos, p.happy, 8);
                    }
                }
                MatchResult::Partial => {
                    let _ = be.merge_data(host, write_parts_patch(&trial));
                    set_slot(host, be, 0, Some(one));
                    host.block_entity_sync(pos);
                    play_sound(host, level, "farmersdelight:block.cutting_board.place_item", pos, 0.8, 1.2);
                }
                MatchResult::None => {
                    give_or_drop(host, level, player, pos, one);
                    play_sound(host, level, "minecraft:block.wood.hit", pos, 0.35, 1.4);
                }
            }
        }
        OP_CHOP => {
            // Exact `BoardLogic.chop`: sequential mark check, CHOP_GAP=3, STRICT real tool check (even in Creative!)
            let Some(on_board) = get_slot(&*host, be, 0) else { return };
            let cur_id = on_board.item().id(&*host).as_str().to_owned();
            let Some(cut) = dishes::find_cut(&cur_id) else {
                return;
            };
            let preferred_slot = if act.x_norm >= 0 { Some(act.x_norm as u32) } else { None };
            let Some((tool_slot, tool_stack)) = find_cutting_tool(&*host, player, cut.tool_kind, preferred_slot) else {
                // Refused: NO matching knife/axe! Play soft knock sound only.
                play_sound(host, level, "minecraft:block.wood.hit", pos, 0.3, 1.6);
                return;
            };

            let result = {
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                let entry = rt.entry((dim.to_owned(), pos)).or_default();
                entry.kind = KIND_BOARD;
                if tick.saturating_sub(entry.last_chop_tick) < CHOP_GAP {
                    return;
                }
                if act.arg as u8 != entry.chop_done {
                    return;
                }
                entry.last_chop_tick = tick;
                entry.chop_total = cut.chops;
                entry.chop_done = entry.chop_done.saturating_add(1);
                if entry.chop_done >= cut.chops {
                    entry.chop_done = 0;
                    entry.chop_total = 0;
                    entry.mark_spots.clear();
                    entry.mark_angles.clear();
                    true
                } else {
                    false
                }
            };
            play_sound(host, level, "farmersdelight:block.cutting_board.knife_cut", pos, 0.85, 1.1);
            if result {
                set_slot(host, be, 0, None);
                host.block_entity_sync(pos);
                // Exact `BoardLogic.java:692`: wear 1 durability off the cutting tool in Survival mode!
                if !player.is_creative(&*host).unwrap_or(false)
                    && let Some(mut nbt) = tool_stack.to_nbt(&*host)
                {
                    let max_dmg = 250; // conservative wear; breaks if item tracks damage via components
                    let cur_dmg = match nbt.get(&"components".into()) {
                        Some(Tag::Compound(comp)) => match comp.get(&"minecraft:damage".into()) {
                            Some(Tag::Int(d)) => *d,
                            _ => 0,
                        },
                        _ => 0,
                    };
                    let next_dmg = cur_dmg + 1;
                    let mut comp = match nbt.get(&"components".into()) {
                        Some(Tag::Compound(c)) => c.clone(),
                        _ => Compound::default(),
                    };
                    comp.insert("minecraft:damage".into(), Tag::Int(next_dmg));
                    nbt.insert("components".into(), Tag::Compound(comp));
                    if next_dmg < max_dmg
                        && let Some(worn) = ItemStack::from_nbt(&*host, &nbt)
                    {
                        let _ = player.set_inventory_slot(host, tool_slot, Some(worn));
                    }
                }
                if let Some(out) = stack_from_id(&*host, cut.result, cut.count) {
                    give_or_drop(host, level, player, pos, out);
                    record_reward(dim, pos, cut.result, cut.count);
                }
                if let Some((extra_id, extra_cnt)) = cut.extra
                    && let Some(ex) = stack_from_id(&*host, extra_id, extra_cnt)
                {
                    give_or_drop(host, level, player, pos, ex);
                }
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.happy, 5);
                }
            }
        }
        OP_ASSEMBLE => {
            let tag = be.data(&*host).unwrap_or_default();
            let parts = read_parts(&tag);
            if let MatchResult::Complete(recipe) = match_board(&parts) {
                let _ = be.merge_data(host, write_parts_patch(&[]));
                set_slot(host, be, 0, None);
                host.block_entity_sync(pos);
                if let Some(out) = stack_from_id(&*host, recipe.result, recipe.count) {
                    give_or_drop(host, level, player, pos, out);
                }
                play_sound(host, level, "minecraft:entity.player.levelup", pos, 0.45, 1.4);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.happy, 8);
                }
            }
        }
        OP_FILL_RECIPE => {
            if let Some(dish) = dishes::DISHES.iter().find(|d| d.result == act.recipe_id) {
                let tag = be.data(&*host).unwrap_or_default();
                let mut parts = read_parts(&tag);
                if parts.is_empty() && get_slot(&*host, be, 0).is_none() {
                    if let Some((bid, one)) = take_matching_inv(host, player, &[dish.base]) {
                        parts.push(bid);
                        set_slot(host, be, 0, Some(one));
                    }
                }
                for alts in dish.additions {
                    if parts.is_empty() {
                        break;
                    }
                    if let Some((aid, one)) = take_matching_inv(host, player, alts) {
                        parts.push(aid);
                        set_slot(host, be, 0, Some(one));
                    }
                }
                match match_board(&parts) {
                    MatchResult::Complete(recipe) => {
                        let _ = be.merge_data(host, write_parts_patch(&[]));
                        set_slot(host, be, 0, None);
                        host.block_entity_sync(pos);
                        if let Some(out) = stack_from_id(&*host, recipe.result, recipe.count) {
                            give_or_drop(host, level, player, pos, out);
                        }
                        play_sound(host, level, "minecraft:entity.player.levelup", pos, 0.45, 1.4);
                        if let Some(p) = PARTICLES.get() {
                            spawn_fx(host, level, pos, p.happy, 8);
                        }
                    }
                    MatchResult::Partial => {
                        let _ = be.merge_data(host, write_parts_patch(&parts));
                        host.block_entity_sync(pos);
                        play_sound(host, level, "farmersdelight:block.cutting_board.place_item", pos, 0.8, 1.2);
                    }
                    MatchResult::None => {}
                }
            } else if let Some(cut) = dishes::CUT_RECIPES.iter().find(|r| r.result == act.recipe_id) {
                if get_slot(&*host, be, 0).is_none()
                    && let Some((_, one)) = take_matching_inv(host, player, &[cut.input])
                {
                    set_slot(host, be, 0, Some(one));
                    host.block_entity_sync(pos);
                    let (spots, angles) = generate_cut_marks(cut.chops, tick ^ (pos[0] as u64 * 131 + pos[2] as u64));
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.kind = KIND_BOARD;
                    entry.chop_done = 0;
                    entry.chop_total = cut.chops;
                    entry.mark_spots = spots;
                    entry.mark_angles = angles;
                    play_sound(host, level, "farmersdelight:block.cutting_board.place_item", pos, 0.8, 1.1);
                }
            }
        }
        OP_POP_LAST => {
            let tag = be.data(&*host).unwrap_or_default();
            let mut parts = read_parts(&tag);
            if let Some(last) = parts.pop() {
                if let Some(st) = stack_from_id(&*host, &last, 1) {
                    give_or_drop(host, level, player, pos, st);
                }
                let _ = be.merge_data(host, write_parts_patch(&parts));
                let top = parts.last().and_then(|id| stack_from_id(&*host, id, 1));
                set_slot(host, be, 0, top);
                host.block_entity_sync(pos);
                play_sound(host, level, "farmersdelight:block.cutting_board.remove_item", pos, 0.8, 1.0);
            } else if let Some(st) = get_slot(&*host, be, 0) {
                set_slot(host, be, 0, None);
                let mut patch = Compound::default();
                patch.insert("IsItemCarved".into(), Tag::Byte(0));
                let _ = be.merge_data(host, patch);
                host.block_entity_sync(pos);
                give_or_drop(host, level, player, pos, st);
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(entry) = rt.get_mut(&(dim.to_owned(), pos)) {
                    entry.chop_done = 0;
                    entry.chop_total = 0;
                    entry.mark_spots.clear();
                    entry.mark_angles.clear();
                }
                play_sound(host, level, "farmersdelight:block.cutting_board.remove_item", pos, 0.8, 1.0);
            }
        }
        _ => {}
    }
}

fn handle_skillet_action(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    player: PlayerRef,
    pos: [i32; 3],
    kind: u8,
    tick: u64,
    act: &StationAction,
) {
    let Some(be) = host.block_entity(level, pos) else { return };
    let cap = if kind == KIND_STOVE { 6u32 } else { 1u32 };
    ensure_slots(host, be, cap);

    match act.op {
        OP_ADD_INV_SLOT => {
            let empty_slot = (0..cap).find(|&s| get_slot(&*host, be, s).is_none());
            let Some(slot) = empty_slot else { return };
            let want = if act.x_norm != 0 && kind == KIND_SKILLET { SKILLET_BATCH } else { 1 };
            let Some((_id, taken)) = take_from_inv_slot(host, player, act.arg as u32, want) else {
                return;
            };
            if find_campfire_result(&*host, level, &taken).is_none() {
                give_or_drop(host, level, player, pos, taken);
                return;
            }
            let is_egg = _id == "minecraft:egg";
            if set_slot(host, be, slot, Some(taken)) {
                if kind == KIND_SKILLET {
                    set_skillet_by_hand(host, be, pos, true);
                } else {
                    host.block_entity_sync(pos);
                }
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                let entry = rt.entry((dim.to_owned(), pos)).or_default();
                entry.kind = kind;
                entry.by_hand = true;
                entry.fry_down = 0.0;
                entry.fry_up = 0.0;
                entry.fry_ready = false;
                if is_egg {
                    play_sound(host, level, "minecraft:entity.turtle.egg_crack", pos, 0.45, 1.5);
                }
                play_sound(host, level, "farmersdelight:block.skillet.add_food", pos, 0.75, 1.05);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.smoke, 1);
                }
            }
        }
        OP_FILL_RECIPE => {
            if let Some(fry) = dishes::FRY_RECIPES.iter().find(|r| r.result == act.recipe_id)
                && let Some(slot) = (0..cap).find(|&s| get_slot(&*host, be, s).is_none())
                && let Some((_, one)) = take_matching_inv(host, player, &[fry.input])
            {
                if set_slot(host, be, slot, Some(one)) {
                    if kind == KIND_SKILLET {
                        set_skillet_by_hand(host, be, pos, true);
                    } else {
                        host.block_entity_sync(pos);
                    }
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.kind = kind;
                    entry.by_hand = true;
                    entry.fry_down = 0.0;
                    entry.fry_up = 0.0;
                    entry.fry_ready = false;
                    play_sound(host, level, "farmersdelight:block.skillet.add_food", pos, 0.75, 1.05);
                }
            }
        }
        OP_TOSS_OR_TAKE => {
            let Some(slot) = (0..cap).find(|&s| get_slot(&*host, be, s).is_some()) else { return };
            let Some(st) = get_slot(&*host, be, slot) else { return };
            let is_one_sided = st.item().id(&*host).as_str() == "minecraft:egg";
            let (take_ready, tossed) = {
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                let entry = rt.entry((dim.to_owned(), pos)).or_default();
                if entry.fry_ready {
                    entry.fry_down = 0.0;
                    entry.fry_up = 0.0;
                    entry.fry_ready = false;
                    entry.by_hand = false;
                    (true, false)
                } else if !is_one_sided && tick.saturating_sub(entry.last_turn_tick) >= TURN_GAP {
                    entry.last_turn_tick = tick;
                    std::mem::swap(&mut entry.fry_down, &mut entry.fry_up);
                    entry.toss_seq = entry.toss_seq.wrapping_add(1);
                    (false, true)
                } else {
                    (false, false)
                }
            };
            if take_ready {
                set_slot(host, be, slot, None);
                if kind == KIND_SKILLET {
                    set_skillet_by_hand(host, be, pos, false);
                } else {
                    host.block_entity_sync(pos);
                }
                let took_id = st.item().id(&*host).as_str().to_owned();
                let took_cnt = st.count();
                give_or_drop(host, level, player, pos, st);
                record_reward(dim, pos, &took_id, took_cnt);
                play_sound(host, level, "minecraft:entity.item.pickup", pos, 0.55, 1.3);
            } else if tossed {
                play_sound(host, level, "minecraft:block.lantern.step", pos, 0.4, 0.9);
                play_sound(host, level, "farmersdelight:block.skillet.sizzle", pos, 0.6, 1.15);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.smoke, 1);
                }
            }
        }
        OP_POP_LAST => {
            for slot in (0..cap).rev() {
                if let Some(st) = get_slot(&*host, be, slot) {
                    set_slot(host, be, slot, None);
                    if kind == KIND_SKILLET {
                        set_skillet_by_hand(host, be, pos, false);
                    } else {
                        host.block_entity_sync(pos);
                    }
                    give_or_drop(host, level, player, pos, st);
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(entry) = rt.get_mut(&(dim.to_owned(), pos)) {
                        entry.fry_down = 0.0;
                        entry.fry_up = 0.0;
                        entry.fry_ready = false;
                        entry.by_hand = false;
                    }
                    play_sound(host, level, "minecraft:entity.item.pickup", pos, 0.5, 1.1);
                    break;
                }
            }
        }
        _ => {}
    }
}

/// Exact `StoveLogic.java` 6-spot cast-iron grill action handler:
/// place onto specific spot (`x_norm` in 0..=5) or fill free spot,
/// flip individual piece (`OP_TOSS_OR_TAKE`, `arg = spot 0..5`, `STOVE_TURN_GAP = 6`),
/// take finished piece or right-clicked piece (`OP_POP_LAST`, `arg = spot 0..5` or `u16::MAX`).
fn handle_stove_action(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    player: PlayerRef,
    pos: [i32; 3],
    tick: u64,
    act: &StationAction,
) {
    let Some(be) = host.block_entity(level, pos) else { return };
    ensure_slots(host, be, 6);

    match act.op {
        OP_ADD_INV_SLOT => {
            let target_spot = if (0..6).contains(&act.x_norm) {
                let s = act.x_norm as u32;
                if get_slot(&*host, be, s).is_none() {
                    Some(s)
                } else {
                    (0..6u32).find(|&k| get_slot(&*host, be, k).is_none())
                }
            } else {
                (0..6u32).find(|&k| get_slot(&*host, be, k).is_none())
            };
            let Some(spot) = target_spot else { return };
            let Some((_id, one)) = take_from_inv_slot(host, player, act.arg as u32, 1) else {
                return;
            };
            if find_campfire_result(&*host, level, &one).is_none() {
                give_or_drop(host, level, player, pos, one);
                play_sound(host, level, "minecraft:block.wood.hit", pos, 0.35, 1.4);
                return;
            }
            if set_slot(host, be, spot, Some(one)) {
                let mask_arr = {
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.kind = KIND_STOVE;
                    let idx = spot as usize;
                    entry.stove_by_hand[idx] = true;
                    entry.stove_down[idx] = 0.0;
                    entry.stove_up[idx] = 0.0;
                    entry.stove_ready[idx] = false;
                    entry.stove_by_hand
                };
                set_stove_mask(host, be, pos, &mask_arr);
                play_sound(host, level, "farmersdelight:block.skillet.add_food", pos, 0.65, 1.1);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.smoke, 3);
                }
            }
        }
        OP_FILL_RECIPE => {
            if let Some(fry) = dishes::FRY_RECIPES.iter().find(|r| r.result == act.recipe_id)
                && let Some(spot) = (0..6u32).find(|&k| get_slot(&*host, be, k).is_none())
                && let Some((_, one)) = take_matching_inv(host, player, &[fry.input])
                && set_slot(host, be, spot, Some(one))
            {
                let mask_arr = {
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.kind = KIND_STOVE;
                    let idx = spot as usize;
                    entry.stove_by_hand[idx] = true;
                    entry.stove_down[idx] = 0.0;
                    entry.stove_up[idx] = 0.0;
                    entry.stove_ready[idx] = false;
                    entry.stove_by_hand
                };
                set_stove_mask(host, be, pos, &mask_arr);
                play_sound(host, level, "farmersdelight:block.skillet.add_food", pos, 0.65, 1.1);
            }
        }
        OP_TOSS_OR_TAKE => {
            let spot = if (act.arg as usize) < 6 && get_slot(&*host, be, act.arg as u32).is_some() {
                act.arg as usize
            } else {
                let Some(found) = (0..6usize).find(|&i| get_slot(&*host, be, i as u32).is_some()) else {
                    return;
                };
                found
            };
            let Some(st) = get_slot(&*host, be, spot as u32) else { return };
            let is_one_sided = st.item().id(&*host).as_str() == "minecraft:egg";
            let (take_ready, turned, mask_arr) = {
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                let entry = rt.entry((dim.to_owned(), pos)).or_default();
                entry.kind = KIND_STOVE;
                if entry.stove_ready[spot] {
                    entry.stove_down[spot] = 0.0;
                    entry.stove_up[spot] = 0.0;
                    entry.stove_ready[spot] = false;
                    entry.stove_by_hand[spot] = false;
                    (true, false, entry.stove_by_hand)
                } else if !is_one_sided && tick.saturating_sub(entry.stove_last_turn[spot]) >= STOVE_TURN_GAP {
                    entry.stove_last_turn[spot] = tick;
                    entry.stove_by_hand[spot] = true;
                    std::mem::swap(&mut entry.stove_down[spot], &mut entry.stove_up[spot]);
                    entry.stove_toss_seq[spot] = entry.stove_toss_seq[spot].wrapping_add(1);
                    (false, true, entry.stove_by_hand)
                } else {
                    (false, false, entry.stove_by_hand)
                }
            };
            if take_ready {
                set_slot(host, be, spot as u32, None);
                set_stove_mask(host, be, pos, &mask_arr);
                let took_id = st.item().id(&*host).as_str().to_owned();
                let took_cnt = st.count();
                give_or_drop(host, level, player, pos, st);
                record_reward(dim, pos, &took_id, took_cnt);
                play_sound(host, level, "minecraft:entity.item.pickup", pos, 0.55, 1.3);
            } else if turned {
                set_stove_mask(host, be, pos, &mask_arr);
                play_sound(host, level, "farmersdelight:block.skillet.sizzle", pos, 0.55, 1.2);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.smoke, 3);
                }
            }
        }
        OP_POP_LAST => {
            let target = if (act.arg as usize) < 6 && get_slot(&*host, be, act.arg as u32).is_some() {
                Some(act.arg as usize)
            } else {
                (0..6usize).rev().find(|&i| get_slot(&*host, be, i as u32).is_some())
            };
            if let Some(spot) = target
                && let Some(st) = get_slot(&*host, be, spot as u32)
            {
                set_slot(host, be, spot as u32, None);
                let mask_arr = {
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.stove_down[spot] = 0.0;
                    entry.stove_up[spot] = 0.0;
                    entry.stove_ready[spot] = false;
                    entry.stove_by_hand[spot] = false;
                    entry.stove_by_hand
                };
                set_stove_mask(host, be, pos, &mask_arr);
                give_or_drop(host, level, player, pos, st);
                play_sound(host, level, "minecraft:entity.item.pickup", pos, 0.5, 1.1);
            }
        }
        _ => {}
    }
}

fn server_tick_stations(host: &mut dyn ServerHost) {
    let dim = host.dimension().to_owned();
    let tick = advance_dim_tick(&dim);

    // 1. Drain incoming actions
    let actions: Vec<(PlayerRef, StationAction)> = {
        let mut q = PENDING_ACTIONS.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(p, _)| {
            p.level(&*host)
                .and_then(|l| l.dimension().id(&*host))
                .is_some_and(|d| d.as_str() == dim)
        });
        *q = rest;
        mine
    };

    for (player, act) in actions {
        let Some(level) = player.level(&*host) else { continue };
        let pos = [act.x, act.y, act.z];
        if act.op == OP_CLOSE {
            let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = rt.get_mut(&(dim.clone(), pos)) {
                entry.viewers.retain(|v| *v != player);
                entry.last_touch_tick = tick;
            }
            continue;
        }
        {
            let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
            let entry = rt.entry((dim.clone(), pos)).or_default();
            entry.kind = act.kind;
            entry.last_touch_tick = tick;
            if !entry.viewers.contains(&player) {
                entry.viewers.push(player);
            }
        }
        match act.kind {
            KIND_POT => handle_pot_action(host, level, &dim, player, pos, tick, &act),
            KIND_BOARD => handle_board_action(host, level, &dim, player, pos, tick, &act),
            KIND_SKILLET => handle_skillet_action(host, level, &dim, player, pos, act.kind, tick, &act),
            KIND_STOVE => handle_stove_action(host, level, &dim, player, pos, tick, &act),
            _ => {}
        }
        broadcast_station(host, level, &dim, pos, act.kind, None);
        if let Some(tx) = SYNC_CLIENT.get()
            && let Some(sync) = build_sync(&*host, level, &dim, pos, act.kind, false, Some(player))
        {
            let _ = tx.send(host, player, &sync);
        }
    }

    // 2. Tick active runtime stations (Pot attendance clock + Skillet & Stove two-sided frying)
    // CRITICAL: use `host.level(&dim)` directly so stations keep cooking even after closing/walking away!
    let Some(level) = host.level(&dim) else { return };
    let keys: Vec<([i32; 3], u8)> = {
        let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
        rt.retain(|_, v| {
            let active_work = v.by_hand || v.stove_by_hand.iter().any(|&b| b) || !v.viewers.is_empty();
            active_work || tick.saturating_sub(v.last_touch_tick) < 2400
        });
        rt.iter()
            .filter(|((d, _), _)| d == &dim)
            .map(|((_, p), v)| (*p, v.kind))
            .collect()
    };

    for (pos, kind) in keys {
        let heated = is_heated(&*host, level, pos, kind);
        match kind {
            KIND_POT => {
                // Keep `pot.rs` informed of current tick & whether a cook is attending (so it pauses while un-stirred
                // when attended, and smoothly resumes unattended cooking after the cook walks away!)
                if let Some(be) = host.block_entity(level, pos) {
                    let snap = {
                        let rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                        rt.get(&(dim.clone(), pos)).cloned()
                    };
                    if let Some(s) = snap
                        && s.by_hand
                    {
                        sync_pot_nbt(host, be, pos, tick, &s);
                    }
                }
            }
            KIND_SKILLET => {
                if let Some(be) = host.block_entity(level, pos)
                    && let Some(cur) = get_slot(&*host, be, 0)
                {
                    let id = cur.item().id(&*host).as_str().to_owned();
                    let fry_match = find_campfire_result(&*host, level, &cur);
                    let batch = cur.count().clamp(1, SKILLET_BATCH);
                    let one_sided = id == "minecraft:egg";
                    // Exact `SkilletCooking.sideTicks`: skilletTicks = clamp(round(orig*0.2), 60..orig), PACE=1.5
                    let base_ticks = fry_match
                        .as_ref()
                        .map(|(_, orig)| ((*orig as f32 * 0.2).round() as i32).clamp(60, 200))
                        .unwrap_or(120) as f32;
                    let side_ticks = ((base_ticks * (batch as f32).sqrt()) / 1.5 / 2.0).round().max(1.0);
                    let (finished_now, waiting_pop) = {
                        let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                        let Some(entry) = rt.get_mut(&(dim.clone(), pos)) else { continue };
                        if entry.fry_ready || !heated || fry_match.is_none() {
                            (false, false)
                        } else {
                            if one_sided {
                                let step = 0.5 / side_ticks;
                                entry.fry_down = (entry.fry_down + step).min(1.0);
                                entry.fry_up = (entry.fry_up + step).min(1.0);
                            } else {
                                entry.fry_down = (entry.fry_down + 1.0 / side_ticks).min(1.0);
                            }
                            let done_both = entry.fry_down >= 1.0 && entry.fry_up >= 1.0;
                            let pop = !done_both
                                && entry.fry_down >= 1.0
                                && tick.saturating_sub(entry.last_wait_pop_tick) >= 28;
                            if pop {
                                entry.last_wait_pop_tick = tick;
                            }
                            if done_both {
                                entry.fry_ready = true;
                            }
                            (done_both, pop)
                        }
                    };
                    if waiting_pop {
                        play_sound(host, level, "farmersdelight:block.skillet.sizzle", pos, 0.5, 1.35);
                        if let Some(p) = PARTICLES.get() {
                            spawn_fx(host, level, pos, p.smoke, 1);
                        }
                    }
                    if finished_now
                        && let Some((out_base, _)) = fry_match
                        && let Some(cooked) = ItemStack::new(out_base.item(), cur.count())
                    {
                        set_slot(host, be, 0, Some(cooked));
                        set_skillet_by_hand(host, be, pos, true);
                        play_sound(host, level, "farmersdelight:block.skillet.sizzle", pos, 0.7, 0.85);
                        if let Some(p) = PARTICLES.get() {
                            spawn_fx(host, level, pos, p.happy, 5);
                        }
                    }
                }
            }
            KIND_STOVE => {
                // Exact `StoveCooking.tick`: each of the 6 cast-iron grill spots grills in two halves,
                // waits at down >= 1.0 smoking & sizzling until turned, and stays cooked on the grate until taken!
                if let Some(be) = host.block_entity(level, pos) {
                    let mut finished: Vec<(usize, ItemStack)> = Vec::new();
                    let mut any_wait_pop = false;
                    let mut mask_arr = [false; 6];
                    for i in 0..6usize {
                        let Some(cur) = get_slot(&*host, be, i as u32) else {
                            let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(entry) = rt.get_mut(&(dim.clone(), pos)) {
                                entry.stove_by_hand[i] = false;
                                entry.stove_down[i] = 0.0;
                                entry.stove_up[i] = 0.0;
                                entry.stove_ready[i] = false;
                            }
                            continue;
                        };
                        let id = cur.item().id(&*host).as_str().to_owned();
                        let fry_match = find_campfire_result(&*host, level, &cur);
                        let one_sided = id == "minecraft:egg";
                        let base_ticks = fry_match.as_ref().map(|(_, t)| (*t).min(200)).unwrap_or(100) as f32;
                        let side_ticks = (base_ticks / 1.5 / 2.0).round().max(1.0);
                        let (done_now, pop, arr) = {
                            let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                            let Some(entry) = rt.get_mut(&(dim.clone(), pos)) else { continue };
                            if !entry.stove_by_hand[i] || entry.stove_ready[i] || !heated || fry_match.is_none() {
                                (false, false, entry.stove_by_hand)
                            } else {
                                if one_sided {
                                    let step = 0.5 / side_ticks;
                                    entry.stove_down[i] = (entry.stove_down[i] + step).min(1.0);
                                    entry.stove_up[i] = (entry.stove_up[i] + step).min(1.0);
                                } else {
                                    entry.stove_down[i] = (entry.stove_down[i] + 1.0 / side_ticks).min(1.0);
                                }
                                let both = entry.stove_down[i] >= 1.0 && entry.stove_up[i] >= 1.0;
                                let pop = !both
                                    && entry.stove_down[i] >= 1.0
                                    && tick.saturating_sub(entry.stove_wait_pop[i]) >= 22;
                                if pop {
                                    entry.stove_wait_pop[i] = tick;
                                }
                                if both {
                                    entry.stove_ready[i] = true;
                                }
                                (both, pop, entry.stove_by_hand)
                            }
                        };
                        mask_arr = arr;
                        if pop {
                            any_wait_pop = true;
                        }
                        if done_now
                            && let Some((out_base, _)) = fry_match
                            && let Some(cooked) = ItemStack::new(out_base.item(), 1)
                        {
                            finished.push((i, cooked));
                        }
                    }
                    if any_wait_pop {
                        play_sound(host, level, "farmersdelight:block.skillet.sizzle", pos, 0.45, 1.35);
                        if let Some(p) = PARTICLES.get() {
                            spawn_fx(host, level, pos, p.smoke, 1);
                        }
                    }
                    if !finished.is_empty() {
                        for (i, cooked) in finished {
                            set_slot(host, be, i as u32, Some(cooked));
                        }
                        set_stove_mask(host, be, pos, &mask_arr);
                        play_sound(host, level, "farmersdelight:block.skillet.sizzle", pos, 0.65, 0.9);
                        if let Some(p) = PARTICLES.get() {
                            spawn_fx(host, level, pos, p.happy, 4);
                        }
                    }
                }
            }
            _ => {}
        }

        if tick % 3 == 0 {
            broadcast_station(host, level, &dim, pos, kind, None);
        }
    }
}

#[derive(Default)]
struct HandsOnDelight;

#[mod_api::horizon_mod]
impl Hooks for HandsOnDelight {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        let _ = PARTICLES.set(Particles {
            bubble: r.particle_key("minecraft:bubble_pop"),
            smoke: r.particle_key("minecraft:smoke"),
            happy: r.particle_key("minecraft:happy_villager"),
        });

        let mut payloads = r.payload_handlers();
        let mut v = payloads.registrar("1");
        station_ui::set_sender(v.play_to_server_typed(
            PayloadId("handson_delight:station_action".into()),
            |msg: StationAction, cx| {
                let p = cx.player().map_err(|e| format!("{e:?}"))?;
                let mut q = PENDING_ACTIONS.lock().unwrap_or_else(|e| e.into_inner());
                if q.len() < 256 {
                    q.push((p, msg));
                }
                Ok(())
            },
        ));
        let _ = SYNC_CLIENT.set(v.play_to_client_typed(
            PayloadId("handson_delight:station_sync".into()),
            |msg: StationSync, _cx| {
                station_ui::on_sync(msg);
                Ok(())
            },
        ));

        // Attach real 3D BlockEntityPart renderers onto Farmer's Delight's Cooking Pot, Cutting Board, Skillet & Stove!
        let k_pot = r.block_key(POT_ID);
        r.block_entity_part_on_block(k_pot, be_render::HandsOnPotPart);
        let k_board = r.block_key(BOARD_ID);
        r.block_entity_part_on_block(k_board, be_render::HandsOnBoardPart);
        let k_skillet = r.block_key(SKILLET_ID);
        r.block_entity_part_on_block(k_skillet, be_render::HandsOnSkilletPart);
        let k_stove = r.block_key(STOVE_ID);
        r.block_entity_part_on_block(k_stove, be_render::HandsOnStovePart);
    }

    fn standalone_models(&self, _cx: &RegistrationContext, e: &mut StandaloneModelsEvent<'_>) {
        e.models.push(be_render::LADLE_MODEL_ID.to_owned());
    }

    fn right_click_block(&self, host: HostSide<'_>, e: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        let click = e.click;
        let Some(player) = host.player(click.player) else { return Flow::Continue };
        let pid = player.entity().id() as u64;

        if click.hand != Hand::Main {
            if recent_main(pid) {
                *e.cancellation_result = InteractionResult::Success;
                return Flow::Cancel;
            }
            return Flow::Continue;
        }

        let Some(level) = player.entity().level(&*host) else { return Flow::Continue };
        let Some(bs) = level.block_state(&*host, click.pos).and_then(|b| host.block_state_string(b)) else {
            return Flow::Continue;
        };
        let id = block_id(&bs);
        let kind = match id {
            POT_ID => KIND_POT,
            BOARD_ID => KIND_BOARD,
            SKILLET_ID => KIND_SKILLET,
            STOVE_ID => {
                // Exact `StoveStation.opens`: don't open if a pot/skillet/block covers the stove top,
                // or if player holds flint_and_steel / fire_charge / shovel / water_bucket / cookware block!
                let above = [click.pos[0], click.pos[1] + 1, click.pos[2]];
                if let Some(ab) = level.block_state(&*host, above).and_then(|b| host.block_state_string(b)) {
                    let ab_id = block_id(&ab);
                    if ab_id != "minecraft:air" && ab_id != "minecraft:cave_air" && ab_id != "minecraft:void_air" {
                        return Flow::Continue;
                    }
                }
                if let Some(st) = click.stack
                    && st.count() > 0
                {
                    let hid_id = st.item().id(&*host);
                    let hid = hid_id.as_str();
                    if hid == "minecraft:flint_and_steel"
                        || hid == "minecraft:fire_charge"
                        || hid == "minecraft:water_bucket"
                        || hid.ends_with("_shovel")
                        || hid == POT_ID
                        || hid == SKILLET_ID
                        || hid == BOARD_ID
                    {
                        return Flow::Continue;
                    }
                }
                KIND_STOVE
            }
            _ => return Flow::Continue,
        };

        // Sneak + Right-Click keeps Farmer's Delight's classic behavior (GUI on pot, quick interact on board/skillet)
        if player.entity().is_shift_key_down(&*host) == Some(true) {
            if kind == KIND_POT
                && let Some(be) = host.block_entity(level, click.pos)
            {
                let _ = player.open_menu(host, be);
                mark_main(pid);
                *e.cancellation_result = InteractionResult::Success;
                return Flow::Cancel;
            }
            return Flow::Continue;
        }

        // Exact `PotServing`: right-clicking a finished Cooking Pot from outside while holding its matching container
        // (e.g. a Bowl for Tomato Sauce or Glass Bottle for Apple Cider) scoops directly into your hand without opening the station!
        if kind == KIND_POT
            && let Some(held) = click.stack
            && held.count() > 0
            && let Some(be) = host.block_entity(level, click.pos)
        {
            let tag = be.data(&*host).unwrap_or_default();
            if let Some(m) = read_pot_meal(&*host, &tag)
                && let Some(cont) = read_pot_container(&*host, &tag, Some(&m))
                && held.item() == cont.item()
            {
                mark_main(pid);
                return Flow::Continue;
            }
        }

        let dim = host.dimension().to_owned();
        let tick = dim_tick(&dim);
        {
            let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
            let entry = rt.entry((dim.clone(), click.pos)).or_default();
            entry.kind = kind;
            entry.last_touch_tick = tick;
            if !entry.viewers.contains(&player) {
                entry.viewers.push(player);
            }
        }
        broadcast_station(host, level, &dim, click.pos, kind, Some(player));
        mark_main(pid);
        *e.cancellation_result = InteractionResult::Success;
        Flow::Cancel
    }

    fn level_tick_pre(&self, host: HostSide<'_>, _e: &mut LevelTickPreEvent) {
        let HostSide::Server(host) = host else { return };
        server_tick_stations(host);
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _e: &mut ClientTickPostEvent) {
        station_ui::client_tick(host);
    }

    fn camera_pose(&self, host: &dyn ClientHost, e: &mut CameraPoseEvent<'_>) {
        station_ui::camera_pose(host, e.position, &mut e.yaw, &mut e.pitch);
    }

    fn compute_fov(&self, host: &dyn ClientHost, e: &mut ComputeFovEvent) {
        station_ui::compute_fov(host, &mut e.degrees);
    }

    fn gui_layer_pre(&self, host: &dyn ClientHost, _e: &mut GuiLayerPreEvent<'_>) -> Flow {
        if station_ui::active(host) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn render_hand(&self, host: &dyn ClientHost, _e: &mut RenderHandEvent<'_, '_>) -> Flow {
        if station_ui::active(host) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_transparent_background(
        &self,
        host: &dyn ClientHost,
        _e: &mut ScreenTransparentBackgroundEvent<'_>,
    ) -> Flow {
        if station_ui::active(host) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_render_post(&self, host: &dyn ClientHost, e: &mut ScreenRenderPostEvent<'_>) {
        if station_ui::active(host) {
            station_ui::render(host, e.draw, e.screen);
        }
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        e: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if station_ui::mouse_pressed(host, e.screen, e.button) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_mouse_dragged_pre(
        &self,
        host: &dyn ClientHost,
        e: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        if station_ui::mouse_dragged(host, e.screen, e.button) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_mouse_button_released_pre(
        &self,
        host: &dyn ClientHost,
        _e: &mut ScreenMouseButtonReleasedPreEvent<'_>,
    ) -> Flow {
        if station_ui::mouse_released(host) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn ClientHost,
        e: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        if station_ui::mouse_scrolled(host, e.scroll[1]) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        e: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        if station_ui::key_pressed(host, e.key) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_char_typed_pre(
        &self,
        host: &dyn ClientHost,
        e: &mut ScreenCharTypedPreEvent<'_>,
    ) -> Flow {
        if station_ui::char_typed(host, e.c) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_closing(&self, host: &dyn ClientHost, _e: &mut ScreenClosingEvent<'_>) {
        if station_ui::active(host) {
            station_ui::closing();
        }
    }

    fn submit_custom_geometry(&self, _host: &dyn ClientHost, e: &mut SubmitCustomGeometryEvent<'_>) {
        station_ui::draw_world(&mut *e.draw, e.view.camera);
    }
}
