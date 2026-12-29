//! Native `BlockEntityPart` 3D diegetic renderer for Hands-On Delight.
//! Uses Horizon's real `BlockEntityDrawContext`:
//! - `draw.fluid_box`: animated pixel-art water/soup (`block/water_still` tinted to broth color)
//!   sunken inside the hollow cooking pot (`x,z 4..12`, `y 2..8.5px`).
//! - `draw.model`: Pocky's real MIT 3D wooden ladle (`handson_delight:diegesis/pot/ladle`),
//!   orbiting smoothly inside the pot when stirred!
//! - `draw.item`: real 3D pixel-art food items floating/swirling in the broth, plus real 3D
//!   `farmersdelight:iron_knife` chopping downward on the cutting board!

use crate::dishes;
use crate::station_ui;
use mod_api::{
    BlockEntityPart, BlockEntitySubmitEvent, BlockPart, ClientHost, Compound, FluidBoxOptions,
    FluidStack, Identifier, ItemDisplayContext, ItemStack, ModelRef, Tag,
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

/// Real 3D hollow Cooking Pot interior renderer:
/// sunken animated broth (`fluid_box`) + Pocky's real 3D `ladle.json` + floating 3D food items.
pub(crate) struct HandsOnPotPart;

#[mod_api::horizon_part]
impl BlockPart for HandsOnPotPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for HandsOnPotPart {
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let state_str = host.block_state_string(e.state).unwrap_or_default();
        let facing = facing_from_state(&state_str);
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
        let swirl = snap.as_ref().map(|s| (s.swirl as f32 / 1000.0).clamp(0.0, 1.0)).unwrap_or(0.0);
        let heated = snap.as_ref().map(|s| s.heated).unwrap_or(false);
        let time_s = e.draw.animation_time() / 20.0;

        // Broth color: clean water blue when empty (matching reference screenshot!), smoothly
        // tinting into vibrant simmering orange/red/golden stew as ingredients cook!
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
            0xF4
        } else if item_stacks.is_empty() {
            0xCC
        } else {
            (0xD6u32 as f32 + cook_frac * 32.0).round().clamp(190.0, 246.0) as u32
        };
        let broth_argb = (alpha << 24) | broth_rgb;

        // Hollow pot interior from Pocky's `cooking_pot.json`:
        // walls 2px thick -> inner cavity x,z in 4..12 px, floor y = 2 px, rim top y = 10 px.
        // Broth sits SUNKEN INSIDE the hollow pot at y = 5.6..8.2 px (never on top of the rim!).
        let level_px = if meal_count > 0 {
            (7.4 + (meal_count.min(4) as f32) * 0.25).min(8.4)
        } else if !item_stacks.is_empty() {
            (6.2 + (item_stacks.len().min(6) as f32) * 0.30).min(8.1)
        } else {
            5.6
        };
        let bob_px = if heated || swirl > 0.1 {
            (time_s * (3.5 + swirl as f64 * 5.0)).sin() as f32 * 0.12
        } else {
            0.0
        };
        let level_y = (level_px + bob_px) / 16.0;

        let draw = &mut *e.draw;
        draw.still();

        // 1. Real animated pixel-art water/stew via `draw.fluid_box` sunken cleanly inside walls!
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

        // 2. Pocky's REAL 3D wooden ladle (`handson_delight:diegesis/pot/ladle`)!
        // Facing yaw matches Pocky's blockstate rotation so the ladle leans naturally against the left wall.
        let facing_deg = match facing {
            1 => -90.0f32,
            2 => 180.0f32,
            3 => 90.0f32,
            _ => 0.0f32,
        };
        let (stir_deg, stir_rad) = if let Some(ref sp) = snap
            && sp.is_focused
            && sp.spoon_radius > 0.005
        {
            (sp.spoon_angle.to_degrees() as f32, (sp.spoon_radius as f32).clamp(0.0, 0.10))
        } else if swirl > 0.04 {
            (facing_deg + (time_s * swirl as f64 * 260.0) as f32, 0.03 + swirl * 0.05)
        } else {
            (facing_deg, 0.0)
        };

        if let Some(ladle) = resolve_ladle(host) {
            draw.push();
            if stir_rad > 0.001 {
                let rad = stir_deg.to_radians();
                draw.translate([rad.cos() * stir_rad, 0.0, rad.sin() * stir_rad]);
            }
            draw.rotate_about([0.0, 1.0, 0.0], stir_deg, [0.5, 0.0, 0.5]);
            if draw.model(ladle, 0xFFFF_FFFF).is_err() {
                clear_ladle_cache();
            }
            draw.pop();
        }

        // 3. Real 3D pixel-art food items floating & gently swirling in the simmering broth!
        let orbit_speed = 0.25 + swirl as f64 * 3.6 + if heated { 0.35 } else { 0.0 };
        let n_items = item_stacks.len().min(6);
        for (idx, stack) in item_stacks.iter().take(6).enumerate() {
            let ang = (idx as f64) * (std::f64::consts::TAU / (n_items.max(1) as f64))
                + time_s * orbit_speed;
            let rad = if n_items == 1 {
                0.05
            } else {
                0.105 + ((idx % 2) as f64) * 0.035
            };
            let bob = (time_s * 2.8 + idx as f64 * 1.3).sin() as f32 * 0.012;
            let ix = 0.5 + (ang.cos() * rad) as f32;
            let iz = 0.5 + (ang.sin() * rad) as f32;
            let iy = level_y - 0.006 + bob;
            let sc = 0.26 * (1.0 - cook_frac * 0.22);

            draw.push();
            draw.translate([ix, iy, iz]);
            draw.rotate_about([0.0, 1.0, 0.0], (ang.to_degrees() as f32) + idx as f32 * 41.0, [0.0; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], 82.0, [0.0; 3]);
            draw.scale([sc, sc, sc]);
            draw.item(stack, ItemDisplayContext::Fixed, None, idx as i32);
            draw.pop();
        }
    }
}

/// Real 3D animated chopping knife on the Cutting Board when the player chops!
pub(crate) struct HandsOnBoardPart;

#[mod_api::horizon_part]
impl BlockPart for HandsOnBoardPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for HandsOnBoardPart {
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some((chop_anim, chop_done, chop_total)) = station_ui::board_chop_snapshot(e.pos) else {
            return;
        };
        if chop_anim <= 0.01 || chop_total == 0 {
            return;
        }
        let Ok(ident) = Identifier::parse("farmersdelight:iron_knife") else { return };
        let Some(key) = host.item_key(&ident) else { return };
        let Some(knife) = ItemStack::new(key, 1) else { return };

        let swing = (chop_anim * std::f64::consts::PI).sin() as f32;
        let idx = chop_done.saturating_sub(1).min(chop_total.saturating_sub(1)) as f32;
        let denom = chop_total.saturating_sub(1).max(1) as f32;
        let frac = 0.30 + 0.40 * (idx / denom);
        let ky = 0.14 + (1.0 - swing) * 0.24;

        let draw = &mut *e.draw;
        draw.still();
        draw.push();
        draw.translate([0.52, ky, frac]);
        draw.rotate_about([0.0, 1.0, 0.0], 90.0, [0.0; 3]);
        draw.rotate_about([0.0, 0.0, 1.0], -125.0 - swing * 25.0, [0.0; 3]);
        draw.scale([0.58, 0.58, 0.58]);
        draw.item(&knife, ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }
}
