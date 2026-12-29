//! Subtle 3D world overlays for Hands-On Delight (`Hooks::submit_custom_geometry`).
//! All real 3D geometry (sunken animated broth, Pocky's 3D ladle, 3D swirling food items,
//! 3D flat skillet items, 3D stacked sandwiches, and 3D chopping knife) is drawn natively via
//! `BlockEntityPart::block_entity_submit` — this file ONLY draws crisp thin glowing slice guide
//! lines across a cuttable item on the cutting board!

use crate::net::{KIND_BOARD, StationSync};
use mod_api::{WorldDepth, WorldDrawContext, WorldQuad};

pub(crate) fn draw_stations(
    draw: &mut dyn WorldDrawContext,
    camera: [f64; 3],
    stations: &[StationSync],
    time_s: f64,
) {
    if stations.is_empty() || !camera[0].is_finite() {
        return;
    }
    let usage = draw.usage();
    let room = usage.quad_capacity.saturating_sub(usage.quads) as usize;
    if room < 16 {
        return;
    }
    let mut out = Vec::with_capacity(room.min(128));
    for st in stations {
        if st.kind != KIND_BOARD || st.chop_total == 0 {
            continue;
        }
        let dx = st.x as f64 + 0.5 - camera[0];
        let dy = st.y as f64 + 0.5 - camera[1];
        let dz = st.z as f64 + 0.5 - camera[2];
        if dx * dx + dy * dy + dz * dz > 24.0 * 24.0 {
            continue;
        }
        let bx = st.x as f64;
        let by = st.y as f64 + 1.85 / 16.0;
        let bz = st.z as f64;
        let total = st.chop_total as usize;
        for i in 0..total {
            if out.len() >= room {
                break;
            }
            let frac = 0.28 + 0.44 * (i as f64 / (total.saturating_sub(1).max(1) as f64));
            let done = (i as u8) < st.chop_done;
            let pulse = 0.5 + 0.5 * (time_s * 6.0).sin();
            let col = if done {
                0x8864E064
            } else if i as u8 == st.chop_done {
                let a = (175.0 + 70.0 * pulse) as u32;
                (a << 24) | 0xFFF3C8
            } else {
                0x66FFF0D0
            };
            let z_line = bz + frac;
            let hw = 0.0055;
            out.push(WorldQuad::new(
                [
                    [bx + 0.26, by, z_line - hw],
                    [bx + 0.26, by, z_line + hw],
                    [bx + 0.74, by, z_line + hw],
                    [bx + 0.74, by, z_line - hw],
                ],
                col,
                WorldDepth::Tested,
            ));
        }
    }
    if !out.is_empty() {
        let _ = draw.quads(&out);
    }
}
