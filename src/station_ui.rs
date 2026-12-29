//! 1:1 Client-side Diegetic Station Controller & UI for Hands-On Delight (MIT, Copyright 2026 Pocky).
//! Exact implementation of:
//! - 3D cursor ray-plane intersection (`cursor_on_plane`) onto pot broth / cutting board / skillet
//! - Real carried-item cursor system (pick up from bottom bar onto cursor, drop onto station, Shift-click quick-place)
//! - Exact `PotBehavior.moveSpoon`: hold-and-drag OR quick-click (<0.3s) to grip wooden ladle,
//!   smooth `(tipX, tipZ)` tracking inside `SPOON_REACH = 2.3px`, sends `OP_STIR` ONLY on actual
//!   hand motion (`SEND_INTERVAL = 0.12s`, `SEND_TRAVEL = 0.2px`), ZERO auto-stir!
//! - Exact `PotBehavior` diegetic cooking badge above pot (3 live `StirSkill` stars + dish icon + progress bar)
//! - Exact `BoardBehavior` live 3D knife following cursor & snapping (`SNAP = 1.4px`) onto dashed cut mark;
//!   STRICT real tool requirement (held on cursor = opaque, offered from inventory = translucent `0x8CFFFFFF`,
//!   missing tool = NO cutting, clicking takes item back; off-mark click knocks without cutting!)
//! - Exact `SkilletBehavior` handle flick/click toss -> real 3D airborne 180° flip arc + searing tint!

use crate::dishes::{self, CUT_RECIPES, DISHES, FRY_RECIPES, POT_RECIPES};
use crate::net::{
    KIND_BOARD, KIND_POT, KIND_SKILLET, KIND_STOVE, OP_ADD_INV_SLOT, OP_ASSEMBLE, OP_CARVE_TOOL,
    OP_CHOP, OP_CLOSE, OP_FILL_RECIPE, OP_POP_LAST, OP_SCOOP_MEAL, OP_STIR, OP_TOSS_OR_TAKE,
    StationAction, StationSync,
};
use crate::render3d;
use mod_api::{
    ClientHost, DrawContext, Identifier, ItemStack, ScreenView, Text, ToServer, WorldDrawContext,
};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

pub(crate) const SCREEN_ID: &str = "handson_delight";

/// Pocky's exact `RecipeBook.java` & `PotBehavior.java` constants
const INK: u32 = 0xFF4A3418;
const FADED_ICON: u32 = 0xFFB6A793;
const WELL_READY: u32 = 0x55E0A83C;
const WELL_PICKED: u32 = 0xFF8A5A2B;
const WELL_HOVER: u32 = 0x35D4BA8A;
const STAR_OPEN: u32 = 0xFFD08A1E;
const STAR_SHUT: u32 = 0x555A3C18;
const SLOT_BG: u32 = 0x8C1E140C;
const PLATE_COLOR: u32 = 0x8C1E140C;
const DIAL_COLOR: u32 = 0xFFFFCB6B;
const TRACK_COLOR: u32 = 0x50FFF2DC;

/// Exact `PotBehavior.java` stirring constants
const SPOON_REACH: f32 = 2.3; // pixels from pot center
const SPOON_CLICK: f32 = 0.30; // seconds (<0.3s click toggles held_by_click)
const SPOON_HOME_EASE: f32 = 0.60;
const SPOON_HOME_RATE: f32 = 1.8;
const SPOON_HOME_GRIP: f32 = 2.0;
const SEND_INTERVAL: f32 = 0.12;
const SEND_TRAVEL: f32 = 0.20;
const SWIRL_HALF_LIFE: f32 = 0.90;
const SWIRL_SPEED: f32 = 1.5;
const CALM_DRIFT: f32 = 0.05;

/// Exact `BoardBehavior.java` cutting constants
const BOARD_ITEM_SIZE: f32 = 10.0;
const BOARD_SNAP: f32 = 2.0; // pixels snap distance to active dashed mark
const BOARD_REACH: f32 = 4.2;

/// Exact `SkilletBehavior.java` toss constants
const SKILLET_CLICK: f32 = 0.35;
const SKILLET_FLICK: f32 = 85.0; // GUI pixels/s upward pull triggers immediate toss

static SEND_ACTION: OnceLock<ToServer<StationAction>> = OnceLock::new();

pub(crate) fn set_sender(tx: ToServer<StationAction>) {
    let _ = SEND_ACTION.set(tx);
}

#[derive(Clone)]
pub(crate) struct PotRenderSnap {
    pub items: Vec<String>,
    pub meal_count: u8,
    pub cook_time: u16,
    pub cook_total: u16,
    pub heated: bool,
    pub broth_rgb: i32,
    pub tip_x: f32,
    pub tip_z: f32,
    pub grip: f32,
    pub swirl: f32,
    pub turned: f32,
}

#[derive(Clone)]
pub(crate) struct BoardKnifeSnap {
    pub visible: bool,
    pub offered: bool,
    pub tool_id: String,
    pub knife_x: f32,
    pub knife_z: f32,
    pub knife_angle_deg: f32,
    pub chop_age: f32,
}

#[derive(Clone)]
pub(crate) struct SkilletRenderSnap {
    pub item_id: Option<String>,
    pub fry_up: f32,
    pub fry_ready: bool,
    pub toss_age: f32,
    pub toss_strength: f32,
    pub count: u8,
    pub heated: bool,
}

#[derive(Clone)]
pub(crate) struct StoveRenderSnap {
    pub items: [Option<String>; 6],
    pub up: [f32; 6],
    pub ready: [bool; 6],
    pub flip_age: [f32; 6],
}

#[derive(Clone)]
struct InvEntry {
    slot: u32,
    id: String,
    stack: ItemStack,
}

#[derive(Clone)]
struct RewardAnim {
    item_id: String,
    count: u8,
    age: f32,
    duration: f32,
}

#[derive(Clone)]
struct BookRecipe {
    result_id: String,
    label: String,
    ingredients: Vec<String>,
    container: String,
}

struct ClientState {
    stations: HashMap<[i32; 3], StationSync>,
    focused: Option<[i32; 3]>,
    pending_open: Option<[i32; 3]>,
    cam_blend: f32,
    start_cam_pos: Option<[f64; 3]>,
    start_cam_yaw: f32,
    start_cam_pitch: f32,
    /// Last computed active camera pose & FOV for exact 3D mouse ray-plane unprojection!
    cur_cam_pos: [f64; 3],
    cur_cam_yaw: f32,
    cur_cam_pitch: f32,
    cur_cam_fov: f32,
    /// Recipe book state
    book_tab: u8,
    book_page: usize,
    book_selected: usize,
    /// Real carried item on cursor (picked up from bottom ingredient bar!)
    carried_slot: Option<u32>,
    /// Exact `PotBehavior` ladle state (ZERO auto-stir!)
    stroking: bool,
    held_by_click: bool,
    stroke_start: f32,
    tip_x: f32,
    tip_z: f32,
    grip: f32,
    homing: f32,
    swirl: f32,
    swirl_sign: f32,
    turned: f32,
    send_clock: f32,
    send_travel: f32,
    /// Exact `BoardBehavior` live cursor-following knife state
    knife_x: f32,
    knife_z: f32,
    knife_angle_deg: f32,
    knife_visible: bool,
    knife_offered: bool,
    knife_tool_id: String,
    knife_over_mark: bool,
    chop_age: f32, // < 0.0 when idle, 0.0..0.19 during chop stroke
    /// Exact `SkilletBehavior` handle drag/flick & flip arc state
    skillet_pressing: bool,
    skillet_press_at: f32,
    skillet_last_y: f32,
    skillet_last_move: f32,
    skillet_tossed_press: bool,
    toss_age: f32, // < 0.0 when idle
    toss_strength: f32,
    last_toss_seq: u16,
    local_toss_at: f32,
    /// Exact `StoveBehavior` per-spot flip animation state (6 cast-iron grill spots)
    stove_flip_age: [f32; 6],
    last_stove_toss_seq: [u16; 6],
    local_stove_flip_at: [f32; 6],
    /// Exact Diegesis `+N` fly-to-inventory arrival animations
    rewards: Vec<RewardAnim>,
    last_reward_seq: u16,
    /// Frame timing
    started_at: Instant,
    last_frame: Instant,
    /// Filtered usable inventory bar
    bar_items: Vec<InvEntry>,
    last_size: [f32; 2],
    mouse: [f32; 2],
    outgoing: Vec<StationAction>,
    close_requested: bool,
    open_grace: u8,
}

impl Default for ClientState {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            stations: HashMap::new(),
            focused: None,
            pending_open: None,
            cam_blend: 0.0,
            start_cam_pos: None,
            start_cam_yaw: 0.0,
            start_cam_pitch: 0.0,
            cur_cam_pos: [0.0; 3],
            cur_cam_yaw: 0.0,
            cur_cam_pitch: 45.0,
            cur_cam_fov: 32.0,
            book_tab: 0,
            book_page: 0,
            book_selected: 0,
            carried_slot: None,
            stroking: false,
            held_by_click: false,
            stroke_start: 0.0,
            tip_x: 0.0,
            tip_z: 0.0,
            grip: 0.0,
            homing: 0.0,
            swirl: 0.0,
            swirl_sign: 1.0,
            turned: 0.0,
            send_clock: 0.0,
            send_travel: 0.0,
            knife_x: 0.0,
            knife_z: -5.0,
            knife_angle_deg: 0.0,
            knife_visible: false,
            knife_offered: false,
            knife_tool_id: String::new(),
            knife_over_mark: false,
            chop_age: -1.0,
            skillet_pressing: false,
            skillet_press_at: 0.0,
            skillet_last_y: 0.0,
            skillet_last_move: 0.0,
            skillet_tossed_press: false,
            toss_age: -1.0,
            toss_strength: 0.4,
            last_toss_seq: 0,
            local_toss_at: -10.0,
            stove_flip_age: [-1.0; 6],
            last_stove_toss_seq: [0; 6],
            local_stove_flip_at: [-10.0; 6],
            rewards: Vec::new(),
            last_reward_seq: 0,
            started_at: now,
            last_frame: now,
            bar_items: Vec::new(),
            last_size: [640.0, 360.0],
            mouse: [0.0, 0.0],
            outgoing: Vec::new(),
            close_requested: false,
            open_grace: 0,
        }
    }
}

static STATE: LazyLock<Mutex<ClientState>> = LazyLock::new(Default::default);

fn state() -> MutexGuard<'static, ClientState> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn pot_render_snapshot(pos: [i32; 3]) -> Option<PotRenderSnap> {
    let s = state();
    let st = s.stations.get(&pos)?;
    if st.kind != KIND_POT {
        return None;
    }
    let focused = s.focused == Some(pos);
    let (tip_x, tip_z, grip, swirl, turned) = if focused {
        (s.tip_x, s.tip_z, s.grip, s.swirl, s.turned)
    } else if st.stirred {
        // Remote player stirring this pot: follow synced server ladle position!
        (
            (st.spoon_x as f32 / 1000.0) * SPOON_REACH,
            (st.spoon_z as f32 / 1000.0) * SPOON_REACH,
            1.0,
            0.35,
            s.turned,
        )
    } else {
        (0.0, 0.0, 0.0, 0.0, 0.0)
    };
    Some(PotRenderSnap {
        items: st.items.clone(),
        meal_count: st.meal_count,
        cook_time: st.cook_time,
        cook_total: st.cook_total,
        heated: st.heated,
        broth_rgb: st.broth_rgb,
        tip_x,
        tip_z,
        grip,
        swirl,
        turned,
    })
}

pub(crate) fn board_knife_snapshot(pos: [i32; 3]) -> Option<BoardKnifeSnap> {
    let s = state();
    if s.focused != Some(pos) {
        return None;
    }
    Some(BoardKnifeSnap {
        visible: s.knife_visible || s.chop_age >= 0.0,
        offered: s.knife_offered && s.chop_age < 0.0,
        tool_id: s.knife_tool_id.clone(),
        knife_x: s.knife_x,
        knife_z: s.knife_z,
        knife_angle_deg: s.knife_angle_deg,
        chop_age: s.chop_age,
    })
}

pub(crate) fn skillet_render_snapshot(pos: [i32; 3]) -> Option<SkilletRenderSnap> {
    let s = state();
    let st = s.stations.get(&pos)?;
    if st.kind != KIND_SKILLET {
        return None;
    }
    let focused = s.focused == Some(pos);
    Some(SkilletRenderSnap {
        item_id: st.items.first().cloned(),
        fry_up: st.fry_up as f32 / 1000.0,
        fry_ready: st.fry_ready,
        toss_age: if focused { s.toss_age } else { -1.0 },
        toss_strength: s.toss_strength,
        count: st.skillet_count,
        heated: st.heated,
    })
}

pub(crate) fn stove_render_snapshot(pos: [i32; 3]) -> Option<StoveRenderSnap> {
    let s = state();
    let st = s.stations.get(&pos)?;
    if st.kind != KIND_STOVE {
        return None;
    }
    let focused = s.focused == Some(pos);
    let mut items: [Option<String>; 6] = Default::default();
    let mut up = [0.0f32; 6];
    let mut ready = [false; 6];
    for i in 0..6 {
        items[i] = st.items.get(i).filter(|id| !id.is_empty()).cloned();
        up[i] = st.stove_up.get(i).copied().unwrap_or(0) as f32 / 255.0;
        ready[i] = (st.stove_ready & (1 << i)) != 0;
    }
    Some(StoveRenderSnap {
        items,
        up,
        ready,
        flip_age: if focused { s.stove_flip_age } else { [-1.0; 6] },
    })
}

pub(crate) fn on_sync(mut sync: StationSync) {
    let mut s = state();
    let pos = [sync.x, sync.y, sync.z];
    let open = sync.open_focus;
    let kind = sync.kind;
    if !open && sync.bar_slots.is_empty() && s.focused == Some(pos) {
        if let Some(prev) = s.stations.get(&pos) {
            sync.bar_slots = prev.bar_slots.clone();
            sync.bar_items = prev.bar_items.clone();
            sync.bar_counts = prev.bar_counts.clone();
        }
    }
    let clock = s.started_at.elapsed().as_secs_f32();
    if s.focused == Some(pos) && !open && kind == KIND_SKILLET && sync.toss_seq != s.last_toss_seq {
        s.last_toss_seq = sync.toss_seq;
        // Exact `SkilletBehavior`: never replay our own local toss when the server echo arrives!
        if s.toss_age < 0.0 && clock - s.local_toss_at >= 0.65 {
            s.toss_age = 0.0;
            s.toss_strength = 0.4;
        }
    }
    if s.focused == Some(pos) && !open && kind == KIND_STOVE {
        for i in 0..6 {
            let seq = sync.stove_toss_seq.get(i).copied().unwrap_or(0);
            if seq != s.last_stove_toss_seq[i] {
                s.last_stove_toss_seq[i] = seq;
                // Exact `StoveBehavior`: never replay our own local flip on server echo!
                if s.stove_flip_age[i] < 0.0 && clock - s.local_stove_flip_at[i] >= 0.65 {
                    s.stove_flip_age[i] = 0.0;
                }
            }
        }
    }
    if s.focused == Some(pos) && !open && sync.reward_seq != s.last_reward_seq {
        s.last_reward_seq = sync.reward_seq;
        if !sync.reward_id.is_empty() && sync.reward_count > 0 {
            s.rewards.push(RewardAnim {
                item_id: sync.reward_id.clone(),
                count: sync.reward_count,
                age: 0.0,
                duration: 1.35,
            });
            if s.rewards.len() > 6 {
                s.rewards.remove(0);
            }
        }
    }
    let open_reward_seq = sync.reward_seq;
    let open_toss_seq = sync.toss_seq;
    let mut open_stove_seq = [0u16; 6];
    for i in 0..6 {
        open_stove_seq[i] = sync.stove_toss_seq.get(i).copied().unwrap_or(0);
    }
    s.stations.insert(pos, sync);
    if open {
        s.pending_open = Some(pos);
        s.carried_slot = None;
        s.stroking = false;
        s.held_by_click = false;
        s.tip_x = 0.0;
        s.tip_z = 0.0;
        s.grip = 0.0;
        s.swirl = 0.0;
        s.chop_age = -1.0;
        s.toss_age = -1.0;
        s.last_toss_seq = open_toss_seq;
        s.local_toss_at = -10.0;
        s.stove_flip_age = [-1.0; 6];
        s.last_stove_toss_seq = open_stove_seq;
        s.local_stove_flip_at = [-10.0; 6];
        s.rewards.clear();
        s.last_reward_seq = open_reward_seq;
        s.book_tab = match kind {
            KIND_POT => 0,
            KIND_BOARD => 1,
            KIND_SKILLET | KIND_STOVE => 3,
            _ => 0,
        };
        s.book_page = 0;
        s.book_selected = 0;
    }
}

pub(crate) fn active(h: &dyn ClientHost) -> bool {
    h.mod_screen() == Some(SCREEN_ID) && state().focused.is_some()
}

pub(crate) fn closing() {
    let mut s = state();
    s.carried_slot = None;
    s.stroking = false;
    s.held_by_click = false;
    s.knife_visible = false;
    s.chop_age = -1.0;
    s.skillet_pressing = false;
    s.start_cam_pos = None;
    s.cam_blend = 0.0;
    if let Some(pos) = s.focused.take()
        && let Some(kind) = s.stations.get(&pos).map(|st| st.kind)
    {
        s.outgoing.push(StationAction {
            kind,
            x: pos[0],
            y: pos[1],
            z: pos[2],
            op: OP_CLOSE,
            arg: 0,
            x_norm: 0,
            z_norm: 0,
            client_ticks: 0.0,
            recipe_id: String::new(),
        });
    }
}

fn push_action(
    s: &mut ClientState,
    kind: u8,
    pos: [i32; 3],
    op: u8,
    arg: u16,
    x_norm: i16,
    z_norm: i16,
    client_ticks: f32,
    recipe_id: String,
) {
    s.outgoing.push(StationAction {
        kind,
        x: pos[0],
        y: pos[1],
        z: pos[2],
        op,
        arg,
        x_norm,
        z_norm,
        client_ticks,
        recipe_id,
    });
}

/// Unproject screen mouse `(mx, my)` from the active perspective camera onto horizontal plane `y = plane_y`,
/// returning station-local pixel offsets `(local_x_px, local_z_px)` in `[-8..8]` around block center!
fn cursor_on_station_plane(
    s: &ClientState,
    st: &StationSync,
    plane_y: f64,
) -> Option<[f32; 2]> {
    let [w, h] = s.last_size;
    if w <= 1.0 || h <= 1.0 {
        return None;
    }
    let aspect = (w / h) as f64;
    let half_tan = ((s.cur_cam_fov as f64) * 0.5).to_radians().tan();
    let ndc_x = (2.0 * (s.mouse[0] as f64) / (w as f64)) - 1.0;
    let ndc_y = 1.0 - (2.0 * (s.mouse[1] as f64) / (h as f64));

    // Minecraft yaw/pitch camera basis:
    // yaw=0 looks +Z, yaw=90 looks -X, yaw=180 looks -Z, yaw=-90 looks +X
    let yaw = (s.cur_cam_yaw as f64).to_radians();
    let pitch = (s.cur_cam_pitch as f64).to_radians();
    let fwd = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
    // Screen right = normalize(fwd x world_up)
    let right_raw = [-fwd[2], 0.0, fwd[0]];
    let rl = (right_raw[0] * right_raw[0] + right_raw[2] * right_raw[2]).sqrt().max(1e-6);
    let right = [right_raw[0] / rl, 0.0, right_raw[2] / rl];
    // Screen up = right x fwd
    let up = [
        right[1] * fwd[2] - right[2] * fwd[1],
        right[2] * fwd[0] - right[0] * fwd[2],
        right[0] * fwd[1] - right[1] * fwd[0],
    ];

    let dx = fwd[0] + right[0] * (ndc_x * aspect * half_tan) + up[0] * (ndc_y * half_tan);
    let dy = fwd[1] + right[1] * (ndc_x * aspect * half_tan) + up[1] * (ndc_y * half_tan);
    let dz = fwd[2] + right[2] * (ndc_x * aspect * half_tan) + up[2] * (ndc_y * half_tan);

    if dy.abs() < 1e-5 {
        return None;
    }
    let t = (plane_y - s.cur_cam_pos[1]) / dy;
    if t <= 0.0 || t > 16.0 {
        return None;
    }
    let wx = s.cur_cam_pos[0] + dx * t - (st.x as f64 + 0.5);
    let wz = s.cur_cam_pos[2] + dz * t - (st.z as f64 + 0.5);

    // Inverse rotate by block facing so local coordinates are always in pot/board frame!
    let rot = match st.facing {
        1 => std::f64::consts::FRAC_PI_2,
        2 => std::f64::consts::PI,
        3 => -std::f64::consts::FRAC_PI_2,
        _ => 0.0,
    };
    let (cr, sr) = (rot.cos(), rot.sin());
    let lx = (wx * cr + wz * sr) * 16.0;
    let lz = (-wx * sr + wz * cr) * 16.0;
    Some([lx as f32, lz as f32])
}

/// Update continuous physics each frame: exact `PotBehavior.moveSpoon`, `BoardBehavior` live knife aim,
/// and `SkilletBehavior` toss flight arc!
fn step_frame_physics(s: &mut ClientState) {
    let now = Instant::now();
    let dt = now.duration_since(s.last_frame).as_secs_f32().clamp(0.0, 0.05);
    s.last_frame = now;
    if dt <= 0.0 {
        return;
    }
    let clock = s.started_at.elapsed().as_secs_f32();
    let Some(pos) = s.focused else { return };
    let Some(st) = s.stations.get(&pos).cloned() else { return };

    // 1. Cooking Pot: exact `PotBehavior.moveSpoon` + `drift` (ZERO auto-stir!)
    if st.kind == KIND_POT {
        let hand = s.stroking || s.held_by_click;
        let mut want_x = 0.0f32;
        let mut want_z = 0.0f32;
        if hand {
            let fill_pct = if st.meal_count > 0 {
                (74.0 + (st.meal_count.min(5) as f32) * 5.0).min(100.0) / 100.0
            } else {
                (58.0 + (st.items.len().min(6) as f32) * 6.0).min(94.0) / 100.0
            };
            let surface_y = st.y as f64 + (2.0 + 6.5 * fill_pct) as f64 / 16.0;
            if let Some([lx, lz]) = cursor_on_station_plane(s, &st, surface_y) {
                let dist = lx.hypot(lz);
                let scale = if dist > SPOON_REACH { SPOON_REACH / dist } else { 1.0 };
                want_x = lx * scale;
                want_z = lz * scale;
            } else {
                want_x = s.tip_x;
                want_z = s.tip_z;
            }
        }
        let going_home = !hand;
        s.homing = if going_home {
            (s.homing + dt / SPOON_HOME_EASE).min(1.0)
        } else {
            0.0
        };
        let grip_rate = if going_home { SPOON_HOME_GRIP * s.homing } else { 7.0 };
        let grip_target = if going_home { 0.0 } else { 1.0 };
        s.grip += (grip_target - s.grip) * (dt * grip_rate).min(1.0);

        let follow_rate = if hand {
            18.0
        } else {
            SPOON_HOME_RATE * s.homing
        };
        let follow = 1.0 - (-dt * follow_rate).exp();
        let step_x = (want_x - s.tip_x) * follow;
        let step_z = (want_z - s.tip_z) * follow;
        let across = s.tip_x * step_z - s.tip_z * step_x;
        s.tip_x += step_x;
        s.tip_z += step_z;
        let moved = step_x.hypot(step_z);

        let in_soup = s.grip > 0.5;
        if in_soup && hand {
            if moved > 0.02 && across.abs() > 1e-3 {
                s.swirl_sign += (across.signum() - s.swirl_sign) * (dt * 1.5).min(1.0);
            }
            let wanted = (moved / dt / 7.0).min(1.0);
            if wanted > s.swirl {
                s.swirl += (wanted - s.swirl) * (dt * 2.5).min(1.0);
            }
            s.send_clock -= dt;
            s.send_travel += moved;
            if s.send_clock <= 0.0 && s.send_travel >= SEND_TRAVEL {
                s.send_clock = SEND_INTERVAL;
                s.send_travel = 0.0;
                let xn = ((s.tip_x / SPOON_REACH) * 1000.0).round().clamp(-1000.0, 1000.0) as i16;
                let zn = ((s.tip_z / SPOON_REACH) * 1000.0).round().clamp(-1000.0, 1000.0) as i16;
                push_action(s, KIND_POT, pos, OP_STIR, 0, xn, zn, clock * 20.0, String::new());
            }
        }
        s.swirl *= 0.5f32.powf(dt / SWIRL_HALF_LIFE);
        let current = (CALM_DRIFT + s.swirl * SWIRL_SPEED) * s.swirl_sign;
        s.turned += dt * current;
    }

    // 2. Cutting Board: exact `BoardBehavior` live 3D knife hover & snap to active dashed mark!
    if st.kind == KIND_BOARD {
        if s.chop_age >= 0.0 {
            s.chop_age += dt;
            if s.chop_age >= 0.19 {
                s.chop_age = -1.0;
            }
        }
        // Determine whether player has a matching cutting tool (either carried on cursor OR in inventory!)
        let mut active_tool: Option<(String, bool)> = None; // (id, is_offered_from_inv)
        if st.chop_total > 0 && !st.needed_tool.is_empty() {
            if let Some(cslot) = s.carried_slot {
                if let Some(ent) = s.bar_items.iter().find(|e| e.slot == cslot)
                    && dishes::is_tool_for(&ent.id, &st.needed_tool)
                {
                    active_tool = Some((ent.id.clone(), false));
                }
            } else if let Some(ent) = s.bar_items.iter().find(|e| dishes::is_tool_for(&e.id, &st.needed_tool)) {
                active_tool = Some((ent.id.clone(), true));
            }
        }
        s.knife_over_mark = false;
        if let Some((tid, offered)) = active_tool {
            let plane_y = st.y as f64 + 2.35 / 16.0;
            if let Some([lx, lz]) = cursor_on_station_plane(s, &st, plane_y)
                && lx.abs() < BOARD_ITEM_SIZE * 0.5 + 1.8
                && lz.abs() < BOARD_ITEM_SIZE * 0.5 + 1.8
            {
                let mut wx = lx.clamp(-BOARD_REACH, BOARD_REACH);
                let mut wz = lz.clamp(-BOARD_REACH, BOARD_REACH);
                let next = st.chop_done as usize;
                let spot = st
                    .mark_spots
                    .get(next)
                    .map(|&v| v as f32 / 1000.0)
                    .unwrap_or_else(|| (next as f32 + 1.0) / (st.chop_total as f32 + 1.0));
                let ang_deg = st.mark_angles.get(next).map(|&v| v as f32 / 10.0).unwrap_or(90.0);
                let ang = ang_deg.to_radians();
                let mark_x = (spot - 0.5) * BOARD_ITEM_SIZE;
                let mark_z = 0.0f32;
                let norm_x = -ang.sin();
                let norm_z = ang.cos();
                let dist = (wx - mark_x) * norm_x + (wz - mark_z) * norm_z;
                if dist.abs() < BOARD_SNAP {
                    s.knife_over_mark = true;
                    wx -= norm_x * dist;
                    wz -= norm_z * dist;
                }
                let follow = 1.0 - (-dt * 22.0).exp();
                s.knife_x += (wx - s.knife_x) * follow;
                s.knife_z += (wz - s.knife_z) * follow;
                s.knife_angle_deg = ang_deg;
                s.knife_visible = true;
                s.knife_offered = offered;
                s.knife_tool_id = tid;
            } else {
                s.knife_visible = false;
            }
        } else {
            s.knife_visible = false;
        }
    }

    // 3. Skillet & Stove airborne flip arc progression
    if s.toss_age >= 0.0 {
        s.toss_age += dt;
        let flight = 0.32 + 0.12 * s.toss_strength;
        if s.toss_age >= flight {
            s.toss_age = -1.0;
        }
    }
    for age in &mut s.stove_flip_age {
        if *age >= 0.0 {
            *age += dt;
            if *age >= 0.30 {
                *age = -1.0;
            }
        }
    }
    for r in &mut s.rewards {
        r.age += dt;
    }
    s.rewards.retain(|r| r.age < r.duration);
}

pub(crate) fn client_tick(h: &mut dyn ClientHost) {
    if h.local_player().is_none() {
        let mut s = state();
        s.focused = None;
        s.pending_open = None;
        s.stations.clear();
        s.outgoing.clear();
        s.carried_slot = None;
        s.close_requested = false;
        s.open_grace = 0;
        return;
    }

    let (to_send, do_close, open_pos) = {
        let mut s = state();
        (
            std::mem::take(&mut s.outgoing),
            std::mem::replace(&mut s.close_requested, false),
            s.pending_open.take(),
        )
    };
    if let Some(tx) = SEND_ACTION.get() {
        for act in to_send {
            let _ = tx.send(h, &act);
        }
    }
    if do_close {
        h.mod_screen_close(SCREEN_ID);
    }

    if let Some(pos) = open_pos {
        if h.mod_screen() == Some(SCREEN_ID) || h.mod_screen_open(SCREEN_ID) {
            let mut s = state();
            s.focused = Some(pos);
            s.open_grace = 4;
            s.cam_blend = 0.0;
            s.start_cam_pos = None;
        }
    }

    let mut s = state();
    if s.focused.is_some() {
        if h.mod_screen() == Some(SCREEN_ID) {
            s.open_grace = 0;
            s.cam_blend = (s.cam_blend + 0.16).min(1.0);
        } else if s.open_grace > 0 {
            s.open_grace -= 1;
            s.cam_blend = (s.cam_blend + 0.12).min(1.0);
        } else {
            s.focused = None;
            s.cam_blend = 0.0;
        }
    }
}

pub(crate) fn compute_fov(h: &dyn ClientHost, degrees: &mut f32) {
    if !active(h) {
        return;
    }
    let mut s = state();
    let Some(pos) = s.focused else { return };
    let Some(st) = s.stations.get(&pos) else { return };
    let target_fov = match st.kind {
        KIND_POT => 30.0f32,
        KIND_BOARD => 30.0f32,
        KIND_SKILLET => 34.0f32,
        KIND_STOVE => 30.0f32,
        _ => 34.0f32,
    };
    let u = s.cam_blend.clamp(0.0, 1.0);
    let t = u * u * (3.0 - 2.0 * u);
    *degrees = *degrees + (target_fov - *degrees) * t;
    s.cur_cam_fov = *degrees;
}

pub(crate) fn camera_pose(
    h: &dyn ClientHost,
    position: &mut [f64; 3],
    yaw: &mut f32,
    pitch: &mut f32,
) {
    if h.mod_screen() != Some(SCREEN_ID) {
        return;
    }
    let mut s = state();
    let Some(pos) = s.focused else { return };
    let Some(st) = s.stations.get(&pos).cloned() else { return };

    if s.start_cam_pos.is_none() {
        s.start_cam_pos = Some(*position);
        s.start_cam_yaw = *yaw;
        s.start_cam_pitch = *pitch;
    }
    let u = s.cam_blend.clamp(0.0, 1.0);
    let t = u * u * (3.0 - 2.0 * u);
    let tf = t as f64;

    let (fx, fz, target_yaw) = match st.facing {
        0 => (0.0, -1.0, 0.0f32),
        1 => (1.0, 0.0, 90.0f32),
        2 => (0.0, 1.0, 180.0f32),
        _ => (-1.0, 0.0, -90.0f32),
    };

    // Exact Pocky scene JSON camera poses (`cooking_pot.json`, `cutting_board.json`, `skillet.json`, `stove.json`)
    let (dist_front, dist_up, target_y): (f64, f64, f64) = match st.kind {
        KIND_POT => (1.8125, 2.5625, 6.5 / 16.0),
        KIND_BOARD => (1.8125, 2.21875, 1.0 / 16.0),
        KIND_SKILLET => (2.25, 2.50, 1.0 / 16.0),
        KIND_STOVE => (1.8125, 3.15625, 1.0),
        _ => (1.8125, 2.80, 1.0),
    };
    let target_pitch = (dist_up - target_y).atan2(dist_front).to_degrees() as f32;

    let target_pos = [
        st.x as f64 + 0.5 + fx * dist_front,
        st.y as f64 + dist_up,
        st.z as f64 + 0.5 + fz * dist_front,
    ];
    let start_pos = s.start_cam_pos.unwrap_or(*position);
    position[0] = start_pos[0] + (target_pos[0] - start_pos[0]) * tf;
    position[1] = start_pos[1] + (target_pos[1] - start_pos[1]) * tf;
    position[2] = start_pos[2] + (target_pos[2] - start_pos[2]) * tf;

    let mut dy = (target_yaw - s.start_cam_yaw) % 360.0;
    if dy > 180.0 {
        dy -= 360.0;
    } else if dy < -180.0 {
        dy += 360.0;
    }
    *yaw = s.start_cam_yaw + dy * t;
    *pitch = s.start_cam_pitch + (target_pitch - s.start_cam_pitch) * t;
    s.cur_cam_pos = *position;
    s.cur_cam_yaw = *yaw;
    s.cur_cam_pitch = *pitch;
}

pub(crate) fn draw_world(draw: &mut dyn WorldDrawContext, camera: [f64; 3]) {
    let (stations, focused, over_mark) = {
        let s = state();
        (
            s.stations.values().cloned().collect::<Vec<_>>(),
            s.focused,
            s.knife_over_mark,
        )
    };
    render3d::draw_stations(draw, camera, &stations, focused, over_mark);
}

fn recipes_for_tab(tab: u8) -> Vec<BookRecipe> {
    match tab {
        0 => POT_RECIPES
            .iter()
            .map(|r| BookRecipe {
                result_id: r.result.to_owned(),
                label: r.label.to_owned(),
                ingredients: r.ingredients.iter().map(|a| a[0].to_owned()).collect(),
                container: r.container.to_owned(),
            })
            .collect(),
        1 => DISHES
            .iter()
            .map(|r| {
                let mut ing = vec![r.base.to_owned()];
                ing.extend(r.additions.iter().map(|a| a[0].to_owned()));
                BookRecipe {
                    result_id: r.result.to_owned(),
                    label: r.label.to_owned(),
                    ingredients: ing,
                    container: String::new(),
                }
            })
            .collect(),
        2 => CUT_RECIPES
            .iter()
            .map(|r| BookRecipe {
                result_id: r.result.to_owned(),
                label: r.label.to_owned(),
                ingredients: vec![r.input.to_owned()],
                container: if r.tool_kind == "axe" {
                    "minecraft:iron_axe".to_owned()
                } else {
                    "farmersdelight:iron_knife".to_owned()
                },
            })
            .collect(),
        _ => FRY_RECIPES
            .iter()
            .map(|r| BookRecipe {
                result_id: r.result.to_owned(),
                label: r.label.to_owned(),
                ingredients: vec![r.input.to_owned()],
                container: String::new(),
            })
            .collect(),
    }
}

fn can_craft_recipe(rec: &BookRecipe, bar: &[InvEntry]) -> bool {
    !rec.ingredients.is_empty() && rec.ingredients.iter().all(|ing| bar.iter().any(|e| e.id == *ing))
}

fn sorted_recipes(tab: u8, bar: &[InvEntry]) -> Vec<(BookRecipe, bool)> {
    let mut list: Vec<(BookRecipe, bool)> = recipes_for_tab(tab)
        .into_iter()
        .map(|r| {
            let ready = can_craft_recipe(&r, bar);
            (r, ready)
        })
        .collect();
    list.sort_by_key(|(_, ready)| !*ready);
    list
}

struct Layout {
    book: [f32; 4],
    tabs: [[f32; 4]; 4],
    grid: Vec<[f32; 4]>,
    prev_btn: [f32; 4],
    next_btn: [f32; 4],
    fill_btn: [f32; 4],
    ribbon_btn: [f32; 4],
    bar_slots: Vec<[f32; 4]>,
    center_zone: [f32; 4],
}

fn compute_layout(size: [f32; 2], bar_len: usize) -> Layout {
    let [w, h] = size;
    let bw = 132.0f32;
    let bh = 94.0f32;
    let bx = 10.0f32;
    let by = ((h - bh) * 0.48).max(24.0);
    let book = [bx, by, bw, bh];

    let mut tabs = [[0.0; 4]; 4];
    for i in 0..4 {
        tabs[i] = [bx + 5.0 + i as f32 * 16.0, by - 17.0, 15.0, 15.0];
    }

    let mut grid = Vec::with_capacity(12);
    for row in 0..4 {
        for col in 0..3 {
            grid.push([
                bx + 7.0 + col as f32 * 18.0,
                by + 7.0 + row as f32 * 17.5,
                16.0,
                16.0,
            ]);
        }
    }

    let prev_btn = [bx + 8.0, by + bh - 14.0, 14.0, 12.0];
    let next_btn = [bx + 42.0, by + bh - 14.0, 16.0, 12.0];
    let ribbon_btn = [bx + bw - 12.0, by + 1.0, 8.0, 15.0];
    let fill_btn = [bx + bw * 0.5 + 3.0, by + 15.0, bw * 0.5 - 6.0, bh - 18.0];

    let shown = bar_len.min(18);
    let per_row = 9usize;
    let slot_w = 18.0f32;
    let gap = 2.0f32;
    let rows = shown.div_ceil(per_row).max(1);
    let bottom_y = h - 6.0 - (rows as f32) * (slot_w + gap);
    let mut bar_slots = Vec::with_capacity(shown);
    for i in 0..shown {
        let r = i / per_row;
        let c = i % per_row;
        let row_cnt = if r == 0 {
            shown.min(per_row)
        } else {
            shown.saturating_sub(r * per_row).min(per_row)
        };
        let row_w = row_cnt as f32 * slot_w + row_cnt.saturating_sub(1) as f32 * gap;
        let rx = ((w - row_w) * 0.5).floor();
        let ry = bottom_y + r as f32 * (slot_w + gap);
        bar_slots.push([rx + c as f32 * (slot_w + gap), ry, slot_w, slot_w]);
    }

    let cz_w = (w * 0.46).clamp(150.0, 320.0);
    let cz_h = (h * 0.66).clamp(130.0, 280.0);
    let center_zone = [(w - cz_w) * 0.52, (h - cz_h) * 0.46, cz_w, cz_h];

    Layout {
        book,
        tabs,
        grid,
        prev_btn,
        next_btn,
        fill_btn,
        ribbon_btn,
        bar_slots,
        center_zone,
    }
}

fn hit(rect: [f32; 4], pt: [f32; 2]) -> bool {
    pt[0] >= rect[0]
        && pt[0] <= rect[0] + rect[2]
        && pt[1] >= rect[1]
        && pt[1] <= rect[1] + rect[3]
}

fn draw_item_id_tinted(
    h: &dyn ClientHost,
    d: &mut dyn DrawContext,
    id: &str,
    pos: [f32; 2],
    size: f32,
    tint: Option<u32>,
) {
    let Ok(ident) = Identifier::parse(id) else { return };
    let Some(key) = h.item_key(&ident) else { return };
    if let Some(argb) = tint {
        if let Some(stack) = ItemStack::new(key, 1) {
            let off = (size - 16.0) * 0.5;
            d.gui_draw_item_tinted(&stack, [pos[0] + off, pos[1] + off], None, argb);
            return;
        }
    }
    let _ = d.item(key, pos, size);
}

fn draw_rect_border(d: &mut dyn DrawContext, r: [f32; 4], fill: u32, border: u32) {
    if fill >> 24 != 0 {
        d.fill(r, fill);
    }
    let [x, y, w, h] = r;
    d.fill([x, y, w, 1.0], border);
    d.fill([x, y + h - 1.0, w, 1.0], border);
    d.fill([x, y, 1.0, h], border);
    d.fill([x + w - 1.0, y, 1.0, h], border);
}

fn wrap_two_lines(label: &str, max_chars: usize) -> Vec<String> {
    if label.len() <= max_chars {
        return vec![label.to_owned()];
    }
    let words: Vec<&str> = label.split_whitespace().collect();
    if words.len() < 2 {
        return vec![label.to_owned()];
    }
    let mut line1 = String::new();
    let mut line2 = String::new();
    for w in words {
        if line1.is_empty() || (line1.len() + 1 + w.len() <= max_chars && line2.is_empty()) {
            if !line1.is_empty() {
                line1.push(' ');
            }
            line1.push_str(w);
        } else {
            if !line2.is_empty() {
                line2.push(' ');
            }
            line2.push_str(w);
        }
    }
    if line2.is_empty() {
        vec![line1]
    } else {
        vec![line1, line2]
    }
}

pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let size = d.size();
    let mouse = screen.mouse;
    let st = {
        let mut s = state();
        s.last_size = size;
        s.mouse = mouse;
        let Some(pos) = s.focused else { return };
        let Some(st) = s.stations.get(&pos).cloned() else { return };

        s.bar_items.clear();
        let n = st.bar_slots.len().min(st.bar_items.len()).min(st.bar_counts.len());
        for i in 0..n {
            let id = &st.bar_items[i];
            let cnt = (st.bar_counts[i] as u32).max(1);
            if let Ok(ident) = Identifier::parse(id)
                && let Some(key) = h.item_key(&ident)
                && let Some(stack) = ItemStack::new(key, cnt)
            {
                s.bar_items.push(InvEntry {
                    slot: st.bar_slots[i] as u32,
                    id: id.clone(),
                    stack,
                });
            }
        }
        // If carried slot disappeared from inventory, drop it cleanly
        if let Some(cslot) = s.carried_slot
            && !s.bar_items.iter().any(|e| e.slot == cslot)
        {
            s.carried_slot = None;
        }
        step_frame_physics(&mut s);
        st
    };

    let (book_tab, book_page, book_selected, bar_items, carried_slot, knife_visible, rewards) = {
        let s = state();
        (
            s.book_tab,
            s.book_page,
            s.book_selected,
            s.bar_items.clone(),
            s.carried_slot,
            s.knife_visible,
            s.rewards.clone(),
        )
    };
    let lay = compute_layout(size, bar_items.len());
    let recipes = sorted_recipes(book_tab, &bar_items);
    let per_page = 12usize;
    let total_pages = recipes.len().div_ceil(per_page).max(1);
    let page = book_page.min(total_pages - 1);
    let page_slice = &recipes[page * per_page..((page + 1) * per_page).min(recipes.len())];
    let sel_idx = book_selected.min(recipes.len().saturating_sub(1));
    let selected = recipes.get(sel_idx);
    let stars_f = st.stir_stars_x100 as f32 / 100.0;
    let full_stars = (stars_f + 1e-4).floor() as u8;

    let mut hover_tip: Option<String> = None;

    // ── 1. Top Paper Category Tabs ──
    let tab_icons = [
        ("farmersdelight:cooking_pot", "Cooking Pot"),
        ("farmersdelight:chicken_sandwich", "Dishes"),
        ("farmersdelight:iron_knife", "Cutting"),
        ("farmersdelight:skillet", "Skillet"),
    ];
    for (i, (icon, tip)) in tab_icons.iter().enumerate() {
        let mut tr = lay.tabs[i];
        let active_tab = i as u8 == book_tab;
        if !active_tab {
            tr[1] += 1.5;
            tr[3] -= 1.5;
        }
        d.sprite(
            "handson_delight:gui/recipe_book_paper",
            [8.0, 8.0, 32.0, 24.0],
            tr,
            Some(if active_tab { 0xFFFFFFFF } else { 0xFFD4C6AA }),
        );
        d.fill([tr[0], tr[1], tr[2], 1.0], 0x905A3C18);
        d.fill([tr[0], tr[1], 1.0, tr[3]], 0x905A3C18);
        d.fill([tr[0] + tr[2] - 1.0, tr[1], 1.0, tr[3]], 0x905A3C18);
        draw_item_id_tinted(h, d, icon, [tr[0] + 2.5, tr[1] + 1.5], 10.0, None);
        if hit(tr, mouse) {
            hover_tip = Some((*tip).to_owned());
        }
    }

    // ── 2. MIT Leather Recipe Book Cover + Parchment Pages + Red Bookmark Ribbon ──
    let [bx, by, bw, bh] = lay.book;
    let cover = [bx - 4.0, by - 4.0, bw + 8.0, bh + 8.0];
    d.sprite("handson_delight:gui/recipe_book", [0.0, 0.0, 52.0, 41.0], cover, None);
    for (cx, cy) in [
        (bx - 5.0, by - 5.0),
        (bx + bw - 2.0, by - 5.0),
        (bx - 5.0, by + bh - 2.0),
        (bx + bw - 2.0, by + bh - 2.0),
    ] {
        d.sprite("handson_delight:gui/recipe_book", [84.0, 48.0, 8.0, 5.0], [cx, cy, 7.0, 6.0], None);
    }

    let half_w = bw * 0.5;
    d.sprite("handson_delight:gui/recipe_book_paper", [0.0, 0.0, 72.0, 96.0], [bx, by, half_w, bh], None);
    d.sprite("handson_delight:gui/recipe_book_paper", [0.0, 0.0, 72.0, 96.0], [bx + half_w, by, half_w, bh], None);
    d.fill([bx + half_w - 2.0, by, 4.0, bh], 0x285A3C18);
    d.fill([bx + half_w - 0.5, by, 1.0, bh], 0x55402610);

    let ribbon_hov = hit(lay.ribbon_btn, mouse);
    d.sprite(
        "handson_delight:gui/recipe_book_paper",
        [if ribbon_hov { 88.0 } else { 80.0 }, 0.0, 6.0, 13.0],
        [bx + bw - 11.0, by + 1.0, 6.0, 13.0],
        None,
    );
    if ribbon_hov {
        hover_tip = Some("Close".to_owned());
    }

    // Left page: 3×4 recipe grid
    for (i, (rec, ready)) in page_slice.iter().enumerate() {
        let cell = lay.grid[i];
        let global_idx = page * per_page + i;
        let is_sel = global_idx == sel_idx;
        let is_hov = hit(cell, mouse);
        if is_sel {
            draw_rect_border(d, cell, if *ready { WELL_READY } else { WELL_HOVER }, WELL_PICKED);
        } else if *ready {
            d.fill(cell, 0x30E0A83C);
        } else if is_hov {
            draw_rect_border(d, cell, WELL_HOVER, 0x808A5A2B);
        } else {
            d.fill(cell, 0x165A3C18);
        }
        draw_item_id_tinted(
            h,
            d,
            &rec.result_id,
            [cell[0], cell[1]],
            16.0,
            if *ready { None } else { Some(FADED_ICON) },
        );
        if is_hov {
            hover_tip = Some(rec.label.clone());
        }
    }

    if page > 0 {
        d.text_scaled("<", [lay.prev_btn[0] + 4.0, lay.prev_btn[1] + 2.0], 0xFF7B5B36, false, 0.8);
    }
    let page_txt = format!("{}", page + 1);
    let pw = d.text_width(&page_txt) * 0.78;
    d.text_scaled(&page_txt, [bx + half_w * 0.5 - pw * 0.5, by + bh - 12.0], INK, false, 0.78);
    if page + 1 < total_pages {
        d.text_scaled(">", [lay.next_btn[0] + 4.0, lay.next_btn[1] + 2.0], 0xFF7B5B36, false, 0.8);
    }

    // Right page
    if let Some((rec, _)) = selected {
        let rx = bx + half_w + 4.0;
        let rw = half_w - 8.0;
        draw_item_id_tinted(h, d, &rec.result_id, [rx + (rw - 16.0) * 0.5, by + 5.0], 16.0, None);

        let lines = wrap_two_lines(&rec.label, 12);
        let mut ty = by + 23.0;
        for line in &lines {
            let lw = d.text_width(line) * 0.68;
            d.text_scaled(line, [rx + ((rw - lw) * 0.5).max(0.0), ty], INK, false, 0.68);
            ty += 7.5;
        }

        if st.kind == KIND_POT {
            let pct = match full_stars {
                3 => 50,
                2 => 25,
                _ => 0,
            };
            let star_w = 5.5f32;
            let pct_txt = format!(" +{pct}%");
            let total_w = star_w * 3.0 + d.text_width(&pct_txt) * 0.62;
            let mut sx = rx + ((rw - total_w) * 0.5).max(0.0);
            for i in 0..3u8 {
                let col = if i < full_stars { STAR_OPEN } else { STAR_SHUT };
                d.text_scaled("★", [sx, ty], col, false, 0.62);
                sx += star_w;
            }
            d.text_scaled(&pct_txt, [sx, ty], INK, false, 0.62);
            ty += 8.5;
        } else {
            ty += 2.0;
        }

        let count_ing = rec.ingredients.len().min(6);
        for (i, ing_id) in rec.ingredients.iter().take(6).enumerate() {
            let col = i % 3;
            let row = i / 3;
            let row_items = if row == 0 {
                count_ing.min(3)
            } else {
                count_ing.saturating_sub(3).min(3)
            };
            let pitch = 17.0f32;
            let row_w = row_items as f32 * pitch;
            let ix = rx + (rw - row_w) * 0.5 + col as f32 * pitch;
            let iy = ty + row as f32 * 17.5;
            let has_it = bar_items.iter().any(|e| e.id == *ing_id);
            d.fill([ix, iy, 16.0, 16.0], 0x165A3C18);
            draw_item_id_tinted(
                h,
                d,
                ing_id,
                [ix, iy],
                16.0,
                if has_it { None } else { Some(FADED_ICON) },
            );
            if hit([ix, iy, 16.0, 16.0], mouse) {
                hover_tip = Some(dishes::pretty_name(ing_id));
            }
        }
        if !rec.container.is_empty() {
            draw_item_id_tinted(h, d, &rec.container, [rx + (rw - 12.0) * 0.5, by + bh - 15.0], 12.0, None);
        }
    }

    // ── 3. Exact `PotBehavior` Diegetic Cooking Badge above the pot (stars + dish icon + progress bar!) ──
    if st.kind == KIND_POT && (!st.preview_id.is_empty() || st.meal_count > 0) {
        let badge_w = 34.0f32;
        let badge_h = 34.0f32;
        let px = size[0] * 0.5 - badge_w * 0.5;
        let py = 10.0f32;
        d.fill([px, py, badge_w, badge_h], PLATE_COLOR);
        // 3 live StirSkill stars across top
        for i in 0..3u8 {
            let lit = stars_f >= (i as f32) + 0.99;
            let col = if lit { STAR_OPEN } else { 0x45FFF2DC };
            d.text_scaled("★", [px + 5.0 + i as f32 * 8.5, py + 1.5], col, false, 0.72);
        }
        // Dish icon
        let show_id = if !st.meal_id.is_empty() {
            &st.meal_id
        } else {
            &st.preview_id
        };
        draw_item_id_tinted(h, d, show_id, [px + 9.0, py + 10.0], 16.0, None);
        if st.meal_count > 0 {
            let cnt = format!("x{}", st.meal_count);
            d.text_scaled(&cnt, [px + 20.0, py + 19.0], 0xFFFFFFFF, true, 0.65);
            if !st.container_id.is_empty() {
                draw_item_id_tinted(h, d, &st.container_id, [px + badge_w + 3.0, py + 11.0], 14.0, None);
            }
        }
        // Golden progress bar underneath (or unlit red dot if not heated!)
        let bar_x = px + 5.0;
        let bar_y = py + 28.0;
        let bar_w = 24.0;
        d.fill([bar_x, bar_y, bar_w, 3.0], TRACK_COLOR);
        if st.heated {
            let prog = if st.meal_count > 0 {
                1.0
            } else if st.cook_total > 0 {
                (st.cook_time as f32 / st.cook_total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if prog > 0.0 {
                d.fill([bar_x, bar_y, bar_w * prog, 3.0], DIAL_COLOR);
            }
        } else {
            d.fill([bar_x + bar_w * 0.5 - 2.0, bar_y, 4.0, 3.0], 0xAA884433);
        }
    }

    // ── 4. Minimal Bottom Filtered Usable Ingredient Bar (`#8C1E140C`) ──
    if !bar_items.is_empty() {
        for (i, entry) in bar_items.iter().take(lay.bar_slots.len()).enumerate() {
            let sr = lay.bar_slots[i];
            let hov = hit(sr, mouse);
            let is_carried = carried_slot == Some(entry.slot);
            d.fill(sr, if is_carried { 0x99E0A83C } else if hov { 0xA8C8C4BE } else { SLOT_BG });
            let _ = d.item_stack(&entry.stack, [sr[0] + 1.0, sr[1] + 1.0], 16.0);
            if entry.stack.count() > 1 {
                let cnt = entry.stack.count().to_string();
                let cw = d.text_width(&cnt) * 0.78;
                d.text_scaled(&cnt, [sr[0] + sr[2] - cw - 0.5, sr[1] + sr[3] - 7.5], 0xFFFFFFFF, true, 0.78);
            }
            if hov && carried_slot.is_none() {
                hover_tip = Some(h.hover_name(&entry.stack));
            }
        }
    }

    // ── 4b. Exact Diegesis `+N` Fly-to-Inventory Arrival Animation (arc from station -> slot flash + rising `+N`) ──
    if !rewards.is_empty() {
        let fallback_y = size[1] - 26.0;
        let bar_right = lay
            .bar_slots
            .iter()
            .map(|r| r[0] + r[2])
            .fold(size[0] * 0.5 + 10.0, f32::max);
        let mut extra_idx = 0usize;
        for rew in &rewards {
            let matching_slot = bar_items
                .iter()
                .position(|e| e.id == rew.item_id)
                .and_then(|idx| lay.bar_slots.get(idx).copied());
            let (slot_rect, is_temp_slot) = if let Some(sr) = matching_slot {
                (sr, false)
            } else {
                let sr = [bar_right + 4.0 + extra_idx as f32 * 20.0, fallback_y, 18.0, 18.0];
                extra_idx += 1;
                (sr, true)
            };

            let fly_t = 0.36f32;
            let sx = size[0] * 0.5 - 8.0;
            let sy = size[1] * 0.45 - 8.0;
            let tx = slot_rect[0] + 1.0;
            let ty = slot_rect[1] + 1.0;

            if rew.age < fly_t {
                // Stage 1: Parabolic arc from station center down into bottom bar slot!
                let u = (rew.age / fly_t).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - u).powi(3);
                let hop = -36.0 * 4.0 * u * (1.0 - u);
                let ix = sx + (tx - sx) * ease;
                let iy = sy + (ty - sy) * ease + hop;
                let sz = 20.0 - 4.0 * ease;
                let off = (sz - 16.0) * 0.5;
                draw_item_id_tinted(h, d, &rew.item_id, [ix - off, iy - off], sz, None);
            } else {
                // Stage 2: Landed in inventory bar — golden slot glow + temporary slot (for finished meals) + rising `+N`!
                let post = (rew.age - fly_t).max(0.0);
                let remain = (rew.duration - fly_t).max(0.1);
                let norm = (post / remain).clamp(0.0, 1.0);
                let fade = if norm > 0.65 {
                    ((1.0 - norm) / 0.35).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                if is_temp_slot {
                    let bg_a = ((0x8Cu32 as f32) * fade).round() as u32;
                    d.fill(slot_rect, (bg_a << 24) | 0x1E140C);
                }
                let flash = (1.0 - (post / 0.38).min(1.0)).powi(2);
                if flash > 0.01 {
                    let fa = ((165.0 * flash).round() as u32).min(255);
                    d.fill(slot_rect, (fa << 24) | 0xF5C24A);
                }
                if is_temp_slot {
                    let pop = 1.0 + 0.16 * flash;
                    let sz = 16.0 * pop;
                    let off = (sz - 16.0) * 0.5;
                    let tint = (((255.0 * fade).round() as u32).clamp(16, 255) << 24) | 0x00FF_FFFF;
                    draw_item_id_tinted(h, d, &rew.item_id, [tx - off, ty - off], sz, Some(tint));
                    let cnt = format!("{}", rew.count);
                    let cw = d.text_width(&cnt) * 0.78;
                    let ta = (((255.0 * fade).round() as u32).clamp(16, 255) << 24) | 0x00FF_FFFF;
                    d.text_scaled(&cnt, [slot_rect[0] + slot_rect[2] - cw - 0.5, slot_rect[1] + slot_rect[3] - 7.5], ta, true, 0.78);
                }
                // Crisp rising `+1` / `+N` popup directly above the slot!
                let badge = format!("+{}", rew.count);
                let bw = d.text_width(&badge) * 0.85;
                let rise = 14.0 * (1.0 - (1.0 - norm).powi(2));
                let bx_txt = slot_rect[0] + (slot_rect[2] - bw) * 0.5;
                let by_txt = slot_rect[1] - 9.0 - rise;
                let ta = (((255.0 * fade).round() as u32).clamp(16, 255) << 24) | 0x00FF_E680;
                d.text_scaled(&badge, [bx_txt, by_txt], ta, true, 0.85);
            }
        }
    }

    // ── 5. Carried item drawn on the cursor (hidden while 3D knife is active over cutting board!) ──
    if let Some(cslot) = carried_slot
        && !(st.kind == KIND_BOARD && knife_visible)
        && let Some(entry) = bar_items.iter().find(|e| e.slot == cslot)
    {
        let _ = d.item_stack(&entry.stack, [mouse[0] - 8.0, mouse[1] - 8.0], 16.0);
    } else if let Some(tip) = hover_tip {
        let _ = d.gui_tooltip(&[Text::literal(tip)], [mouse[0] + 8.0, mouse[1] - 8.0]);
    }
}

fn stove_spot_under_cursor(s: &ClientState, st: &StationSync) -> Option<usize> {
    let [lx, lz] = cursor_on_station_plane(s, st, st.y as f64 + 16.02 / 16.0)?;
    if lx.abs() > 7.5 || lz.abs() > 7.5 {
        return None;
    }
    let mut best = None;
    let mut best_d2 = 3.2f32 * 3.2f32;
    for (i, &[sx, sz]) in crate::be_render::STOVE_SPOT_PX.iter().enumerate() {
        let d2 = (lx - sx).powi(2) + (lz - sz).powi(2);
        if d2 < best_d2 {
            best_d2 = d2;
            best = Some(i);
        }
    }
    best
}

pub(crate) fn mouse_pressed(h: &dyn ClientHost, screen: &ScreenView<'_>, button: i32) -> bool {
    if !active(h) {
        return false;
    }
    let mouse = screen.mouse;
    let mut s = state();
    s.mouse = mouse;
    let Some(pos) = s.focused else { return false };
    let Some(st) = s.stations.get(&pos).cloned() else { return false };
    let clock = s.started_at.elapsed().as_secs_f32();
    let lay = compute_layout(s.last_size, s.bar_items.len());
    let recipes = sorted_recipes(s.book_tab, &s.bar_items);
    let per_page = 12usize;
    let total_pages = recipes.len().div_ceil(per_page).max(1);
    let page = s.book_page.min(total_pages - 1);

    // 1. Recipe book controls (always clickable)
    if button == 0 {
        if hit(lay.ribbon_btn, mouse) {
            drop(s);
            closing();
            state().close_requested = true;
            return true;
        }
        for (i, tr) in lay.tabs.iter().enumerate() {
            if hit(*tr, mouse) {
                s.book_tab = i as u8;
                s.book_page = 0;
                s.book_selected = 0;
                return true;
            }
        }
        if hit(lay.prev_btn, mouse) {
            s.book_page = page.saturating_sub(1);
            return true;
        }
        if hit(lay.next_btn, mouse) {
            s.book_page = (page + 1).min(total_pages - 1);
            return true;
        }
        let page_len = recipes.len().saturating_sub(page * per_page).min(per_page);
        for i in 0..page_len {
            if hit(lay.grid[i], mouse) {
                let idx = page * per_page + i;
                let was_sel = idx == s.book_selected;
                s.book_selected = idx;
                if was_sel && let Some((rec, _)) = recipes.get(idx) {
                    push_action(&mut s, st.kind, pos, OP_FILL_RECIPE, 0, 0, 0, 0.0, rec.result_id.clone());
                }
                return true;
            }
        }
        if hit(lay.fill_btn, mouse) {
            if let Some((rec, _)) = recipes.get(s.book_selected.min(recipes.len().saturating_sub(1))) {
                push_action(&mut s, st.kind, pos, OP_FILL_RECIPE, 0, 0, 0, 0.0, rec.result_id.clone());
            }
            return true;
        }
    }

    // 2. Bottom ingredient bar:
    //    Left-click picks item onto cursor (or puts it back if clicking same slot);
    //    Right-click quick-places 1 directly into/onto the station!
    for (i, sr) in lay.bar_slots.iter().enumerate() {
        if hit(*sr, mouse) {
            if let Some(entry) = s.bar_items.get(i).cloned() {
                if button == 1 {
                    // Quick-place 1 straight onto station (convenient shortcut, never cuts without knife!)
                    if st.kind == KIND_POT && st.meal_count > 0 && dishes::is_container(&entry.id) {
                        push_action(&mut s, st.kind, pos, OP_SCOOP_MEAL, entry.slot as u16, 0, 0, 0.0, String::new());
                    } else if !(st.kind == KIND_BOARD && (dishes::is_knife(&entry.id) || dishes::is_axe(&entry.id))) {
                        push_action(&mut s, st.kind, pos, OP_ADD_INV_SLOT, entry.slot as u16, 0, 0, 0.0, String::new());
                    } else {
                        // Right-clicking knife/axe in bar picks it onto cursor so you can slice!
                        s.carried_slot = Some(entry.slot);
                    }
                } else if button == 0 {
                    // Put down held ladle if switching to an item
                    s.stroking = false;
                    s.held_by_click = false;
                    if s.carried_slot == Some(entry.slot) {
                        s.carried_slot = None;
                    } else {
                        s.carried_slot = Some(entry.slot);
                    }
                }
            }
            return true;
        }
    }

    // Right-click while carrying an item puts the carried item back into the bar!
    if button == 1 && s.carried_slot.is_some() {
        s.carried_slot = None;
        return true;
    }

    // 3. Center 3D Station Interaction!
    if hit(lay.center_zone, mouse) {
        // Right-click with empty hand: pop/take item off station!
        if button == 1 {
            s.stroking = false;
            s.held_by_click = false;
            if st.kind == KIND_POT && st.meal_count > 0 {
                push_action(&mut s, st.kind, pos, OP_SCOOP_MEAL, u16::MAX, 0, 0, 0.0, String::new());
            } else if st.kind == KIND_STOVE {
                let spot = stove_spot_under_cursor(&s, &st).map_or(u16::MAX, |i| i as u16);
                push_action(&mut s, KIND_STOVE, pos, OP_POP_LAST, spot, 0, 0, 0.0, String::new());
            } else {
                push_action(&mut s, st.kind, pos, OP_POP_LAST, 0, 0, 0, 0.0, String::new());
            }
            return true;
        }

        if button == 0 {
            // Check if player is carrying an item on their cursor!
            if let Some(cslot) = s.carried_slot
                && let Some(carried) = s.bar_items.iter().find(|e| e.slot == cslot).cloned()
            {
                match st.kind {
                    KIND_POT => {
                        if st.meal_count > 0 && dishes::is_container(&carried.id) {
                            push_action(&mut s, KIND_POT, pos, OP_SCOOP_MEAL, cslot as u16, 0, 0, 0.0, String::new());
                        } else {
                            push_action(&mut s, KIND_POT, pos, OP_ADD_INV_SLOT, cslot as u16, 0, 0, 0.0, String::new());
                        }
                        return true;
                    }
                    KIND_BOARD => {
                        if dishes::is_knife(&carried.id) || dishes::is_axe(&carried.id) {
                            // Holding knife/axe over cuttable item: cut ONLY if aligned over active dashed mark!
                            if st.chop_total > 0 {
                                if s.chop_age < 0.0 {
                                    s.chop_age = 0.0;
                                    if s.knife_over_mark {
                                        push_action(
                                            &mut s,
                                            KIND_BOARD,
                                            pos,
                                            OP_CHOP,
                                            st.chop_done as u16,
                                            cslot as i16,
                                            0,
                                            0.0,
                                            String::new(),
                                        );
                                    }
                                }
                            } else if st.items.is_empty() {
                                // Carve/stick tool upright into empty board
                                push_action(&mut s, KIND_BOARD, pos, OP_CARVE_TOOL, cslot as u16, 0, 0, 0.0, String::new());
                                s.carried_slot = None;
                            }
                            return true;
                        }
                        // Non-tool carried item: place onto board!
                        push_action(&mut s, KIND_BOARD, pos, OP_ADD_INV_SLOT, cslot as u16, 0, 0, 0.0, String::new());
                        return true;
                    }
                    KIND_SKILLET => {
                        push_action(&mut s, KIND_SKILLET, pos, OP_ADD_INV_SLOT, cslot as u16, 0, 0, 0.0, String::new());
                        return true;
                    }
                    KIND_STOVE => {
                        let spot = stove_spot_under_cursor(&s, &st).map_or(-1i16, |i| i as i16);
                        push_action(&mut s, KIND_STOVE, pos, OP_ADD_INV_SLOT, cslot as u16, spot, 0, 0.0, String::new());
                        return true;
                    }
                    _ => {}
                }
            }

            // Empty hand left-click on station!
            match st.kind {
                KIND_POT => {
                    if st.meal_count > 0 {
                        s.stroking = false;
                        s.held_by_click = false;
                        push_action(&mut s, KIND_POT, pos, OP_SCOOP_MEAL, u16::MAX, 0, 0, 0.0, String::new());
                    } else {
                        // Exact `PotBehavior.onEvent(Stroke.START)`: GRAB THE WOODEN LADLE!
                        // Does NOT send OP_STIR on bare click — you MUST drag/move the ladle!
                        s.stroking = true;
                        if !s.held_by_click {
                            s.stroke_start = clock;
                        }
                    }
                    return true;
                }
                KIND_BOARD => {
                    if !st.board_dish_ready.is_empty() {
                        push_action(&mut s, KIND_BOARD, pos, OP_ASSEMBLE, 0, 0, 0, 0.0, String::new());
                    } else if st.chop_total > 0 && s.knife_visible {
                        // Offered knife from inventory: cuts ONLY when aligned over the dashed mark!
                        if s.chop_age < 0.0 {
                            s.chop_age = 0.0;
                            if s.knife_over_mark {
                                push_action(
                                    &mut s,
                                    KIND_BOARD,
                                    pos,
                                    OP_CHOP,
                                    st.chop_done as u16,
                                    -1,
                                    0,
                                    0.0,
                                    String::new(),
                                );
                            }
                        }
                    } else if !st.items.is_empty() {
                        // Exact `BoardBehavior.java:1606`: without a matching tool, clicking takes the item back!
                        push_action(&mut s, KIND_BOARD, pos, OP_POP_LAST, 0, 0, 0, 0.0, String::new());
                    }
                    return true;
                }
                KIND_SKILLET => {
                    if st.fry_ready {
                        push_action(&mut s, KIND_SKILLET, pos, OP_TOSS_OR_TAKE, 0, 0, 0, 0.0, String::new());
                    } else if !st.items.is_empty() {
                        // Exact `SkilletBehavior.stroked(START)`: start handle grab; flick up or release <0.35s tosses!
                        s.skillet_pressing = true;
                        s.skillet_press_at = clock;
                        s.skillet_last_y = mouse[1];
                        s.skillet_last_move = clock;
                        s.skillet_tossed_press = false;
                    }
                    return true;
                }
                KIND_STOVE => {
                    // Exact `StoveBehavior`: click on a specific grill piece to flip it ONCE (or take it when cooked!)
                    if let Some(spot) = stove_spot_under_cursor(&s, &st)
                        && st.items.get(spot).is_some_and(|id| !id.is_empty())
                    {
                        let is_ready = (st.stove_ready & (1 << spot)) != 0;
                        if is_ready || clock - s.local_stove_flip_at[spot] >= 0.35 {
                            if !is_ready {
                                s.stove_flip_age[spot] = 0.0;
                                s.local_stove_flip_at[spot] = clock;
                            }
                            push_action(&mut s, KIND_STOVE, pos, OP_TOSS_OR_TAKE, spot as u16, 0, 0, 0.0, String::new());
                        }
                    } else if let Some(spot) = (0..6).find(|&i| st.items.get(i).is_some_and(|id| !id.is_empty())) {
                        let is_ready = (st.stove_ready & (1 << spot)) != 0;
                        if is_ready || clock - s.local_stove_flip_at[spot] >= 0.35 {
                            if !is_ready {
                                s.stove_flip_age[spot] = 0.0;
                                s.local_stove_flip_at[spot] = clock;
                            }
                            push_action(&mut s, KIND_STOVE, pos, OP_TOSS_OR_TAKE, spot as u16, 0, 0, 0.0, String::new());
                        }
                    }
                    return true;
                }
                _ => {}
            }
        }
    }

    true
}

pub(crate) fn mouse_dragged(h: &dyn ClientHost, screen: &ScreenView<'_>, button: i32) -> bool {
    if !active(h) || button != 0 {
        return false;
    }
    let mouse = screen.mouse;
    let mut s = state();
    s.mouse = mouse;
    let Some(pos) = s.focused else { return true };
    let Some(st) = s.stations.get(&pos).cloned() else { return true };
    let clock = s.started_at.elapsed().as_secs_f32();

    // Skillet upward handle flick -> immediate toss (`SkilletBehavior.java:788-800`)!
    if st.kind == KIND_SKILLET && s.skillet_pressing && !s.skillet_tossed_press {
        let dt = (clock - s.skillet_last_move).max(1e-4);
        // Screen Y decreases upward -> upward speed = (last_y - cur_y) / dt
        let up_speed = (s.skillet_last_y - mouse[1]) / dt;
        if up_speed > SKILLET_FLICK && s.toss_age < 0.0 && clock - s.local_toss_at >= 0.45 {
            let strength = ((up_speed - SKILLET_FLICK) / 220.0).clamp(0.25, 1.0);
            s.skillet_tossed_press = true;
            s.toss_age = 0.0;
            s.toss_strength = strength;
            s.local_toss_at = clock;
            push_action(
                &mut s,
                KIND_SKILLET,
                pos,
                OP_TOSS_OR_TAKE,
                0,
                (strength * 1000.0).round() as i16,
                0,
                0.0,
                String::new(),
            );
        }
        s.skillet_last_y = mouse[1];
        s.skillet_last_move = clock;
    }

    // Pot ladle tracking runs smoothly in `step_frame_physics` using updated `s.mouse`!
    true
}

pub(crate) fn mouse_released(h: &dyn ClientHost) -> bool {
    if !active(h) {
        return false;
    }
    let mut s = state();
    let clock = s.started_at.elapsed().as_secs_f32();
    if let Some(pos) = s.focused
        && let Some(st) = s.stations.get(&pos).cloned()
    {
        // Exact `PotBehavior.onEvent(Stroke.END)`:
        // Quick click (<0.3s) toggles `held_by_click` so you can stir smoothly with mouse motion until next click;
        // Releasing after holding/dragging puts the ladle back to rest!
        if st.kind == KIND_POT && s.stroking {
            s.stroking = false;
            if s.held_by_click {
                s.held_by_click = false;
            } else if clock - s.stroke_start < SPOON_CLICK {
                s.held_by_click = true;
            }
        }
        // Exact `SkilletBehavior.stroked(END)`: quick click (<0.35s) tosses ONCE with strength 0.4!
        if st.kind == KIND_SKILLET && s.skillet_pressing {
            s.skillet_pressing = false;
            if !s.skillet_tossed_press
                && clock - s.skillet_press_at < SKILLET_CLICK
                && s.toss_age < 0.0
                && clock - s.local_toss_at >= 0.45
            {
                s.toss_age = 0.0;
                s.toss_strength = 0.4;
                s.local_toss_at = clock;
                push_action(&mut s, KIND_SKILLET, pos, OP_TOSS_OR_TAKE, 0, 400, 0, 0.0, String::new());
            }
        }
    }
    true
}

pub(crate) fn mouse_scrolled(h: &dyn ClientHost, dy: f64) -> bool {
    if !active(h) || dy == 0.0 {
        return false;
    }
    let mut s = state();
    let recipes = recipes_for_tab(s.book_tab);
    let total_pages = recipes.len().div_ceil(12).max(1);
    if dy < 0.0 {
        s.book_page = (s.book_page + 1).min(total_pages - 1);
    } else {
        s.book_page = s.book_page.saturating_sub(1);
    }
    true
}
