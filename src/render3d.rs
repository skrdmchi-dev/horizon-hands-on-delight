//! Exact 3D diegetic overlays (`Hooks::submit_custom_geometry`):
//! 1. `BoardBehavior.drawMarks`: ONE active dashed white cut line (`DASH=0.65px`, `GAP=0.42px`,
//!    `MARK_WIDTH=0.22px`) across the cuttable item on the focused Cutting Board.
//! 2. `SkilletBehavior.outlineHandle`: crisp white 3D outline around the skillet handle whenever
//!    the cursor hovers the handle OR food's bottom side is cooked and waiting to be tossed!

use crate::net::{KIND_BOARD, KIND_SKILLET, StationSync};
use mod_api::{WorldDepth, WorldDrawContext, WorldQuad};

fn rot_xz(facing: u8, lx: f64, lz: f64) -> (f64, f64) {
    let rot = match facing {
        1 => -std::f64::consts::FRAC_PI_2,
        2 => std::f64::consts::PI,
        3 => std::f64::consts::FRAC_PI_2,
        _ => 0.0,
    };
    let (cr, sr) = (rot.cos(), rot.sin());
    (lx * cr + lz * sr, -lx * sr + lz * cr)
}

fn push_edge(
    out: &mut Vec<WorldQuad>,
    a: [f64; 3],
    b: [f64; 3],
    hw: f64,
    col: u32,
) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    // Horizontal ribbon (visible from top-down camera)
    let len_xz = (dx * dx + dz * dz).sqrt();
    if len_xz > 1e-5 {
        let nx = -dz / len_xz * hw;
        let nz = dx / len_xz * hw;
        out.push(WorldQuad::new(
            [
                [a[0] - nx, a[1], a[2] - nz],
                [a[0] + nx, a[1], a[2] + nz],
                [b[0] + nx, b[1], b[2] + nz],
                [b[0] - nx, b[1], b[2] - nz],
            ],
            col,
            WorldDepth::Tested,
        ));
    } else if dy.abs() > 1e-5 {
        out.push(WorldQuad::new(
            [
                [a[0] - hw, a[1], a[2]],
                [a[0] + hw, a[1], a[2]],
                [b[0] + hw, b[1], b[2]],
                [b[0] - hw, b[1], b[2]],
            ],
            col,
            WorldDepth::Tested,
        ));
        out.push(WorldQuad::new(
            [
                [a[0], a[1], a[2] - hw],
                [a[0], a[1], a[2] + hw],
                [b[0], b[1], b[2] + hw],
                [b[0], b[1], b[2] - hw],
            ],
            col,
            WorldDepth::Tested,
        ));
    }
}

pub(crate) fn draw_stations(
    draw: &mut dyn WorldDrawContext,
    camera: [f64; 3],
    stations: &[StationSync],
    focused_pos: Option<[i32; 3]>,
    over_mark: bool,
    handle_hovered: bool,
) {
    let Some(fpos) = focused_pos else { return };
    if stations.is_empty() || !camera[0].is_finite() {
        return;
    }
    let Some(st) = stations.iter().find(|s| [s.x, s.y, s.z] == fpos) else {
        return;
    };

    let usage = draw.usage();
    let room = usage.quad_capacity.saturating_sub(usage.quads) as usize;
    if room < 16 {
        return;
    }

    // 1. Skillet Handle White Hover / Ready-to-Flip Outline (`SkilletBehavior.outlineHandle`)
    if st.kind == KIND_SKILLET {
        let is_egg = st.items.first().is_some_and(|id| id == "minecraft:egg");
        let waits_flip = !st.items.is_empty() && !st.fry_ready && !is_egg && st.fry_down >= 980;
        if !(handle_hovered || waits_flip) {
            return;
        }
        // `skillet.json` handle: from [7, 1, 15] to [9, 3, 27] (relative to block center [8, 0, 8]:
        // x in [-1..+1] px, y in [1..3] px, z in [+7..+19] px!)
        let x0 = -1.15 / 16.0;
        let x1 = 1.15 / 16.0;
        let y0 = 0.95 / 16.0;
        let y1 = 3.12 / 16.0;
        let z0 = 6.90 / 16.0;
        let z1 = 19.15 / 16.0;
        let pt = |lx: f64, ly: f64, lz: f64| -> [f64; 3] {
            let (wx, wz) = rot_xz(st.facing, lx, lz);
            [st.x as f64 + 0.5 + wx, st.y as f64 + ly, st.z as f64 + 0.5 + wz]
        };
        let col = if waits_flip { 0xFFFFFFFF } else { 0xD8FFFFFF };
        let hw = if waits_flip { 0.24 / 16.0 } else { 0.18 / 16.0 };
        let mut out = Vec::with_capacity(20);
        // Top face rectangle (brightly visible from top-down handle-side camera!)
        let t00 = pt(x0, y1, z0);
        let t10 = pt(x1, y1, z0);
        let t11 = pt(x1, y1, z1);
        let t01 = pt(x0, y1, z1);
        push_edge(&mut out, t00, t10, hw, col);
        push_edge(&mut out, t10, t11, hw, col);
        push_edge(&mut out, t11, t01, hw, col);
        push_edge(&mut out, t01, t00, hw, col);
        // Bottom face rectangle + front vertical corners
        let b00 = pt(x0, y0, z0);
        let b10 = pt(x1, y0, z0);
        let b11 = pt(x1, y0, z1);
        let b01 = pt(x0, y0, z1);
        push_edge(&mut out, b10, b11, hw * 0.8, col);
        push_edge(&mut out, b11, b01, hw * 0.8, col);
        push_edge(&mut out, b01, b00, hw * 0.8, col);
        push_edge(&mut out, b01, t01, hw * 0.8, col);
        push_edge(&mut out, b11, t11, hw * 0.8, col);
        if !out.is_empty() {
            let _ = draw.quads(&out);
        }
        return;
    }

    // 2. Cutting Board Active Dashed White Cut Line (`BoardBehavior.drawMarks`)
    if st.kind != KIND_BOARD || st.chop_total == 0 {
        return;
    }
    let next = st.chop_done as usize;
    if next >= st.chop_total as usize {
        return;
    }

    let spot = st
        .mark_spots
        .get(next)
        .map(|&v| v as f64 / 1000.0)
        .unwrap_or_else(|| (next as f64 + 1.0) / (st.chop_total as f64 + 1.0));
    let angle_rad = st
        .mark_angles
        .get(next)
        .map(|&v| (v as f64 / 10.0).to_radians())
        .unwrap_or(std::f64::consts::FRAC_PI_2);

    let item_size = 10.0 / 16.0;
    let local_x = (spot - 0.5) * item_size;
    let local_z = 0.0f64;
    let half_span = item_size * 0.44;
    let dash = 0.65 / 16.0;
    let gap = 0.42 / 16.0;
    let hw = (0.22 / 16.0) * if over_mark { 1.30 } else { 1.0 };

    let along_x = angle_rad.cos();
    let along_z = angle_rad.sin();
    let norm_x = -along_z;
    let norm_z = along_x;

    let to_world = |lx: f64, lz: f64| -> [f64; 3] {
        let (wx, wz) = rot_xz(st.facing, lx, lz);
        [st.x as f64 + 0.5 + wx, st.y as f64 + 2.35 / 16.0, st.z as f64 + 0.5 + wz]
    };

    let col = if over_mark { 0xFFFFFFFF } else { 0xD8FFFFFF };
    let mut out = Vec::with_capacity(16);
    let mut t = -half_span;
    while t < half_span && out.len() < room {
        let t1 = (t + dash).min(half_span);
        let ax = local_x + along_x * t;
        let az = local_z + along_z * t;
        let bx = local_x + along_x * t1;
        let bz = local_z + along_z * t1;
        out.push(WorldQuad::new(
            [
                to_world(ax - norm_x * hw, az - norm_z * hw),
                to_world(ax + norm_x * hw, az + norm_z * hw),
                to_world(bx + norm_x * hw, bz + norm_z * hw),
                to_world(bx - norm_x * hw, bz - norm_z * hw),
            ],
            col,
            WorldDepth::Tested,
        ));
        t += dash + gap;
    }
    if !out.is_empty() {
        let _ = draw.quads(&out);
    }
}
