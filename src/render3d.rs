//! 3D in-world diegetic renderer for Hands-On Delight (`Hooks::submit_custom_geometry`).
//! Draws animated bubbling colored soup, the 3D stirring wooden spoon, floating ingredients,
//! cutting board slice guides & chopping knife blade, and skillet/stove sizzle effects.

use crate::dishes;
use crate::net::{KIND_BOARD, KIND_POT, KIND_SKILLET, KIND_STOVE, StationSync};
use mod_api::{WorldDepth, WorldDrawContext, WorldQuad};

#[inline]
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn shade(argb: u32, normal: [f64; 3]) -> u32 {
    let a = (argb >> 24) & 0xFF;
    let light = dot(normal, [0.3, 0.88, 0.25]).clamp(-1.0, 1.0);
    let f = (0.76 + light * 0.24).clamp(0.50, 1.0);
    let r = ((((argb >> 16) & 0xFF) as f64) * f).round().clamp(0.0, 255.0) as u32;
    let g = ((((argb >> 8) & 0xFF) as f64) * f).round().clamp(0.0, 255.0) as u32;
    let b = (((argb & 0xFF) as f64) * f).round().clamp(0.0, 255.0) as u32;
    (a << 24) | (r << 16) | (g << 8) | b
}

fn push_box(
    out: &mut Vec<WorldQuad>,
    room: usize,
    cam: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    argb: u32,
) {
    if out.len() + 6 > room {
        return;
    }
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let faces: [([[f64; 3]; 4], [f64; 3]); 6] = [
        ([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], [0.0, 1.0, 0.0]),
        ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], [0.0, -1.0, 0.0]),
        ([[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]], [0.0, 0.0, -1.0]),
        ([[x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [x0, y0, z1]], [0.0, 0.0, 1.0]),
        ([[x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [x0, y0, z0]], [-1.0, 0.0, 0.0]),
        ([[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]], [1.0, 0.0, 0.0]),
    ];
    for (c, n) in faces {
        if out.len() >= room {
            break;
        }
        if dot(n, sub(cam, c[0])) > 0.0 {
            out.push(WorldQuad::new(c, shade(argb, n), WorldDepth::Tested));
        }
    }
}

/// Push an oriented beam from `a` to `b` with half-thickness `(hw, hh)`.
fn push_rod(
    out: &mut Vec<WorldQuad>,
    room: usize,
    cam: [f64; 3],
    a: [f64; 3],
    b: [f64; 3],
    hw: f64,
    hh: f64,
    argb: u32,
) {
    if out.len() + 6 > room {
        return;
    }
    let d = sub(b, a);
    let dl = dot(d, d).sqrt();
    if dl < 1e-5 {
        return;
    }
    let fwd = [d[0] / dl, d[1] / dl, d[2] / dl];
    let ref_up = if fwd[1].abs() > 0.92 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = {
        let c = [
            fwd[1] * ref_up[2] - fwd[2] * ref_up[1],
            fwd[2] * ref_up[0] - fwd[0] * ref_up[2],
            fwd[0] * ref_up[1] - fwd[1] * ref_up[0],
        ];
        let l = dot(c, c).sqrt().max(1e-6);
        [c[0] / l, c[1] / l, c[2] / l]
    };
    let v = [
        u[1] * fwd[2] - u[2] * fwd[1],
        u[2] * fwd[0] - u[0] * fwd[2],
        u[0] * fwd[1] - u[1] * fwd[0],
    ];
    let pt = |base: [f64; 3], su: f64, sv: f64| {
        [
            base[0] + u[0] * (su * hw) + v[0] * (sv * hh),
            base[1] + u[1] * (su * hw) + v[1] * (sv * hh),
            base[2] + u[2] * (su * hw) + v[2] * (sv * hh),
        ]
    };
    let a0 = pt(a, -1.0, -1.0);
    let a1 = pt(a, 1.0, -1.0);
    let a2 = pt(a, 1.0, 1.0);
    let a3 = pt(a, -1.0, 1.0);
    let b0 = pt(b, -1.0, -1.0);
    let b1 = pt(b, 1.0, -1.0);
    let b2 = pt(b, 1.0, 1.0);
    let b3 = pt(b, -1.0, 1.0);

    let faces: [([[f64; 3]; 4], [f64; 3]); 6] = [
        ([a0, b0, b1, a1], [-v[0], -v[1], -v[2]]),
        ([a2, b2, b3, a3], v),
        ([a3, b3, b0, a0], [-u[0], -u[1], -u[2]]),
        ([a1, b1, b2, a2], u),
        ([a0, a1, a2, a3], [-fwd[0], -fwd[1], -fwd[2]]),
        ([b3, b2, b1, b0], fwd),
    ];
    for (c, n) in faces {
        if out.len() >= room {
            break;
        }
        if dot(n, sub(cam, c[0])) > 0.0 {
            out.push(WorldQuad::new(c, shade(argb, n), WorldDepth::Tested));
        }
    }
}

fn lerp_rgb(a: u32, b: u32, t: f64) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |shift: u32| {
        let ca = ((a >> shift) & 0xFF) as f64;
        let cb = ((b >> shift) & 0xFF) as f64;
        (ca + (cb - ca) * t).round().clamp(0.0, 255.0) as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

/// Render a Cooking Pot's bubbling colored stew, wooden spoon, floating ingredients, and bubbles!
fn draw_pot(
    out: &mut Vec<WorldQuad>,
    room: usize,
    cam: [f64; 3],
    st: &StationSync,
    time_s: f64,
    spoon_angle: f64,
    spoon_stir_radius: f64,
) {
    let bx = st.x as f64;
    let by = st.y as f64;
    let bz = st.z as f64;
    let cx = bx + 0.5;
    let cz = bz + 0.5;

    // Inside of Farmer's Delight Cooking Pot: walls at 2px..14px (0.125..0.875), top face at 10px (0.625).
    // Place undulating liquid flush at 10.12..10.55px (0.632..0.659) right inside the 1px rim!
    let cook_frac = if st.cook_total > 0 {
        (st.cook_time as f64 / st.cook_total as f64).clamp(0.0, 1.0)
    } else if st.meal_count > 0 {
        1.0
    } else {
        0.0
    };
    let swirl = (st.swirl as f64 / 1000.0).clamp(0.0, 1.0);
    let fill_px = if st.meal_count > 0 {
        (10.22 + (st.meal_count.min(4) as f64) * 0.08).min(10.55)
    } else {
        (10.14 + (st.items.len().min(6) as f64) * 0.06).min(10.50)
    };
    let surface_y = by + fill_px / 16.0;

    // Broth color + opacity: translucent water (0xB8) -> rich opaque stew (0xF5)
    let base_rgb = if st.broth_rgb != 0 { st.broth_rgb as u32 & 0x00FF_FFFF } else { 0x3F76E4 };
    let alpha: u32 = if st.meal_count > 0 {
        0xF4
    } else if st.items.is_empty() {
        0xB0
    } else {
        (0xB8u32 as f64 + cook_frac * 56.0).round().clamp(160.0, 245.0) as u32
    };

    // 1. 4x4 undulating liquid surface inside pot cavity [0.19..0.81] so it never clips outside walls!
    let inner_min = 0.195;
    let inner_max = 0.805;
    let step = (inner_max - inner_min) / 4.0;
    let foam_rgb = lerp_rgb(base_rgb, 0xFFF2DC, 0.55);
    let dark_rgb = lerp_rgb(base_rgb, 0x1E0D06, 0.28);

    let boil_amp = if st.heated { 0.008 + swirl * 0.010 } else { 0.002 + swirl * 0.006 };
    let sample_y = |vx: f64, vz: f64| {
        let rx = vx - cx;
        let rz = vz - cz;
        let r = (rx * rx + rz * rz).sqrt();
        let ang = rz.atan2(rx);
        surface_y + (time_s * (3.5 + swirl * 6.0) + ang * 2.0 - r * 14.0).sin() * boil_amp
    };

    for gx in 0..4 {
        for gz in 0..4 {
            let x0 = bx + inner_min + gx as f64 * step;
            let x1 = x0 + step;
            let z0 = bz + inner_min + gz as f64 * step;
            let z1 = z0 + step;
            let y00 = sample_y(x0, z0);
            let y01 = sample_y(x0, z1);
            let y11 = sample_y(x1, z1);
            let y10 = sample_y(x1, z0);

            // Subtle swirl & rim foam color modulation matching real Hands-On Delight!
            let is_edge = gx == 0 || gx == 3 || gz == 0 || gz == 3;
            let shimmer = 0.5 + 0.5 * (time_s * 2.8 + (gx as f64 * 1.7 + gz as f64 * 2.3)).sin();
            let cell_rgb = if is_edge && (st.heated || swirl > 0.15) {
                lerp_rgb(base_rgb, foam_rgb, 0.28 + 0.25 * shimmer)
            } else if shimmer > 0.65 {
                lerp_rgb(base_rgb, foam_rgb, 0.18)
            } else {
                lerp_rgb(base_rgb, dark_rgb, 0.22 * (1.0 - shimmer))
            };
            let argb = (alpha << 24) | cell_rgb;
            if out.len() < room {
                out.push(WorldQuad::new(
                    [[x0, y00, z0], [x0, y01, z1], [x1, y11, z1], [x1, y10, z0]],
                    argb,
                    WorldDepth::Tested,
                ));
            }
        }
    }

    // 2. Animated boiling bubbles & rising steam cubes when heated
    if st.heated || swirl > 0.2 {
        let bubble_rgb = lerp_rgb(base_rgb, 0xFFF5E0, 0.72);
        for i in 0..5 {
            let phase = (time_s * (1.4 + i as f64 * 0.23) + i as f64 * 1.37).fract();
            let a = i as f64 * 1.256 + time_s * (0.6 + swirl * 2.2);
            let rad = 0.08 + ((i * 37) % 10) as f64 * 0.017;
            let px = cx + a.cos() * rad;
            let pz = cz + a.sin() * rad;
            let s = 0.016 + 0.014 * (phase * std::f64::consts::PI).sin();
            let py = surface_y + 0.004 + phase * 0.025;
            push_box(
                out,
                room,
                cam,
                [px - s, py, pz - s],
                [px + s, py + s * 1.1, pz + s],
                0xE800_0000 | bubble_rgb,
            );
        }
        // Soft rising steam puffs above the pot mouth
        for i in 0..3 {
            let phase = (time_s * 0.55 + i as f64 * 0.33).fract();
            let a = i as f64 * 2.1 + time_s * 0.9;
            let px = cx + a.cos() * (0.06 + phase * 0.08);
            let pz = cz + a.sin() * (0.06 + phase * 0.08);
            let py = surface_y + 0.08 + phase * 0.42;
            let s = 0.032 + phase * 0.038;
            let sa = ((1.0 - phase) * 95.0).round().clamp(10.0, 95.0) as u32;
            push_box(
                out,
                room,
                cam,
                [px - s, py, pz - s],
                [px + s, py + s, pz + s],
                (sa << 24) | 0xF5F5F5,
            );
        }
    }

    // 3. Swirling floating simmering food chunks in the broth!
    let orbit_speed = 0.35 + swirl * 3.8 + if st.heated { 0.45 } else { 0.0 };
    for (idx, item_id) in st.items.iter().take(6).enumerate() {
        let ang = (idx as f64) * (std::f64::consts::TAU / (st.items.len().max(1) as f64))
            + time_s * orbit_speed;
        let rad = 0.13 + (idx % 2) as f64 * 0.045;
        let bob = (time_s * 3.0 + idx as f64 * 1.1).sin() * 0.012;
        let ix = cx + ang.cos() * rad;
        let iz = cz + ang.sin() * rad;
        let iy = surface_y - 0.008 + bob;
        let c = dishes::item_color(item_id);
        let sz = 0.046 * (1.0 - cook_frac * 0.25);
        push_box(
            out,
            room,
            cam,
            [ix - sz, iy - sz * 0.4, iz - sz],
            [ix + sz, iy + sz * 0.7, iz + sz],
            0xFF00_0000 | c,
        );
    }

    // 4. 3D Wooden Stirring Spoon leaning inside the pot (sweeps in circles when stirred!)
    let rest_ang = match st.facing {
        0 => 2.35,
        1 => 3.92,
        2 => 5.50,
        _ => 0.78,
    };
    let ang = if spoon_stir_radius > 0.005 {
        spoon_angle
    } else if swirl > 0.05 {
        rest_ang + time_s * swirl * 4.5
    } else {
        rest_ang
    };
    let reach = if spoon_stir_radius > 0.005 {
        spoon_stir_radius.clamp(0.04, 0.16)
    } else {
        0.09 + swirl * 0.05
    };
    let tip = [
        cx + ang.cos() * reach,
        by + 3.1 / 16.0,
        cz + ang.sin() * reach,
    ];
    // Handle leans outward toward the rim (22.5 deg at rest, steeper while stirring)
    let top_reach = reach + 0.15;
    let handle_top = [
        cx + ang.cos() * top_reach,
        by + 12.6 / 16.0,
        cz + ang.sin() * top_reach,
    ];
    // Wooden handle shaft (rich oak brown)
    push_rod(out, room, cam, tip, handle_top, 0.026, 0.026, 0xFF9E7043);
    // Wider wooden spoon bowl submerged at the bottom tip
    push_box(
        out,
        room,
        cam,
        [tip[0] - 0.05, tip[1] - 0.015, tip[2] - 0.05],
        [tip[0] + 0.05, tip[1] + 0.035, tip[2] + 0.05],
        0xFF8A5E35,
    );
}

/// Render Cutting Board cut guide lines, chopping knife blade, and layered sandwich slices!
fn draw_board(
    out: &mut Vec<WorldQuad>,
    room: usize,
    cam: [f64; 3],
    st: &StationSync,
    time_s: f64,
    chop_anim: f64,
) {
    let bx = st.x as f64;
    let by = st.y as f64;
    let bz = st.z as f64;
    let board_top = by + 1.15 / 16.0;

    // 1. Cut guide lines across a cuttable item on the board
    if st.chop_total > 0 {
        let total = st.chop_total as usize;
        for i in 0..total {
            let frac = 0.28 + 0.44 * (i as f64 / (total.saturating_sub(1).max(1) as f64));
            let done = (i as u8) < st.chop_done;
            let pulse = 0.5 + 0.5 * (time_s * 6.0).sin();
            let col = if done {
                0xCC64E064 // cut completed: soft green
            } else if i as u8 == st.chop_done {
                let b = (210.0 + 45.0 * pulse) as u32;
                0xEE00_0000 | (b << 16) | (b << 8) | 0xFF // next cut line: bright glowing cream-white
            } else {
                0x99FFF0D0
            };
            let z_line = bz + frac;
            push_box(
                out,
                room,
                cam,
                [bx + 0.24, board_top + 0.028, z_line - 0.009],
                [bx + 0.76, board_top + 0.042, z_line + 0.009],
                col,
            );
        }

        // Animated steel chopping knife sweeping down on click!
        if chop_anim > 0.01 {
            let swing = (chop_anim * std::f64::consts::PI).sin();
            let ky = board_top + 0.05 + (1.0 - swing) * 0.28;
            let idx = (st.chop_done.saturating_sub(1) as usize).min(total.saturating_sub(1));
            let kz = bz + 0.28 + 0.44 * (idx as f64 / (total.saturating_sub(1).max(1) as f64));
            // Steel blade
            push_box(
                out,
                room,
                cam,
                [bx + 0.22, ky, kz - 0.012],
                [bx + 0.68, ky + 0.09, kz + 0.012],
                0xFFD8E0E8,
            );
            // Wooden knife handle
            push_box(
                out,
                room,
                cam,
                [bx + 0.68, ky + 0.03, kz - 0.022],
                [bx + 0.90, ky + 0.095, kz + 0.022],
                0xFF6B4226,
            );
        }
    }

    // 2. Layered sandwich / dish visualization (stacked appetizing colored food slices!)
    if st.items.len() >= 2 && st.chop_total == 0 {
        for (i, item_id) in st.items.iter().enumerate() {
            let rgb = dishes::item_color(item_id);
            let y0 = board_top + 0.01 + i as f64 * 0.048;
            let shrink = (i as f64 * 0.014).min(0.08);
            let r = 0.22 - shrink;
            push_box(
                out,
                room,
                cam,
                [bx + 0.5 - r, y0, bz + 0.5 - r],
                [bx + 0.5 + r, y0 + 0.042, bz + 0.5 + r],
                0xFF00_0000 | rgb,
            );
        }
    }
}

/// Render Skillet / Stove sizzling oil pops, browning indicator, and flip arc!
fn draw_skillet(
    out: &mut Vec<WorldQuad>,
    room: usize,
    cam: [f64; 3],
    st: &StationSync,
    time_s: f64,
    flip_anim: f64,
) {
    if st.items.is_empty() {
        return;
    }
    let bx = st.x as f64;
    let by = st.y as f64;
    let bz = st.z as f64;
    let base_y = if st.kind == KIND_STOVE { by + 1.02 } else { by + 0.14 };
    let flip_lift = if flip_anim > 0.01 {
        (flip_anim * std::f64::consts::PI).sin() * 0.26
    } else {
        0.0
    };
    let done = ((st.fry_down as f64 + st.fry_up as f64) / 2000.0).clamp(0.0, 1.0);
    let raw_rgb = dishes::item_color(&st.items[0]);
    let cooked_rgb = lerp_rgb(raw_rgb, 0x7A411E, done * 0.78);

    // Sizzling food slab on pan (visibly browns as doneness rises + hops on flip!)
    push_box(
        out,
        room,
        cam,
        [bx + 0.30, base_y + flip_lift, bz + 0.30],
        [bx + 0.70, base_y + 0.07 + flip_lift, bz + 0.70],
        0xFF00_0000 | cooked_rgb,
    );

    // Sizzling golden oil pops & steam when heated!
    if st.heated {
        for i in 0..4 {
            let phase = (time_s * (2.6 + i as f64 * 0.35) + i as f64 * 0.91).fract();
            let ang = i as f64 * 1.57 + time_s * 1.8;
            let rad = 0.22 + phase * 0.08;
            let px = bx + 0.5 + ang.cos() * rad;
            let pz = bz + 0.5 + ang.sin() * rad;
            let py = base_y + 0.02 + (phase * std::f64::consts::PI).sin() * 0.12;
            push_box(
                out,
                room,
                cam,
                [px - 0.015, py, pz - 0.015],
                [px + 0.015, py + 0.03, pz + 0.015],
                0xE8FFE088,
            );
        }
    }
}

pub(crate) fn draw_stations(
    draw: &mut dyn WorldDrawContext,
    camera: [f64; 3],
    stations: &[StationSync],
    time_s: f64,
    focused_pos: Option<[i32; 3]>,
    spoon_angle: f64,
    spoon_radius: f64,
    chop_anim: f64,
    flip_anim: f64,
) {
    if stations.is_empty() || !camera[0].is_finite() {
        return;
    }
    let usage = draw.usage();
    let room = usage.quad_capacity.saturating_sub(usage.quads) as usize;
    if room < 16 {
        return;
    }
    let mut out = Vec::with_capacity(room.min(2048));
    for st in stations {
        let dx = st.x as f64 + 0.5 - camera[0];
        let dy = st.y as f64 + 0.5 - camera[1];
        let dz = st.z as f64 + 0.5 - camera[2];
        if dx * dx + dy * dy + dz * dz > 48.0 * 48.0 {
            continue;
        }
        let is_focused = focused_pos == Some([st.x, st.y, st.z]);
        match st.kind {
            KIND_POT => draw_pot(
                &mut out,
                room,
                camera,
                st,
                time_s,
                if is_focused { spoon_angle } else { 0.0 },
                if is_focused { spoon_radius } else { 0.0 },
            ),
            KIND_BOARD => draw_board(
                &mut out,
                room,
                camera,
                st,
                time_s,
                if is_focused { chop_anim } else { 0.0 },
            ),
            KIND_SKILLET | KIND_STOVE => draw_skillet(
                &mut out,
                room,
                camera,
                st,
                time_s,
                if is_focused { flip_anim } else { 0.0 },
            ),
            _ => {}
        }
    }
    if !out.is_empty() {
        let _ = draw.quads(&out);
    }
}
