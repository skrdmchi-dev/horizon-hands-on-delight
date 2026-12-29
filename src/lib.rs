//! Hands-On Delight for Horizon (MIT, based on Hands-On Delight by Pocky).
//! Turns Farmer's Delight's Cooking Pot, Cutting Board, Skillet, and Stove into
//! tactile, no-menu in-world stations (sneak + right-click falls back to default menus).

mod dishes;

use dishes::{MatchResult, match_board};
use mod_api::{
    BlockClick, BlockEntityRef, Compound, Flow, Hand, Hooks, Host, HostSide, HostTransaction,
    Identifier, InteractionResult, ItemStack, LevelRef, LivingRef, ParticleKey, ParticleOptions,
    PlayerRef, Registrar, RegistrationContext, RightClickBlockEvent, ServerHost, SoundSource, Tag,
    Text,
};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static LAST_MAIN_HANDLED: OnceLock<Mutex<HashMap<u64, Instant>>> = OnceLock::new();

fn mark_main_handled(player_id: u64) {
    let mut map = LAST_MAIN_HANDLED
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    map.insert(player_id, Instant::now());
}

fn recently_handled_main(player_id: u64) -> bool {
    let map = LAST_MAIN_HANDLED
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    map.get(&player_id)
        .is_some_and(|t| t.elapsed().as_millis() < 200)
}

fn rand_f64() -> f64 {
    static SEED: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let mut x = SEED.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    (x >> 11) as f64 / ((1u64 << 53) as f64)
}

fn block_id(state: &str) -> &str {
    state.split('[').next().unwrap_or(state)
}

fn play_sound(host: &mut dyn ServerHost, level: LevelRef, sound: &str, at: [f64; 3], source: SoundSource, volume: f32, pitch: f32) {
    let _ = level.play_sound(host, sound, at, source, volume, pitch);
}

const POT_ID: &str = "farmersdelight:cooking_pot";
const BOARD_ID: &str = "farmersdelight:cutting_board";
const SKILLET_ID: &str = "farmersdelight:skillet";
const STOVE_ID: &str = "farmersdelight:stove";

const BOARD_PARTS: &str = "HandsOnParts";
const POT_MEAL: &str = "farmersdelight:meal";
const POT_CONTAINER: &str = "farmersdelight:container";

struct Particles {
    bubble: ParticleKey,
    smoke: ParticleKey,
    happy: ParticleKey,
}

static PARTICLES: OnceLock<Particles> = OnceLock::new();

fn spawn_particles(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], key: ParticleKey, count: i32) {
    let opts = ParticleOptions::simple(key);
    let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.85, pos[2] as f64 + 0.5];
    let _ = level.send_particles(host, &opts, None, at, [0.18, 0.08, 0.18], 0.02, count);
}

fn stack_from_id(host: &dyn Host, id: &str, count: u32) -> Option<ItemStack> {
    let ident = Identifier::parse(id).ok()?;
    let key = host.item_key(&ident)?;
    ItemStack::new(key, count)
}

fn give_or_drop(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, pos: [i32; 3], stack: ItemStack) {
    if player.give_stack(host, stack.clone()).is_err() {
        let _ = level.pop_resource(host, [pos[0], pos[1] + 1, pos[2]], stack);
    }
}

fn ensure_slots(host: &mut dyn ServerHost, be: BlockEntityRef, count: u32) {
    for i in 0..count {
        if be.item_slot(&*host, i).is_err() {
            set_slot(host, be, i, None);
        }
    }
}

fn consume_one(host: &mut dyn ServerHost, player: PlayerRef, click: &BlockClick<'_>, held: &ItemStack) {
    if player.is_creative(&*host).unwrap_or(false) {
        return;
    }
    let living = LivingRef::new(player.entity());
    let left = held.clone().shrink(1);
    let _ = living.set_hand_item(host, click.hand, left);
}

fn get_slot(host: &dyn Host, be: BlockEntityRef, slot: u32) -> Option<ItemStack> {
    be.item_slot(host, slot).ok().flatten().filter(|s| s.count() > 0)
}

fn set_slot(host: &mut dyn ServerHost, be: BlockEntityRef, slot: u32, item: Option<ItemStack>) -> bool {
    host.transaction(|h, tx| be.set_item_slot(h, tx, slot, item).map_err(|_| ())).unwrap_or(false)
}

fn read_int(c: &Compound, key: &str) -> i32 {
    match c.get(&key.into()) {
        Some(Tag::Int(n)) => *n,
        _ => 0,
    }
}

fn is_knife(host: &dyn Host, stack: &ItemStack) -> bool {
    let id = stack.item().id(host).to_string();
    id.ends_with("_knife")
}

fn is_tool(host: &dyn Host, stack: &ItemStack) -> bool {
    let id = stack.item().id(host).to_string();
    let n = id.rsplit(':').next().unwrap_or(&id);
    matches!(n, "trident" | "shears")
        || ["_sword", "_pickaxe", "_axe", "_shovel", "_hoe", "_knife"]
            .iter()
            .any(|k| n.ends_with(k))
}

/// Hands-on Cooking Pot:
/// - Holding container (bowl/bottle) while meal is ready: scoop directly without menu
/// - Holding ingredient: toss 1 item straight into slots 0..6
/// - Empty hand: stir the pot (+40 cook ticks) or pop last ingredient if not cooking
fn handle_pot(
    host: &mut dyn ServerHost,
    level: LevelRef,
    player: PlayerRef,
    click: &BlockClick<'_>,
    be: BlockEntityRef,
) -> Option<InteractionResult> {
    ensure_slots(host, be, 8);
    let data = be.data(&*host).unwrap_or_default();
    let at = [click.pos[0] as f64 + 0.5, click.pos[1] as f64 + 0.7, click.pos[2] as f64 + 0.5];
    let held = click.stack.filter(|s| s.count() > 0).cloned();

    // 1. Check if there is a ready meal in the pot
    let meal_stack = match data.get(&POT_MEAL.into()) {
        Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(&*host, c),
        _ => None,
    };
    let need_container = match data.get(&POT_CONTAINER.into()) {
        Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(&*host, c),
        _ => meal_stack.as_ref().and_then(|m| host.item_crafting_remainder(m)),
    };

    if let Some(meal) = meal_stack.filter(|m| m.count() > 0) {
        let matches_container = match (&held, &need_container) {
            (Some(h), Some(req)) => h.item().id(&*host) == req.item().id(&*host),
            (None, None) => true,
            _ => false,
        };
        if matches_container {
            if let Some(h) = &held {
                consume_one(host, player, click, h);
            }
            if let Some(one) = ItemStack::new(meal.item(), 1) {
                give_or_drop(host, level, player, click.pos, one);
            }
            let mut next = Compound::new();
            if let Some(rem) = meal.shrink(1) {
                if let Some(tag) = rem.to_nbt(&*host) {
                    next.insert(POT_MEAL.into(), Tag::Compound(tag));
                }
            } else {
                next.insert(POT_MEAL.into(), Tag::Compound(Compound::new()));
            }
            let _ = be.merge_data(host, next);
            host.block_entity_sync(click.pos);
            play_sound(host, level, "farmersdelight:block.cooking_pot.boil_soup", at, SoundSource::Blocks, 0.8, 1.15);
            if let Some(p) = PARTICLES.get() {
                spawn_particles(host, level, click.pos, p.happy, 5);
            }
            let _ = player.action_bar(host, Text::literal("Served from cooking pot"));
            return Some(InteractionResult::Success);
        }
    }

    // 2. Holding an ingredient -> toss directly into input slots 0..6
    if let Some(stack) = held {
        if let Some(req) = &need_container
            && stack.item().id(&*host) == req.item().id(&*host)
        {
            let cur = get_slot(&*host, be, 6);
            let placed = match cur {
                None => ItemStack::new(stack.item(), 1).is_some_and(|one| set_slot(host, be, 6, Some(one))),
                Some(mut existing) if existing.item().id(&*host) == stack.item().id(&*host) && existing.count() < 64 => {
                    existing.set_count(existing.count() + 1).is_ok() && set_slot(host, be, 6, Some(existing))
                }
                _ => false,
            };
            if placed {
                consume_one(host, player, click, &stack);
                host.block_entity_sync(click.pos);
                play_sound(host, level, "minecraft:entity.item.pickup", at, SoundSource::Blocks, 0.6, 1.2);
                return Some(InteractionResult::Success);
            }
        }

        let held_id = stack.item().id(&*host).to_string();
        // Prefer the FIRST EMPTY slot so multi-slot recipes like [apple, apple, sugar] match!
        // Only stack onto an existing matching slot if all 6 input slots are already occupied.
        let mut target_slot = None;
        let mut fallback_stack = None;
        let mut filled_before = 0u32;
        for slot in 0u32..6 {
            if let Some(existing) = get_slot(&*host, be, slot) {
                filled_before += 1;
                if fallback_stack.is_none() && existing.item().id(&*host) == held_id && existing.count() < 64 {
                    fallback_stack = Some((slot, Some(existing)));
                }
            } else if target_slot.is_none() {
                target_slot = Some((slot, None));
            }
        }
        let chosen = target_slot.or(fallback_stack);
        if let Some((slot, existing)) = chosen {
            let added_new_slot = existing.is_none();
            let new_stack = match existing {
                Some(mut ex) => {
                    let _ = ex.set_count(ex.count() + 1);
                    ex
                }
                None => ItemStack::new(stack.item(), 1)?,
            };
            if set_slot(host, be, slot, Some(new_stack)) {
                let name = held_id.rsplit(':').next().unwrap_or(&held_id).replace('_', " ");
                consume_one(host, player, click, &stack);
                host.block_entity_sync(click.pos);
                play_sound(host, level, "minecraft:entity.generic.splash", at, SoundSource::Blocks, 0.4, 1.3);
                if let Some(p) = PARTICLES.get() {
                    spawn_particles(host, level, click.pos, p.bubble, 6);
                }
                let filled_now = filled_before + u32::from(added_new_slot);
                let _ = player.action_bar(host, Text::literal(format!("Added {name} to pot ({filled_now}/6)")));
                return Some(InteractionResult::Success);
            }
        }
        return None;
    }

    // 3. Empty hand -> Stir the pot!
    let cook_time = read_int(&data, "CookTime");
    let cook_total = read_int(&data, "CookTimeTotal");
    if cook_total > 0 {
        let boosted = (cook_time + 40).min(cook_total.saturating_sub(1));
        let mut patch = Compound::new();
        patch.insert("CookTime".into(), Tag::Int(boosted));
        let _ = be.merge_data(host, patch);
        host.block_entity_sync(click.pos);
        play_sound(host, level, "farmersdelight:block.cooking_pot.boil_soup", at, SoundSource::Blocks, 0.7, 1.0 + (rand_f64() as f32) * 0.2);
        if let Some(p) = PARTICLES.get() {
            spawn_particles(host, level, click.pos, p.bubble, 8);
        }
        let pct = ((boosted as f64 / cook_total as f64) * 100.0).round() as i32;
        let _ = player.action_bar(host, Text::literal(format!("Stirring pot... {pct}%")));
        return Some(InteractionResult::Success);
    }

    // Not actively cooking -> pop out the last ingredient in slots 5..=0
    for slot in (0u32..6).rev() {
        if let Some(item) = get_slot(&*host, be, slot) {
            let popped = ItemStack::new(item.item(), 1)?;
            let pop_id = popped.item().id(&*host).to_string();
            let name = pop_id.rsplit(':').next().unwrap_or(&pop_id).replace('_', " ");
            let left = item.shrink(1);
            if set_slot(host, be, slot, left) {
                give_or_drop(host, level, player, click.pos, popped);
                host.block_entity_sync(click.pos);
                play_sound(host, level, "minecraft:entity.item.pickup", at, SoundSource::Blocks, 0.5, 0.9);
                let _ = player.action_bar(host, Text::literal(format!("Took {name} from pot")));
                return Some(InteractionResult::Success);
            }
        }
    }

    None
}

/// Hands-on Cutting Board dish assembly:
/// Stack Farmer's Delight sandwich/salad/wrap/skewer/roll ingredients right on the board!
fn handle_board(
    host: &mut dyn ServerHost,
    level: LevelRef,
    player: PlayerRef,
    click: &BlockClick<'_>,
    be: BlockEntityRef,
) -> Option<InteractionResult> {
    ensure_slots(host, be, 1);
    let data = be.data(&*host).unwrap_or_default();
    let at = [click.pos[0] as f64 + 0.5, click.pos[1] as f64 + 0.25, click.pos[2] as f64 + 0.5];
    let held = click.stack.filter(|s| s.count() > 0).cloned();

    let mut parts: Vec<String> = match data.get(&BOARD_PARTS.into()) {
        Some(Tag::List(list)) => list
            .iter()
            .filter_map(|t| match t {
                Tag::String(s) => Some(s.to_string_lossy()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };

    let slot0 = get_slot(&*host, be, 0);
    if parts.is_empty()
        && let Some(base_item) = &slot0
    {
        parts.push(base_item.item().id(&*host).to_string());
    }

    if held.is_none() {
        if parts.len() > 1 {
            let popped_id = parts.pop()?;
            if let Some(st) = stack_from_id(&*host, &popped_id, 1) {
                give_or_drop(host, level, player, click.pos, st);
            }
            let mut patch = Compound::new();
            let list: Vec<Tag> = if parts.len() > 1 {
                parts.iter().map(|s| Tag::String(s.as_str().into())).collect()
            } else {
                Vec::new()
            };
            patch.insert(BOARD_PARTS.into(), Tag::List(list));
            let _ = be.merge_data(host, patch);
            host.block_entity_sync(click.pos);
            play_sound(host, level, "farmersdelight:block.cutting_board.remove_item", at, SoundSource::Blocks, 0.8, 1.0);
            return Some(InteractionResult::Success);
        }
        return None;
    }

    let stack = held?;
    if is_knife(&*host, &stack) || is_tool(&*host, &stack) {
        return None;
    }
    if parts.is_empty() {
        return None;
    }

    let held_id = stack.item().id(&*host).to_string();
    let mut trial = parts.clone();
    trial.push(held_id);

    match match_board(&trial) {
        MatchResult::None => None,
        MatchResult::Partial => {
            consume_one(host, player, click, &stack);
            if let Some(rem) = host.item_crafting_remainder(&stack).filter(|r| r.count() > 0) {
                give_or_drop(host, level, player, click.pos, rem);
            }
            let mut patch = Compound::new();
            patch.insert(
                BOARD_PARTS.into(),
                Tag::List(trial.iter().map(|s| Tag::String(s.as_str().into())).collect()),
            );
            let _ = be.merge_data(host, patch);
            host.block_entity_sync(click.pos);
            play_sound(host, level, "farmersdelight:block.cutting_board.place_item", at, SoundSource::Blocks, 0.8, 1.1);
            let _ = player.action_bar(host, Text::literal(format!("Board dish: {} ingredients stacked", trial.len())));
            Some(InteractionResult::Success)
        }
        MatchResult::Complete(recipe) => {
            consume_one(host, player, click, &stack);
            if let Some(rem) = host.item_crafting_remainder(&stack).filter(|r| r.count() > 0) {
                give_or_drop(host, level, player, click.pos, rem);
            }
            let _ = set_slot(host, be, 0, None);
            let mut patch = Compound::new();
            patch.insert(BOARD_PARTS.into(), Tag::List(Vec::new()));
            patch.insert("Item".into(), Tag::Compound(Compound::new()));
            let _ = be.merge_data(host, patch);
            host.block_entity_sync(click.pos);

            if let Some(out) = stack_from_id(&*host, recipe.result, recipe.count) {
                give_or_drop(host, level, player, click.pos, out);
            }
            play_sound(host, level, "farmersdelight:block.cutting_board.knife_cut", at, SoundSource::Blocks, 0.9, 1.15);
            if let Some(p) = PARTICLES.get() {
                spawn_particles(host, level, click.pos, p.happy, 8);
            }
            let nice = recipe.result.rsplit(':').next().unwrap_or(recipe.result).replace('_', " ");
            let _ = player.action_bar(host, Text::literal(format!("Assembled {nice}!")));
            Some(InteractionResult::Success)
        }
    }
}

/// Hands-on Skillet toss/flip: empty hand on a heated frying skillet flips the food (+30 cook ticks).
fn handle_skillet(
    host: &mut dyn ServerHost,
    level: LevelRef,
    player: PlayerRef,
    click: &BlockClick<'_>,
    be: BlockEntityRef,
) -> Option<InteractionResult> {
    if click.stack.is_some_and(|s| s.count() > 0) {
        return None;
    }
    let data = be.data(&*host)?;
    let total = read_int(&data, "CookTimeTotal");
    if total <= 0 {
        return None;
    }
    let cur = read_int(&data, "CookTime");
    let boosted = (cur + 30).min(total.saturating_sub(1));
    let mut patch = Compound::new();
    patch.insert("CookTime".into(), Tag::Int(boosted));
    let _ = be.merge_data(host, patch);
    host.block_entity_sync(click.pos);
    let at = [click.pos[0] as f64 + 0.5, click.pos[1] as f64 + 0.3, click.pos[2] as f64 + 0.5];
    play_sound(host, level, "farmersdelight:block.skillet.sizzle", at, SoundSource::Blocks, 0.8, 1.2);
    if let Some(p) = PARTICLES.get() {
        spawn_particles(host, level, click.pos, p.smoke, 6);
    }
    let pct = ((boosted as f64 / total as f64) * 100.0).round() as i32;
    let _ = player.action_bar(host, Text::literal(format!("Tossed skillet! ({pct}%)")));
    Some(InteractionResult::Success)
}

/// Hands-on Stove turn: empty hand on a lit stove with grilling food turns all active slots (+25 cook ticks).
fn handle_stove(
    host: &mut dyn ServerHost,
    level: LevelRef,
    player: PlayerRef,
    click: &BlockClick<'_>,
    be: BlockEntityRef,
) -> Option<InteractionResult> {
    if click.stack.is_some_and(|s| s.count() > 0) {
        return None;
    }
    let data = be.data(&*host)?;
    let (Some(Tag::IntArray(times)), Some(Tag::IntArray(totals))) = (
        data.get(&"CookingTimes".into()),
        data.get(&"CookingTotalTimes".into()),
    ) else {
        return None;
    };
    let mut next_times = times.clone();
    let mut turned = 0;
    for (t, tot) in next_times.iter_mut().zip(totals.iter()) {
        if *tot > 0 && *t < *tot {
            *t = (*t + 25).min(tot.saturating_sub(1));
            turned += 1;
        }
    }
    if turned == 0 {
        return None;
    }
    let mut patch = Compound::new();
    patch.insert("CookingTimes".into(), Tag::IntArray(next_times));
    let _ = be.merge_data(host, patch);
    host.block_entity_sync(click.pos);
    let at = [click.pos[0] as f64 + 0.5, click.pos[1] as f64 + 1.05, click.pos[2] as f64 + 0.5];
    play_sound(host, level, "farmersdelight:block.skillet.sizzle", at, SoundSource::Blocks, 0.7, 1.1);
    if let Some(p) = PARTICLES.get() {
        spawn_particles(host, level, click.pos, p.smoke, 6);
    }
    let _ = player.action_bar(host, Text::literal(format!("Turned {turned} item(s) on stove")));
    Some(InteractionResult::Success)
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
    }

    fn right_click_block(&self, host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        let click = *event.click;
        let Some(player) = host.player(click.player) else {
            return Flow::Continue;
        };
        let pid = player.entity().id() as u64;
        let Some(level) = player.entity().level(&*host) else {
            return Flow::Continue;
        };
        let Some(state) = level.block_state(&*host, click.pos).and_then(|b| host.block_state_string(b)) else {
            return Flow::Continue;
        };
        let id = block_id(&state);
        if !matches!(id, POT_ID | BOARD_ID | SKILLET_ID | STOVE_ID) {
            return Flow::Continue;
        }
        // Prevent the client's automatic OffHand follow-up packet from opening the pot GUI or
        // popping items back off the cutting board right after MainHand handled the click!
        if click.hand != Hand::Main {
            if recently_handled_main(pid) || (id == POT_ID && click.stack.is_none()) {
                *event.cancellation_result = InteractionResult::Consume;
                return Flow::Cancel;
            }
            return Flow::Continue;
        }
        let Some(be) = host.block_entity(level, click.pos) else {
            return Flow::Continue;
        };
        if player.entity().is_shift_key_down(&*host) == Some(true) {
            // Sneak + right-click on Cooking Pot opens its classic menu cleanly!
            if id == POT_ID {
                ensure_slots(host, be, 8);
                let _ = player.open_menu(host, be);
                mark_main_handled(pid);
                *event.cancellation_result = InteractionResult::Success;
                return Flow::Cancel;
            }
            return Flow::Continue;
        }
        let handled = match id {
            POT_ID => handle_pot(host, level, player, &click, be),
            BOARD_ID => handle_board(host, level, player, &click, be),
            SKILLET_ID => handle_skillet(host, level, player, &click, be),
            STOVE_ID => handle_stove(host, level, player, &click, be),
            _ => None,
        };
        if let Some(res) = handled {
            mark_main_handled(pid);
            *event.cancellation_result = res;
            return Flow::Cancel;
        }
        Flow::Continue
    }
}
