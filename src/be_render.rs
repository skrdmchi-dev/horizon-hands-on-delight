//! 1:1 `BlockEntityPart` 3D renderers for Hands-On Delight (MIT, based on Pocky's `PotBehavior`,
//! `BoardBehavior`, and `SkilletBehavior`):
//! - `HandsOnPotPart`: sunken animated broth (`draw.fluid_box`), Pocky's real 3D `ladle.json`
//!   posed by exact `PotBehavior.pose()` (`tipX`, `tipZ`, `grip`, `restLean=22.5°`, `STIR_LEAN=7°`),
//!   ZERO auto-spin, and swirling 3D food items reacting only to real hand swirl!
//! - `HandsOnBoardPart`: live 3D knife/axe hovering over the cutting board following the cursor,
//!   snapping onto the active dashed cut line (`SNAP=1.4px`), translucent (`0x8CFFFFFF`) when
//!   offered from inventory or opaque (`0xFFFFFFFF`) when held on cursor, slicing down in 0.05s!
//! - `HandsOnSkilletPart`: real 3D flat sizzling food on the skillet with exact progressive searing
//!   (`SEARED=0xFFB8875C`, `SEAR=0.7`) and full 3D airborne 180° flip arc (`FLIGHT=0.32s`, `HEIGHT=4.5px`)!

use crate::book3d;
use crate::dishes;
use crate::station_ui;
use mod_api::{
    BlockEntityPart, BlockEntityRenderBoundingBoxEvent, BlockEntitySubmitEvent, BlockPart,
    ClientHost, Compound, FluidBoxOptions, FluidStack, Identifier, ItemDisplayContext, ItemStack,
    ModelRef, Tag,
};
use std::sync::Mutex;

pub(crate) const LADLE_MODEL_ID: &str = "handson_delight:diegesis/pot/ladle";

static LADLE_MODEL: Mutex<Option<ModelRef>> = Mutex::new(None);

fn resolve_ladle(host: &dyn ClientHost) -> Option<ModelRef> {
    if let Some(m) = *LADLE_MODEL.lock().unwrap_or_else(|e| e.into_inner()) {
        return Some(m);
    }
    let id = Identifier::parse(LADLE_MODEL_ID).ok()?;
    let m = host.render_assets().model(&id).ok()?;
    *LADLE_MODEL.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
    Some(m)
}

fn clear_ladle_cache() {
    *LADLE_MODEL.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn facing_from_state(state: &str) -> u8 {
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

fn facing_deg(facing: u8) -> f32 {
    match facing {
        1 => -90.0,
        2 => 180.0,
        3 => 90.0,
        _ => 0.0,
    }
}

fn read_nbt_items(host: &dyn ClientHost, nbt: &Compound) -> (Vec<ItemStack>, Option<ItemStack>) {
    let mut items = Vec::new();
    let meal = match nbt.get(&"farmersdelight:meal".into()) {
        Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(host, c),
        _ => None,
    };
    if let Some(Tag::Compound(shown)) = nbt.get(&"ShownInputs".into()) {
        for i in 0..6 {
            let k = i.to_string();
            if let Some(Tag::Compound(c)) = shown.get(&k.as_str().into())
                && !c.is_empty()
                && let Some(st) = ItemStack::from_nbt(host, c)
            {
                items.push(st);
            }
        }
    }
    (items, meal)
}

/// Exact `PotBehavior.java` 3D Cooking Pot interior renderer.
pub(crate) struct HandsOnPotPart;

#[mod_api::horizon_part]
impl BlockPart for HandsOnPotPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for HandsOnPotPart {
    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-5.0, -3.0, -5.0, 6.0, 6.0, 6.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let state_str = host.block_state_string(e.state).unwrap_or_default();
        let facing = facing_from_state(&state_str);
        if let Some(bsnap) = station_ui::book_render_snapshot(e.pos) {
            book3d::draw_book(host, &mut *e.draw, facing, &bsnap);
        }
        let snap = station_ui::pot_render_snapshot(e.pos);
        let (nbt_items, nbt_meal) = read_nbt_items(host, &e.entity.nbt);

        let item_stacks: Vec<ItemStack> = if let Some(ref sp) = snap
            && !sp.items.is_empty()
        {
            sp.items
                .iter()
                .filter_map(|id| {
                    let ident = Identifier::parse(id).ok()?;
                    let key = host.item_key(&ident)?;
                    ItemStack::new(key, 1)
                })
                .collect()
        } else {
            nbt_items
        };

        let meal_count = snap
            .as_ref()
            .map(|s| s.meal_count)
            .unwrap_or_else(|| nbt_meal.as_ref().map_or(0, |m| m.count().min(64) as u8));
        let cook_frac = snap
            .as_ref()
            .map(|s| {
                if s.cook_total > 0 {
                    (s.cook_time as f32 / s.cook_total as f32).clamp(0.0, 1.0)
                } else if s.meal_count > 0 {
                    1.0
                } else {
                    0.0
                }
            })
            .unwrap_or(if meal_count > 0 { 1.0 } else { 0.0 });
        let heated = snap.as_ref().map(|s| s.heated).unwrap_or(false);
        let time_s = e.draw.animation_time() / 20.0;

        // Broth color & opacity matching `PotBehavior.WATER_ALPHA (0xA0) -> SOUP_ALPHA (0xF0)`
        let broth_rgb = if let Some(ref sp) = snap
            && sp.broth_rgb != 0
        {
            (sp.broth_rgb as u32) & 0x00FF_FFFF
        } else if !item_stacks.is_empty() || meal_count > 0 {
            let ids: Vec<String> = item_stacks.iter().map(|s| s.item().id(host).as_str().to_owned()).collect();
            let meal_id = nbt_meal
                .as_ref()
                .map(|m| m.item().id(host).as_str().to_owned())
                .unwrap_or_default();
            dishes::blend_broth_color(&ids, &meal_id, cook_frac)
        } else {
            0x3F76E4
        };
        let alpha: u32 = if meal_count > 0 {
            0xF0
        } else if item_stacks.is_empty() {
            0xC8
        } else {
            (0xC8u32 as f32 + cook_frac * 40.0).round().clamp(180.0, 244.0) as u32
        };
        let broth_argb = (alpha << 24) | broth_rgb;

        // Exact Pocky `BROTH_BASE = 58%`, `BROTH_PER_STACK = 6%`, `SOUP_BASE = 74%`, `depth = 6.5px`, `floor = 2.0px`
        let fill_pct = if meal_count > 0 {
            (74.0 + (meal_count.min(5) as f32) * 5.0).min(100.0) / 100.0
        } else {
            (58.0 + (item_stacks.len().min(6) as f32) * 6.0).min(94.0) / 100.0
        };
        let level_px = 2.0 + 6.5 * fill_pct;
        let swirl = snap.as_ref().map(|s| s.swirl).unwrap_or(0.0);
        let bob_px = if heated || swirl > 0.05 {
            (time_s * (3.2 + swirl as f64 * 4.5)).sin() as f32 * 0.08
        } else {
            0.0
        };
        let level_y = (level_px + bob_px) / 16.0;

        let draw = &mut *e.draw;
        draw.still();

        // 1. Sunken animated pixel-art water/soup inside hollow pot walls [4..12 px]
        if let Some(water_key) = host.fluid_key("minecraft:water") {
            let stack = FluidStack::new(water_key, 1000);
            let mut opts = FluidBoxOptions::new(false, 0.0);
            opts.argb = Some(broth_argb);
            let _ = draw.fluid_box(
                &stack,
                [4.0 / 16.0, 2.0 / 16.0, 4.0 / 16.0, 12.0 / 16.0, level_y, 12.0 / 16.0],
                opts,
            );
        }

        // 2. Exact `PotBehavior.pose()`: wooden ladle stands STILL at rest (`tipX=0, tipZ=0, grip=0`),
        //    and moves/tilts DIRECTLY with the player's mouse hand when grabbed (`tipX, tipZ` in pixels)!
        let (tip_x_px, tip_z_px, grip, turned) = snap
            .as_ref()
            .map(|s| (s.tip_x, s.tip_z, s.grip, s.turned))
            .unwrap_or((0.0, 0.0, 0.0, 0.0));

        if let Some(ladle) = resolve_ladle(host) {
            // `ladle.json` has built-in rotation -22.5° about Z through pivot [8, 3, 8] (0.5, 3/16, 0.5).
            // When `grip` rises 0 -> 1, counter-rotate out of rest lean toward upright + slight hand lean `STIR_LEAN = 7°`!
            let spoon_reach = 2.3f32;
            let rest_lean_deg = 22.5f32;
            let hand_lean_z_deg = -(tip_x_px / spoon_reach) * 7.0;
            let hand_lean_x_deg = (tip_z_px / spoon_reach) * 7.0;
            // Counteract built-in -22.5° Z lean as grip goes 0 -> 1, then apply hand lean!
            let delta_z = grip * (rest_lean_deg + hand_lean_z_deg);
            let delta_x = grip * hand_lean_x_deg;

            draw.push();
            draw.rotate_about([0.0, 1.0, 0.0], facing_deg(facing), [0.5, 0.0, 0.5]);
            // Translate tip directly to `(tip_x_px, 0, tip_z_px)` in pot-local coordinates!
            draw.translate([tip_x_px / 16.0, 0.0, tip_z_px / 16.0]);
            draw.rotate_about([0.0, 0.0, 1.0], delta_z, [0.5, 3.0 / 16.0, 0.5]);
            draw.rotate_about([1.0, 0.0, 0.0], delta_x, [0.5, 3.0 / 16.0, 0.5]);
            if draw.model(ladle, 0xFFFF_FFFF).is_err() {
                clear_ladle_cache();
            }
            draw.pop();
        }

        // 3. Real 3D food items floating cleanly ON TOP of the broth, dissolving as cook_frac -> 1.0!
        let n_items = item_stacks.len().min(6);
        let drift_r = 2.1 / 16.0; // exact `PotBehavior.DRIFT_RADIUS`
        for (idx, stack) in item_stacks.iter().take(6).enumerate() {
            let ang = (idx as f32) * (std::f32::consts::TAU / (n_items.max(1) as f32)) + turned + 0.6;
            let rad = if n_items == 1 { drift_r * 0.45 } else { drift_r };
            let bob = (time_s * 2.4 + idx as f64 * 1.3).sin() as f32 * 0.008;
            let ix = 0.5 + ang.cos() * rad;
            let iz = 0.5 + ang.sin() * rad;
            let iy = level_y + 0.012 + bob;
            let sc = 0.28 * (1.0 - cook_frac * 0.55);

            draw.push();
            draw.rotate_about([0.0, 1.0, 0.0], facing_deg(facing), [0.5, 0.0, 0.5]);
            draw.translate([ix, iy, iz]);
            draw.rotate_about([0.0, 1.0, 0.0], ang.to_degrees() + idx as f32 * 37.0, [0.0; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], 84.0, [0.0; 3]);
            draw.scale([sc, sc, sc]);
            draw.item(stack, ItemDisplayContext::Fixed, None, idx as i32);
            draw.pop();
        }
    }
}

/// Exact `BoardBehavior.java` live 3D Knife/Tool hovering over the Cutting Board following the mouse cursor!
pub(crate) struct HandsOnBoardPart;

#[mod_api::horizon_part]
impl BlockPart for HandsOnBoardPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for HandsOnBoardPart {
    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-5.0, -3.0, -5.0, 6.0, 6.0, 6.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let state_str = host.block_state_string(e.state).unwrap_or_default();
        let facing = facing_from_state(&state_str);
        if let Some(bsnap) = station_ui::book_render_snapshot(e.pos) {
            book3d::draw_book(host, &mut *e.draw, facing, &bsnap);
        }
        let Some(ks) = station_ui::board_knife_snapshot(e.pos) else {
            return;
        };
        if !ks.visible || ks.tool_id.is_empty() {
            return;
        }
        let Ok(ident) = Identifier::parse(&ks.tool_id) else { return };
        let Some(key) = host.item_key(&ident) else { return };
        let Some(tool_stack) = ItemStack::new(key, 1) else { return };

        // Exact `BoardBehavior`: knife hovers at `HOVER = 2.4px` above item top (`TOP + 1px`),
        // plunges cleanly down during `CHOP_DOWN = 0.05s`, rises back during `CHOP_UP = 0.14s`!
        let plunge = if ks.chop_age >= 0.0 {
            if ks.chop_age < 0.05 {
                ks.chop_age / 0.05
            } else if ks.chop_age < 0.19 {
                1.0 - (ks.chop_age - 0.05) / 0.14
            } else {
                0.0
            }
        } else {
            0.0
        };
        let ky = (3.8 - plunge * 2.0) / 16.0;
        let tint = if ks.offered { 0x8CFFFFFF } else { 0xFFFFFFFF };

        let draw = &mut *e.draw;
        draw.still();
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], facing_deg(facing), [0.5, 0.0, 0.5]);
        draw.translate([0.5 + ks.knife_x / 16.0, ky, 0.5 + ks.knife_z / 16.0]);
        // Exact collinear blade orientation: rotate about Y to match dashed cut line (`along = (cos a, sin a)`),
        // keeping blade strictly IN-PLANE (zero sideways roll!) and pitching tip cleanly downward during plunge!
        draw.rotate_about([0.0, 1.0, 0.0], -ks.knife_angle_deg, [0.0; 3]);
        draw.rotate_about([0.0, 0.0, 1.0], -126.0 - plunge * 22.0, [0.0; 3]);
        draw.scale([0.54, 0.54, 0.54]);
        draw.item_tinted(&tool_stack, ItemDisplayContext::Fixed, None, 0, tint);
        draw.pop();
    }
}

/// Exact `SkilletBehavior.java` 3D Skillet renderer: progressive searing (`SEARED=0xFFB8875C`, `SEAR=0.7`)
/// + real 3D airborne 180° flip arc (`FLIGHT=0.32s`, `HEIGHT=4.5px`) when the cook tosses the pan!
pub(crate) struct HandsOnSkilletPart;

#[mod_api::horizon_part]
impl BlockPart for HandsOnSkilletPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for HandsOnSkilletPart {
    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-5.0, -3.0, -5.0, 6.0, 6.0, 6.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let state_str = host.block_state_string(e.state).unwrap_or_default();
        let facing = facing_from_state(&state_str);
        if let Some(bsnap) = station_ui::book_render_snapshot(e.pos) {
            book3d::draw_book(host, &mut *e.draw, facing, &bsnap);
        }
        // Only take over food rendering when Hands-On Delight manages this skillet (`HandsOnByHand != 0`)
        let managed = matches!(e.entity.nbt.get(&"HandsOnByHand".into()), Some(Tag::Int(n)) if *n != 0)
            || matches!(e.entity.nbt.get(&"HandsOnByHand".into()), Some(Tag::Byte(b)) if *b != 0);
        if !managed {
            return;
        }
        let snap = station_ui::skillet_render_snapshot(e.pos);
        let item_id = snap
            .as_ref()
            .and_then(|s| s.item_id.clone())
            .or_else(|| {
                if let Some(Tag::Compound(c)) = e.entity.nbt.get(&"CookingItem".into())
                    && !c.is_empty()
                    && let Some(st) = ItemStack::from_nbt(host, c)
                {
                    Some(st.item().id(host).as_str().to_owned())
                } else {
                    None
                }
            });
        let Some(id) = item_id else { return };

        let (fry_up, fry_ready, toss_t, strength, count, heated) = snap
            .as_ref()
            .map(|s| (s.fry_up, s.fry_ready, s.toss_age, s.toss_strength, s.count.max(1), s.heated))
            .unwrap_or((0.0, false, -1.0, 0.4, 1, false));

        // Exact `SkilletBehavior.flip`: 0 -> +90° (edge on at apex), then -90° -> 0° landing cleanly!
        let flight = 0.32 + 0.12 * strength;
        let height_blocks = (4.5 + 6.0 * strength) / 16.0;
        let (lift_y, flip_deg) = if toss_t >= 0.0 && toss_t < flight {
            let u = (toss_t / flight).clamp(0.0, 1.0);
            let arc = 4.0 * u * (1.0 - u) * height_blocks;
            let deg = if u < 0.5 { u * 180.0 } else { -90.0 + (u - 0.5) * 180.0 };
            (arc, deg)
        } else {
            (0.0, 0.0)
        };

        // Exact `KitchenLooks.opened(egg)` + `SkilletBehavior`:
        // - Raw egg cracks IMMEDIATELY into `farmersdelight:fried_egg`, turning from pale translucent `RAW_EGG=0xC8E6E2D8` -> opaque `0xFFFFFFFF`!
        // - Two-sided food (steak/bacon/chicken) swaps immediately to its cooked texture once its top side is seared (`fry_up >= 0.80`) or `fry_ready`!
        let is_egg = id == "minecraft:egg";
        let show_id = if is_egg {
            "farmersdelight:fried_egg"
        } else if fry_ready || fry_up >= 0.80 {
            dishes::find_fry(&id).map(|f| f.result).unwrap_or(id.as_str())
        } else {
            id.as_str()
        };
        let Ok(ident) = Identifier::parse(show_id) else { return };
        let Some(key) = host.item_key(&ident) else { return };
        let Some(stack) = ItemStack::new(key, 1) else { return };

        // Exact `KitchenLooks.fryingTint`: translucent raw egg -> solid white, or rich golden-brown sear (`0xFFA87042`) on meats!
        let lerp_ch = |a: u32, b: u32, f: f32| ((a as f32 + (b as f32 - a as f32) * f).round().clamp(0.0, 255.0)) as u32;
        let tint = if is_egg {
            let f = if fry_ready { 1.0 } else { fry_up.clamp(0.0, 1.0) };
            (lerp_ch(0xC8, 0xFF, f) << 24)
                | (lerp_ch(0xE6, 0xFF, f) << 16)
                | (lerp_ch(0xE2, 0xFF, f) << 8)
                | lerp_ch(0xD8, 0xFF, f)
        } else if fry_ready || fry_up >= 0.80 {
            0xFFFF_FFFF
        } else {
            let f = (fry_up * 0.85).clamp(0.0, 0.85);
            0xFF00_0000 | (lerp_ch(0xFF, 0xA8, f) << 16) | (lerp_ch(0xFF, 0x70, f) << 8) | lerp_ch(0xFF, 0x42, f)
        };

        // Subtle ready swell (`READY_SWELL = 0.05`, `READY_BEAT = 1.3s`) when done & waiting in pan!
        let time_s = (e.draw.animation_time() / 20.0) as f32;
        let swell = if fry_ready {
            1.0 + 0.05 * (0.5 + 0.5 * (time_s * std::f32::consts::TAU / 1.3).sin())
        } else {
            1.0
        };

        // Exact `SkilletBehavior` piece spread (1..=4 visible pieces in pan for batches)
        let shown_pieces: &[[f32; 2]] = match count {
            1 => &[[0.0, 0.0]],
            2 => &[[-2.2 / 16.0, -0.8 / 16.0], [2.2 / 16.0, 0.8 / 16.0]],
            3 => &[[-2.2 / 16.0, -1.6 / 16.0], [2.2 / 16.0, -1.2 / 16.0], [0.0, 2.0 / 16.0]],
            _ => &[
                [-2.2 / 16.0, -2.0 / 16.0],
                [2.2 / 16.0, -2.0 / 16.0],
                [-2.2 / 16.0, 2.0 / 16.0],
                [2.2 / 16.0, 2.0 / 16.0],
            ],
        };
        let sc = (if count == 1 { 0.62 } else { 0.44 }) * swell;

        let draw = &mut *e.draw;
        draw.still();

        // Exact `PanOil.java`: thin shimmering translucent amber oil film on pan bottom while heated!
        if heated
            && let Some(water_key) = host.fluid_key("minecraft:water")
        {
            let oil_stack = FluidStack::new(water_key, 1000);
            let shimmer = 1.0 - 0.12 + 0.12 * (time_s * 2.6).sin();
            let alpha = ((130.0 * shimmer).round().clamp(60.0, 175.0)) as u32;
            let mut opts = FluidBoxOptions::new(false, 0.0);
            opts.argb = Some((alpha << 24) | 0xD89A36);
            let _ = draw.fluid_box(
                &oil_stack,
                [3.0 / 16.0, 1.02 / 16.0, 3.0 / 16.0, 13.0 / 16.0, 1.18 / 16.0, 13.0 / 16.0],
                opts,
            );
        }

        for (idx, &[ox, oz]) in shown_pieces.iter().enumerate() {
            draw.push();
            draw.rotate_about([0.0, 1.0, 0.0], facing_deg(facing), [0.5, 0.0, 0.5]);
            draw.translate([0.5 + ox, 0.09 + lift_y + (idx as f32) * 0.002, 0.5 + oz]);
            draw.rotate_about([1.0, 0.0, 0.0], 90.0 + flip_deg, [0.0; 3]);
            draw.scale([sc, sc, sc]);
            draw.item_tinted(&stack, ItemDisplayContext::Fixed, None, idx as i32, tint);
            draw.pop();
        }
    }
}

/// Exact `StoveBehavior.java` 6-spot Cast-Iron Stove renderer:
/// renders each Hands-On Delight by-hand piece on the 6 grill spots (`stove.json`: `[12.8, 11.2]..[3.2, 4.8]`),
/// with progressive searing (`SEARED=0xFFB8875C`, `SEAR=0.7`), per-piece parabolic 180° flip arc
/// (`FLIGHT=0.30s`, `RISE=3.0px`), and cooked look swap!
pub(crate) struct HandsOnStovePart;

#[mod_api::horizon_part]
impl BlockPart for HandsOnStovePart {}

/// Exact `stove.json` piece offsets in block pixels relative to center `[8, 8]`:
/// `piece_0=[12.8,11.2], piece_1=[8,11.2], piece_2=[3.2,11.2], piece_3=[12.8,4.8], piece_4=[8,4.8], piece_5=[3.2,4.8]`
pub(crate) const STOVE_SPOT_PX: [[f32; 2]; 6] = [
    [4.8, 3.2],
    [0.0, 3.2],
    [-4.8, 3.2],
    [4.8, -3.2],
    [0.0, -3.2],
    [-4.8, -3.2],
];

#[mod_api::horizon_part]
impl BlockEntityPart for HandsOnStovePart {
    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-5.0, -3.0, -5.0, 6.0, 6.0, 6.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let state_str = host.block_state_string(e.state).unwrap_or_default();
        let facing = facing_from_state(&state_str);
        if let Some(bsnap) = station_ui::book_render_snapshot(e.pos) {
            book3d::draw_book(host, &mut *e.draw, facing, &bsnap);
        }
        let by_hand_mask = match e.entity.nbt.get(&"HandsOnStoveMask".into()) {
            Some(Tag::Int(m)) => *m as u32,
            Some(Tag::Byte(m)) => *m as u32,
            _ => 0,
        };
        if by_hand_mask == 0 {
            return;
        }
        let snap = station_ui::stove_render_snapshot(e.pos);
        let time_s = (e.draw.animation_time() / 20.0) as f32;

        let draw = &mut *e.draw;
        draw.still();

        for i in 0..6usize {
            if (by_hand_mask & (1 << i)) == 0 {
                continue;
            }
            let item_id = snap
                .as_ref()
                .and_then(|s| s.items[i].clone())
                .or_else(|| {
                    if let Some(Tag::Compound(shown)) = e.entity.nbt.get(&"Shown".into())
                        && let Some(Tag::Compound(c)) = shown.get(&i.to_string().as_str().into())
                        && !c.is_empty()
                        && let Some(st) = ItemStack::from_nbt(host, c)
                    {
                        Some(st.item().id(host).as_str().to_owned())
                    } else {
                        None
                    }
                });
            let Some(id) = item_id else { continue };
            let (up, ready, flip_age) = snap
                .as_ref()
                .map(|s| (s.up[i], s.ready[i], s.flip_age[i]))
                .unwrap_or((0.0, false, -1.0));

            let is_egg = id == "minecraft:egg";
            let show_id = if is_egg {
                "farmersdelight:fried_egg"
            } else if ready || up >= 0.80 {
                dishes::find_fry(&id).map(|f| f.result).unwrap_or(id.as_str())
            } else {
                id.as_str()
            };
            let Ok(ident) = Identifier::parse(show_id) else { continue };
            let Some(key) = host.item_key(&ident) else { continue };
            let Some(stack) = ItemStack::new(key, 1) else { continue };

            // Exact `StoveBehavior.FLIGHT = 0.30s`, `RISE = 3.0px`: 0 -> +90°, then -90° -> 0°
            let (lift_y, flip_deg) = if flip_age >= 0.0 && flip_age < 0.30 {
                let u = (flip_age / 0.30).clamp(0.0, 1.0);
                let deg = if u < 0.5 { u * 180.0 } else { -90.0 + (u - 0.5) * 180.0 };
                (4.0 * u * (1.0 - u) * (3.0 / 16.0), deg)
            } else {
                (0.0, 0.0)
            };

            let lerp_ch = |a: u32, b: u32, f: f32| ((a as f32 + (b as f32 - a as f32) * f).round().clamp(0.0, 255.0)) as u32;
            let tint = if is_egg {
                let f = if ready { 1.0 } else { up.clamp(0.0, 1.0) };
                (lerp_ch(0xC8, 0xFF, f) << 24)
                    | (lerp_ch(0xE6, 0xFF, f) << 16)
                    | (lerp_ch(0xE2, 0xFF, f) << 8)
                    | lerp_ch(0xD8, 0xFF, f)
            } else if ready || up >= 0.80 {
                0xFFFF_FFFF
            } else {
                let f = (up * 0.85).clamp(0.0, 0.85);
                0xFF00_0000 | (lerp_ch(0xFF, 0xA8, f) << 16) | (lerp_ch(0xFF, 0x70, f) << 8) | lerp_ch(0xFF, 0x42, f)
            };

            let swell = if ready {
                1.0 + 0.05 * (0.5 + 0.5 * (time_s * std::f32::consts::TAU / 1.3).sin())
            } else {
                1.0
            };
            let sc = (5.0 / 16.0) * 1.15 * swell; // exact `StoveBehavior.SIZE = 5.0px`
            let [ox, oz] = STOVE_SPOT_PX[i];

            draw.push();
            draw.rotate_about([0.0, 1.0, 0.0], facing_deg(facing), [0.5, 0.0, 0.5]);
            draw.translate([0.5 + ox / 16.0, 16.02 / 16.0 + lift_y, 0.5 + oz / 16.0]);
            draw.rotate_about([1.0, 0.0, 0.0], 90.0 + flip_deg, [0.0; 3]);
            draw.scale([sc, sc, sc]);
            draw.item_tinted(&stack, ItemDisplayContext::Fixed, None, i as i32, tint);
            draw.pop();
        }
    }
}
