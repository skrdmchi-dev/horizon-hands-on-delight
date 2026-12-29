//! Hands-On Delight for Horizon (MIT, based on Hands-On Delight by Pocky).
//! Authentic diegetic 3D cooking stations for Farmer's Delight's Cooking Pot,
//! Cutting Board, Skillet, and Stove:
//! - Smooth overhead 3D camera zoom + transparent screen (no dark menu backdrop)
//! - Left double-page parchment Recipe Book with clickable recipes & Fill button
//! - Bottom compact filtered usable ingredient/tool bar
//! - 3D bubbling colored stew + wooden spoon circular stirring (3-star bonus servings!)
//! - Cutting board multi-chop guide lines + layered sandwich/roll assembly
//! - Two-sided skillet/stove sizzling & flipping
//! - Sneak + Right-Click on Cooking Pot still opens classic Farmer's Delight menu.

mod be_render;
mod dishes;
mod net;
mod render3d;
mod station_ui;

use dishes::{MatchResult, match_board};
use mod_api::{
    BlockEntityRef, CameraPoseEvent, ClientHost, ClientTickPostEvent, Compound, ComputeFovEvent,
    Flow, GuiLayerPreEvent, Hand, Hooks, Host, HostSide, HostTransaction, Identifier,
    InteractionResult, ItemStack, LevelRef, LevelTickPreEvent, ParticleKey, ParticleOptions,
    PayloadId, PlayerRef, Registrar, RegistrationContext, RenderHandEvent, RightClickBlockEvent,
    ScreenClosingEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenMouseScrolledPreEvent, ScreenRenderPostEvent,
    ScreenTransparentBackgroundEvent, ServerHost, SoundSource, StandaloneModelsEvent,
    SubmitCustomGeometryEvent, Tag, Text, ToClient,
};
use net::{
    KIND_BOARD, KIND_POT, KIND_SKILLET, KIND_STOVE, OP_ADD_INV_SLOT, OP_CHOP, OP_CLOSE,
    OP_FILL_RECIPE, OP_FLIP_OR_TAKE, OP_POP_LAST, OP_SCOOP_MEAL, OP_STIR, StationAction,
    StationSync,
};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::Instant;

const POT_ID: &str = "farmersdelight:cooking_pot";
const BOARD_ID: &str = "farmersdelight:cutting_board";
const SKILLET_ID: &str = "farmersdelight:skillet";
const STOVE_ID: &str = "farmersdelight:stove";

const BOARD_PARTS: &str = "HandsOnParts";
const POT_MEAL: &str = "farmersdelight:meal";
const POT_CONTAINER: &str = "farmersdelight:container";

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

#[derive(Clone, Default)]
struct StationRuntime {
    kind: u8,
    stir_ticks: u16,
    stir_meter: u16,
    stir_stars: u8,
    swirl: u16,
    awarded_bonus: bool,
    chop_done: u8,
    chop_total: u8,
    fry_down: u16,
    fry_up: u16,
    flipped: bool,
    last_touch_tick: u64,
    viewers: Vec<PlayerRef>,
}

static RUNTIME: LazyLock<Mutex<HashMap<(String, [i32; 3]), StationRuntime>>> =
    LazyLock::new(Default::default);
static SERVER_TICK: LazyLock<Mutex<u64>> = LazyLock::new(Default::default);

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
    let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.85, pos[2] as f64 + 0.5];
    let _ = level.send_particles(host, &opts, None, at, [0.16, 0.08, 0.16], 0.02, count);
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
        _ => meal.and_then(|m| host.item_crafting_remainder(m)),
    }
}

fn is_heated(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3], kind: u8) -> bool {
    if kind == KIND_STOVE {
        return level
            .block_state(host, pos)
            .and_then(|b| host.block_state_string(b))
            .is_some_and(|s| s.contains("lit=true"));
    }
    let below = [pos[0], pos[1] - 1, pos[2]];
    let Some(bs) = level.block_state(host, below).and_then(|b| host.block_state_string(b)) else {
        return false;
    };
    let id = block_id(&bs);
    if id == STOVE_ID || id.contains("campfire") || id.contains("furnace") {
        return bs.contains("lit=true");
    }
    id.contains("fire") || id.contains("lava") || id.contains("magma") || id.contains("blaze_burner")
}

/// Take 1 item from player inventory slot `slot` (or leave untouched in creative) and return its item id.
fn take_from_inv_slot(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    slot: u32,
) -> Option<(String, ItemStack)> {
    let slots = player.inventory_slots(&*host)?;
    let (_, stack) = slots.into_iter().find(|(s, _)| *s == slot)?;
    if stack.count() == 0 {
        return None;
    }
    let id = stack.item().id(&*host).as_str().to_owned();
    let one = single_copy(&stack)?;
    if !player.is_creative(&*host).unwrap_or(false) {
        let left = stack.shrink(1);
        let _ = player.set_inventory_slot(host, slot, left);
    }
    Some((id, one))
}

/// Find first inventory slot matching any candidate item id and take 1.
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
            return take_from_inv_slot(host, player, slot);
        }
    }
    None
}

/// Build a synchronized `StationSync` snapshot of the block entity + runtime state.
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
    let mut cook_time = 0u16;
    let mut cook_total = 0u16;
    let mut chop_done = rt.chop_done;
    let mut chop_total = rt.chop_total;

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
            }
        }
        KIND_BOARD => {
            let parts = read_parts(&tag);
            if !parts.is_empty() {
                items = parts;
                chop_done = 0;
                chop_total = 0;
            } else if let Some(st) = get_slot(host, be, 0) {
                let id = st.item().id(host).as_str().to_owned();
                if let Some(cut) = dishes::find_cut(&id) {
                    chop_total = cut.chops;
                } else {
                    chop_total = 0;
                    chop_done = 0;
                }
                items.push(id);
            } else {
                chop_done = 0;
                chop_total = 0;
            }
        }
        KIND_SKILLET => {
            if let Some(st) = get_slot(host, be, 0) {
                items.push(st.item().id(host).as_str().to_owned());
            }
        }
        KIND_STOVE => {
            for slot in 0..6u32 {
                if let Some(st) = get_slot(host, be, slot) {
                    items.push(st.item().id(host).as_str().to_owned());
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
        stir_stars: rt.stir_stars,
        stir_meter: rt.stir_meter,
        swirl: rt.swirl,
        chop_done,
        chop_total,
        fry_down: rt.fry_down,
        fry_up: rt.fry_up,
        flipped: rt.flipped,
        broth_rgb,
        meal_count,
        meal_id,
        container_id,
        items,
        bar_slots,
        bar_items,
        bar_counts,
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
    act: &StationAction,
) {
    let Some(be) = host.block_entity(level, pos) else { return };
    ensure_slots(host, be, 9);

    match act.op {
        OP_ADD_INV_SLOT => {
            let empty_slot = (0..6u32).find(|&s| get_slot(&*host, be, s).is_none());
            let Some(target_slot) = empty_slot else {
                let _ = player.action_bar(host, Text::literal("Cooking Pot is full!"));
                return;
            };
            let Some((id, one)) = take_from_inv_slot(host, player, act.arg as u32) else {
                return;
            };
            if dishes::is_container(&id) {
                if get_slot(&*host, be, 7).is_none() {
                    set_slot(host, be, 7, Some(one));
                    host.block_entity_sync(pos);
                } else {
                    give_or_drop(host, level, player, pos, one);
                }
                return;
            }
            if set_slot(host, be, target_slot, Some(one)) {
                host.block_entity_sync(pos);
                play_sound(host, level, "handson_delight:pot.plop", pos, 0.75, 1.0);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.bubble, 6);
                }
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                let entry = rt.entry((dim.to_owned(), pos)).or_default();
                entry.kind = KIND_POT;
                entry.swirl = (entry.swirl + 250).min(1000);
                entry.awarded_bonus = false;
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
                host.block_entity_sync(pos);
                play_sound(host, level, "handson_delight:pot.plop", pos, 0.8, 1.0);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.bubble, 10);
                }
                let _ = player.action_bar(
                    host,
                    Text::literal(format!("Tossed {added} ingredient(s) for {}!", rec.label)),
                );
            } else {
                let _ = player.action_bar(
                    host,
                    Text::literal(format!("Missing ingredients for {} in inventory", rec.label)),
                );
            }
        }
        OP_STIR => {
            let amt = act.arg.clamp(15, 220);
            let mut leveled_star = None;
            {
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                let entry = rt.entry((dim.to_owned(), pos)).or_default();
                entry.kind = KIND_POT;
                entry.stir_ticks = 45;
                entry.swirl = (entry.swirl + 260).min(1000);
                if entry.stir_stars < 3 {
                    entry.stir_meter = entry.stir_meter.saturating_add(amt);
                    if entry.stir_meter >= 340 {
                        entry.stir_meter -= 340;
                        entry.stir_stars = (entry.stir_stars + 1).min(3);
                        leveled_star = Some(entry.stir_stars);
                    }
                }
            }
            play_sound(host, level, "handson_delight:pot.stir", pos, 0.65, 1.05);
            if let Some(p) = PARTICLES.get() {
                spawn_fx(host, level, pos, p.bubble, 4);
                if let Some(stars) = leveled_star {
                    spawn_fx(host, level, pos, p.happy, 6);
                    play_sound(
                        host,
                        level,
                        "minecraft:entity.experience_orb.pickup",
                        pos,
                        0.45,
                        0.9 + stars as f32 * 0.22,
                    );
                }
            }
        }
        OP_SCOOP_MEAL => {
            let data = be.data(&*host).unwrap_or_default();
            let Some(meal) = read_pot_meal(&*host, &data) else { return };
            let needed = read_pot_container(&*host, &data, Some(&meal))
                .map(|c| c.item().id(&*host).as_str().to_owned())
                .unwrap_or_default();
            if !needed.is_empty() {
                let consumed = if act.arg != u16::MAX {
                    take_from_inv_slot(host, player, act.arg as u32)
                        .filter(|(id, _)| *id == needed)
                        .is_some()
                } else {
                    take_matching_inv(host, player, &[needed.as_str()]).is_some()
                };
                if !consumed && !player.is_creative(&*host).unwrap_or(false) {
                    let _ = player.action_bar(
                        host,
                        Text::literal(format!("Need {} to serve this dish!", dishes::pretty_name(&needed))),
                    );
                    return;
                }
            }
            let Some(one) = single_copy(&meal) else { return };
            let mut next = Compound::default();
            if let Some(rem) = meal.shrink(1)
                && let Some(tag) = rem.to_nbt(&*host)
            {
                next.insert(POT_MEAL.into(), Tag::Compound(tag));
            } else {
                next.insert(POT_MEAL.into(), Tag::Compound(Compound::default()));
                next.insert(POT_CONTAINER.into(), Tag::Compound(Compound::default()));
            }
            let _ = be.merge_data(host, next);
            host.block_entity_sync(pos);
            give_or_drop(host, level, player, pos, one);
            play_sound(host, level, "handson_delight:pot.scoop", pos, 0.8, 1.0);
            if let Some(p) = PARTICLES.get() {
                spawn_fx(host, level, pos, p.happy, 5);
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

fn handle_board_action(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    player: PlayerRef,
    pos: [i32; 3],
    act: &StationAction,
) {
    let Some(be) = host.block_entity(level, pos) else { return };
    ensure_slots(host, be, 1);

    match act.op {
        OP_ADD_INV_SLOT => {
            let Some((id, one)) = take_from_inv_slot(host, player, act.arg as u32) else {
                return;
            };
            let tag = be.data(&*host).unwrap_or_default();
            let mut parts = read_parts(&tag);

            if parts.is_empty() && get_slot(&*host, be, 0).is_none() {
                if let Some(cut) = dishes::find_cut(&id) {
                    set_slot(host, be, 0, Some(one));
                    host.block_entity_sync(pos);
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.kind = KIND_BOARD;
                    entry.chop_done = 0;
                    entry.chop_total = cut.chops;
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
                    }
                    play_sound(host, level, "minecraft:entity.player.levelup", pos, 0.45, 1.4);
                    if let Some(p) = PARTICLES.get() {
                        spawn_fx(host, level, pos, p.happy, 8);
                    }
                    let _ = player.action_bar(host, Text::literal(format!("Assembled {}!", recipe.label)));
                }
                MatchResult::Partial => {
                    let _ = be.merge_data(host, write_parts_patch(&trial));
                    set_slot(host, be, 0, Some(one));
                    host.block_entity_sync(pos);
                    play_sound(host, level, "farmersdelight:block.cutting_board.place_item", pos, 0.8, 1.2);
                }
                MatchResult::None => {
                    give_or_drop(host, level, player, pos, one);
                    let _ = player.action_bar(host, Text::literal("That ingredient doesn't fit this dish"));
                }
            }
        }
        OP_CHOP => {
            let Some(on_board) = get_slot(&*host, be, 0) else { return };
            let cur_id = on_board.item().id(&*host).as_str().to_owned();
            let Some(cut) = dishes::find_cut(&cur_id) else {
                return;
            };
            let has_tool = player.is_creative(&*host).unwrap_or(false)
                || player.inventory_slots(&*host).is_some_and(|slots| {
                    slots
                        .iter()
                        .any(|(_, s)| s.count() > 0 && dishes::is_tool_for(s.item().id(&*host).as_str(), cut.tool_kind))
                });
            if !has_tool {
                let _ = player.action_bar(
                    host,
                    Text::literal(format!("Need a {} in your inventory to chop!", cut.tool_kind)),
                );
                return;
            }
            let finished = {
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                let entry = rt.entry((dim.to_owned(), pos)).or_default();
                entry.kind = KIND_BOARD;
                entry.chop_total = cut.chops;
                entry.chop_done = entry.chop_done.saturating_add(1);
                if entry.chop_done >= cut.chops {
                    entry.chop_done = 0;
                    entry.chop_total = 0;
                    true
                } else {
                    false
                }
            };
            play_sound(host, level, "farmersdelight:block.cutting_board.knife", pos, 0.85, 1.15);
            if finished {
                set_slot(host, be, 0, None);
                host.block_entity_sync(pos);
                if let Some(out) = stack_from_id(&*host, cut.result, cut.count) {
                    give_or_drop(host, level, player, pos, out);
                }
                if let Some((extra_id, extra_cnt)) = cut.extra
                    && let Some(ex) = stack_from_id(&*host, extra_id, extra_cnt)
                {
                    give_or_drop(host, level, player, pos, ex);
                }
                play_sound(host, level, "minecraft:item.axe.strip", pos, 0.75, 1.2);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.happy, 6);
                }
                let _ = player.action_bar(host, Text::literal(format!("Sliced {} x{}!", cut.label, cut.count)));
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
                        let _ = player.action_bar(host, Text::literal(format!("Assembled {}!", recipe.label)));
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
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.kind = KIND_BOARD;
                    entry.chop_done = 0;
                    entry.chop_total = cut.chops;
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
                host.block_entity_sync(pos);
                give_or_drop(host, level, player, pos, st);
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(entry) = rt.get_mut(&(dim.to_owned(), pos)) {
                    entry.chop_done = 0;
                    entry.chop_total = 0;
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
    act: &StationAction,
) {
    let Some(be) = host.block_entity(level, pos) else { return };
    let cap = if kind == KIND_STOVE { 6u32 } else { 1u32 };
    ensure_slots(host, be, cap);

    match act.op {
        OP_ADD_INV_SLOT => {
            let empty_slot = (0..cap).find(|&s| get_slot(&*host, be, s).is_none());
            let Some(slot) = empty_slot else { return };
            let Some((id, one)) = take_from_inv_slot(host, player, act.arg as u32) else { return };
            if dishes::find_fry(&id).is_none() {
                give_or_drop(host, level, player, pos, one);
                return;
            }
            if set_slot(host, be, slot, Some(one)) {
                host.block_entity_sync(pos);
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                let entry = rt.entry((dim.to_owned(), pos)).or_default();
                entry.kind = kind;
                entry.fry_down = 0;
                entry.fry_up = 0;
                entry.flipped = false;
                play_sound(host, level, "farmersdelight:block.skillet.sizzle", pos, 0.75, 1.15);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.smoke, 4);
                }
            }
        }
        OP_FILL_RECIPE => {
            if let Some(fry) = dishes::FRY_RECIPES.iter().find(|r| r.result == act.recipe_id)
                && let Some(slot) = (0..cap).find(|&s| get_slot(&*host, be, s).is_none())
                && let Some((_, one)) = take_matching_inv(host, player, &[fry.input])
            {
                if set_slot(host, be, slot, Some(one)) {
                    host.block_entity_sync(pos);
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rt.entry((dim.to_owned(), pos)).or_default();
                    entry.kind = kind;
                    entry.fry_down = 0;
                    entry.fry_up = 0;
                    entry.flipped = false;
                    play_sound(host, level, "farmersdelight:block.skillet.sizzle", pos, 0.75, 1.15);
                }
            }
        }
        OP_FLIP_OR_TAKE => {
            let Some(slot) = (0..cap).find(|&s| get_slot(&*host, be, s).is_some()) else { return };
            let Some(st) = get_slot(&*host, be, slot) else { return };
            let id = st.item().id(&*host).as_str().to_owned();
            let ready = {
                let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                let entry = rt.entry((dim.to_owned(), pos)).or_default();
                if entry.fry_down >= 1000 && entry.fry_up >= 1000 {
                    entry.fry_down = 0;
                    entry.fry_up = 0;
                    entry.flipped = false;
                    true
                } else {
                    entry.flipped = !entry.flipped;
                    false
                }
            };
            if ready {
                set_slot(host, be, slot, None);
                host.block_entity_sync(pos);
                let out = dishes::find_fry(&id)
                    .and_then(|f| stack_from_id(&*host, f.result, st.count()))
                    .unwrap_or(st);
                give_or_drop(host, level, player, pos, out);
                play_sound(host, level, "minecraft:entity.item.pickup", pos, 0.6, 1.25);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.happy, 5);
                }
            } else {
                play_sound(host, level, "minecraft:entity.player.attack.sweep", pos, 0.5, 1.5);
                play_sound(host, level, "farmersdelight:block.skillet.sizzle", pos, 0.6, 1.25);
                if let Some(p) = PARTICLES.get() {
                    spawn_fx(host, level, pos, p.smoke, 5);
                }
            }
        }
        OP_POP_LAST => {
            for slot in (0..cap).rev() {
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

fn server_tick_stations(host: &mut dyn ServerHost) {
    let dim = host.dimension().to_owned();
    let tick = {
        let mut t = SERVER_TICK.lock().unwrap_or_else(|e| e.into_inner());
        *t += 1;
        *t
    };

    // 1. Drain incoming client actions for this dimension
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
            KIND_POT => handle_pot_action(host, level, &dim, player, pos, &act),
            KIND_BOARD => handle_board_action(host, level, &dim, player, pos, &act),
            KIND_SKILLET | KIND_STOVE => handle_skillet_action(host, level, &dim, player, pos, act.kind, &act),
            _ => {}
        }
        broadcast_station(host, level, &dim, pos, act.kind, None);
        if let Some(tx) = SYNC_CLIENT.get()
            && let Some(sync) = build_sync(&*host, level, &dim, pos, act.kind, false, Some(player))
        {
            let _ = tx.send(host, player, &sync);
        }
    }

    // 2. Tick active runtime stations (stir boost, bonus servings, two-sided searing, periodic sync)
    let keys: Vec<([i32; 3], u8, Vec<PlayerRef>)> = {
        let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
        rt.retain(|_, v| tick.saturating_sub(v.last_touch_tick) < 2400 || !v.viewers.is_empty());
        rt.iter()
            .filter(|((d, _), _)| d == &dim)
            .map(|((_, p), v)| (*p, v.kind, v.viewers.clone()))
            .collect()
    };

    for (pos, kind, viewers) in keys {
        let Some(level) = viewers.first().and_then(|p| p.level(&*host)) else {
            continue;
        };
        let heated = is_heated(&*host, level, pos, kind);
        match kind {
            KIND_POT => {
                let mut boost_cook = false;
                let mut bonus_servings = 0u32;
                {
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(entry) = rt.get_mut(&(dim.clone(), pos)) {
                        if entry.stir_ticks > 0 {
                            entry.stir_ticks -= 1;
                            boost_cook = heated;
                        }
                        if entry.swirl > 0 {
                            entry.swirl = entry.swirl.saturating_sub(14);
                        }
                        if !entry.awarded_bonus && entry.stir_stars >= 2 {
                            bonus_servings = (entry.stir_stars - 1) as u32;
                        }
                    }
                }
                if let Some(be) = host.block_entity(level, pos) {
                    let data = be.data(&*host).unwrap_or_default();
                    if boost_cook && tick % 2 == 0 {
                        let ct = read_int(&data, "CookTime");
                        let tot = read_int(&data, "CookTimeTotal");
                        if tot > 0 && ct > 0 && ct + 1 < tot {
                            let mut patch = Compound::default();
                            patch.insert("CookTime".into(), Tag::Int(ct + 1));
                            let _ = be.merge_data(host, patch);
                            host.block_entity_sync(pos);
                        }
                    }
                    if bonus_servings > 0
                        && let Some(meal) = read_pot_meal(&*host, &data)
                        && let Some(boosted) = ItemStack::new(meal.item(), (meal.count() + bonus_servings).min(64))
                        && let Some(tag) = boosted.to_nbt(&*host)
                    {
                        let mut patch = Compound::default();
                        patch.insert(POT_MEAL.into(), Tag::Compound(tag));
                        let _ = be.merge_data(host, patch);
                        host.block_entity_sync(pos);
                        let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(entry) = rt.get_mut(&(dim.clone(), pos)) {
                            entry.awarded_bonus = true;
                            entry.stir_stars = 0;
                            entry.stir_meter = 0;
                        }
                    }
                }
            }
            KIND_SKILLET | KIND_STOVE => {
                if heated
                    && let Some(be) = host.block_entity(level, pos)
                    && get_slot(&*host, be, 0).is_some()
                {
                    let mut rt = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(entry) = rt.get_mut(&(dim.clone(), pos)) {
                        if entry.flipped {
                            entry.fry_up = (entry.fry_up + 12).min(1000);
                        } else {
                            entry.fry_down = (entry.fry_down + 12).min(1000);
                        }
                    }
                }
            }
            _ => {}
        }

        if tick % 4 == 0 {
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
            smoke: r.particle_key("minecraft:campfire_cosy_smoke"),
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

        // Attach real 3D BlockEntityPart renderers onto Farmer's Delight's Cooking Pot & Cutting Board!
        let pot_block = r.block_key(POT_ID);
        r.block_entity_part_on_block(pot_block, be_render::HandsOnPotPart);
        let board_block = r.block_key(BOARD_ID);
        r.block_entity_part_on_block(board_block, be_render::HandsOnBoardPart);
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

        // Ignore automatic OffHand follow-up clicks after MainHand handled a station!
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
            STOVE_ID => KIND_STOVE,
            _ => return Flow::Continue,
        };

        // Sneak + Right-Click falls back to default Farmer's Delight behavior (e.g. classic Cooking Pot GUI)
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

        // Open Hands-On Delight Diegetic 3D Station Focus Mode!
        let dim = host.dimension().to_owned();
        let tick = *SERVER_TICK.lock().unwrap_or_else(|e| e.into_inner());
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

    fn screen_closing(&self, host: &dyn ClientHost, _e: &mut ScreenClosingEvent<'_>) {
        if station_ui::active(host) {
            station_ui::closing();
        }
    }

    fn submit_custom_geometry(&self, _host: &dyn ClientHost, e: &mut SubmitCustomGeometryEvent<'_>) {
        station_ui::draw_world(&mut *e.draw, e.view.camera);
    }
}
