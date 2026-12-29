//! Exact `BoardBehavior.drawMarks` dashed white cut-line renderer (`Hooks::submit_custom_geometry`).
//! Draws ONE active dashed white line (`DASH=0.6px`, `DASH_GAP=0.45px`, `MARK_WIDTH=0.16px`,
//! `MARK_COLOR=0xA0FFFFFF`) across the cuttable item on the focused Cutting Board — snapping bright
//! when the player's knife is aligned over the mark!

use crate::net::{KIND_BOARD, StationSync};
use mod_api::{WorldDepth, WorldDrawContext, WorldQuad};

pub(crate) fn draw_stations(
    draw: &mut dyn WorldDrawContext,
    camera: [f64; 3],
    stations: &[StationSync],
    focused_pos: Option<[i32; 3]>,
    over_mark: bool,
) {
    let Some(fpos) = focused_pos else { return };
    if stations.is_empty() || !camera[0].is_finite() {
        return;
    }
    let Some(st) = stations
        .iter()
        .find(|s| [s.x, s.y, s.z] == fpos && s.kind == KIND_BOARD && s.chop_total > 0)
    else {
        return;
    };
    let next = st.chop_done as usize;
    if next >= st.chop_total as usize {
        return;
    }

    let usage = draw.usage();
    let room = usage.quad_capacity.saturating_sub(usage.quads) as usize;
    if room < 16 {
        return;
    }

    // Exact spot & lean from server (`BoardLogic.restart`)
    let spot = st
        .mark_spots
        .get(next)
        .map(|&v| v as f64 / 1000.0)
        .unwrap_or_else(|| (next as f64 + 1.0) / (st.chop_total as f64 + 1.0));
    let angle_rad = st
        .mark_angles
        .get(next)
        .map(|&v| (v as f64 / 10.0).to_radians())
        .unwrap_or(0.0);

    // Local coordinates in blocks relative to board center (0.5, 0.5), rotated by block facing.
    // Spots step left-to-right (`local_x`); dashed line runs front-to-back (~90 deg +/- 8 deg) ACROSS the food!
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

    let rot = match st.facing {
        1 => -std::f64::consts::FRAC_PI_2,
        2 => std::f64::consts::PI,
        3 => std::f64::consts::FRAC_PI_2,
        _ => 0.0,
    };
    let (cr, sr) = (rot.cos(), rot.sin());
    let to_world = |lx: f64, lz: f64| -> [f64; 3] {
        let wx = lx * cr + lz * sr;
        let wz = -lx * sr + lz * cr;
        // Drawn at y = 2.35/16 (cleanly ON TOP of the 3D food model on the board, never buried inside!)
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
