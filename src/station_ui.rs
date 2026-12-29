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

use crate::book3d;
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

/// Pocky's exact `PotBehavior.java` & bottom drawer constants
const STAR_OPEN: u32 = 0xFFD08A1E;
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
const BOARD_SNAP: f32 = 2.6; // pixels snap distance to active dashed mark
const BOARD_REACH: f32 = 4.4;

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
pub(crate) struct BookRecipe {
    pub result_id: String,
    pub label: String,
    pub ingredients: Vec<String>,
    pub container: String,
    pub cook_secs: u16,
}

#[derive(Clone)]
pub(crate) struct BookRenderSnap {
    pub kind: u8,
    pub appear: f32,
    pub open: f32,
    pub flip: f32,
    pub flip_way: i8,
    pub flip_from_page: usize,
    pub user_size: f32,
    pub off_x: f32,
    pub off_y: f32,
    pub user_dist: f32,
    pub user_tilt: f32,
    pub held: f32,
    pub rise_x: f32,
    pub rise_y: f32,
    pub book_tab: u8,
    pub page: usize,
    pub selected_idx: usize,
    pub full_stars: u8,
    pub filter_craftable: bool,
    pub searching: bool,
    pub search_query: String,
    pub clock_s: f32,
    pub recipes: Vec<(BookRecipe, bool)>,
    pub bar_ids: Vec<String>,
    pub hovered_grid: Option<usize>,
    pub hovered_foot: i8,
    pub hovered_board_tab: Option<usize>,
    pub hovered_filter: bool,
    pub hovered_search: bool,
    pub hovered_ribbon: bool,
}

#[derive(Clone, Copy)]
enum BookHoldKind {
    Move,
    Resize,
}

#[derive(Clone, Copy)]
struct BookHold {
    kind: BookHoldKind,
    start_rx: f32,
    start_uy: f32,
    start_off_x: f32,
    start_off_y: f32,
    start_size: f32,
}

#[derive(Clone, Copy, Default)]
struct BookHover {
    on_book: bool,
    on_closed: bool,
    on_corner: bool,
    on_nothing: bool,
    grid_slot: Option<usize>,
    foot_side: i8, // -1 prev, +1 next, 0 none
    board_tab: Option<usize>,
    filter: bool,
    search: bool,
    slip: bool,
    ribbon: bool,
    on_right_dish: bool,
    right_ing: Option<usize>,
    ux: f32,
    uy: f32,
    world_rx: f32,
    world_uy: f32,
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
    /// Exact Pocky 3D Floating, Opening, Page-Turning, Movable & Resizable Recipe Book state!
    book_tab: u8,
    book_page: usize,
    book_selected: usize,
    book_wanted: bool,
    book_open_anim: f32, // 0.0 (shut) -> 1.0 (open) over 0.31s
    book_flip: f32,      // 0.0 -> 1.0 over 0.40s during 3D page turn
    book_flip_way: i8,   // +1 forward, -1 backward
    book_flip_from_page: usize,
    // Persistent user-chosen 3D placement (`RecipeBook.java::kept`)
    book_size: f32,      // 0.75..1.60 (default 1.0)
    book_off_x: f32,     // blocks along book right axis
    book_off_y: f32,     // blocks along book up axis
    book_dist: f32,      // 0.65..1.45 (default 1.0)
    book_tilt: f32,      // -25..+25 deg (default 0.0)
    book_hold: Option<BookHold>,
    book_held_anim: f32,
    book_rise_x: f32,
    book_rise_y: f32,
    book_hover: BookHover,
    book_filter_craftable: bool,
    book_searching: bool,
    book_query: String,
    /// Skillet handle hover state (triggers crisp white 3D outline in `render3d.rs`)
    handle_hovered: bool,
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
            book_wanted: true,
            book_open_anim: 0.0,
            book_flip: 1.0,
            book_flip_way: 1,
            book_flip_from_page: 0,
            book_size: 1.0,
            book_off_x: 0.0,
            book_off_y: 0.0,
            book_dist: 1.0,
            book_tilt: 0.0,
            book_hold: None,
            book_held_anim: 0.0,
            book_rise_x: 0.0,
            book_rise_y: 0.0,
            book_hover: BookHover::default(),
            book_filter_craftable: false,
            book_searching: false,
            book_query: String::new(),
            handle_hovered: false,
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

pub(crate) fn book_render_snapshot(pos: [i32; 3]) -> Option<BookRenderSnap> {
    let s = state();
    if s.focused != Some(pos) {
        return None;
    }
    let st = s.stations.get(&pos)?;
    let recipes = filtered_recipes(s.book_tab, &s.bar_items, s.book_filter_craftable, &s.book_query);
    let total_pages = recipes.len().div_ceil(12).max(1);
    let page = s.book_page.min(total_pages - 1);
    let selected_idx = s.book_selected.min(recipes.len().saturating_sub(1));
    let stars_f = st.stir_stars_x100 as f32 / 100.0;
    let full_stars = (stars_f + 1e-4).floor() as u8;
    let appear = ((s.cam_blend - 0.25) / 0.75).clamp(0.0, 1.0);
    let appear = appear * appear * (3.0 - 2.0 * appear);
    Some(BookRenderSnap {
        kind: st.kind,
        appear,
        open: s.book_open_anim,
        flip: s.book_flip,
        flip_way: s.book_flip_way,
        flip_from_page: s.book_flip_from_page.min(total_pages - 1),
        user_size: s.book_size,
        off_x: s.book_off_x,
        off_y: s.book_off_y,
        user_dist: s.book_dist,
        user_tilt: s.book_tilt,
        held: s.book_held_anim,
        rise_x: s.book_rise_x,
        rise_y: s.book_rise_y,
        book_tab: s.book_tab,
        page,
        selected_idx,
        full_stars,
        filter_craftable: s.book_filter_craftable,
        searching: s.book_searching,
        search_query: s.book_query.clone(),
        clock_s: s.started_at.elapsed().as_secs_f32(),
        recipes,
        bar_ids: s.bar_items.iter().map(|e| e.id.clone()).collect(),
        hovered_grid: s.book_hover.grid_slot,
        hovered_foot: s.book_hover.foot_side,
        hovered_board_tab: s.book_hover.board_tab,
        hovered_filter: s.book_hover.filter,
        hovered_search: s.book_hover.search,
        hovered_ribbon: s.book_hover.ribbon,
    })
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
        s.book_wanted = true;
        s.book_open_anim = 0.0;
        s.book_flip = 1.0;
        s.book_hold = None;
        s.book_held_anim = 0.0;
        s.book_rise_x = 0.0;
        s.book_rise_y = 0.0;
        s.book_hover = BookHover::default();
        s.book_searching = false;
        s.book_query.clear();
        s.handle_hovered = false;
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

/// Intersect screen mouse ray with the exact 3D tilted plane of the floating Recipe Book!
/// Returns `(world_rx, world_uy, bx, by, ux, uy)` where:
/// - `(world_rx, world_uy)` = unscaled offset in blocks along book `(right, up)` (for drag-move!),
/// - `(bx, by)` = scaled book-model coords (`bx in -PAGE_W..+PAGE_W`, `by in -PAGE_H/2..+PAGE_H/2`),
/// - `(ux, uy)` = Pocky page units (`ux in 0..144`, `uy in -14..96`).
fn ray_on_book_plane(s: &ClientState, st: &StationSync) -> Option<(f32, f32, f32, f32, f32, f32)> {
    let [w, h] = s.last_size;
    if w <= 1.0 || h <= 1.0 {
        return None;
    }
    let aspect = (w / h) as f64;
    let half_tan = ((s.cur_cam_fov as f64) * 0.5).to_radians().tan();
    let ndc_x = (2.0 * (s.mouse[0] as f64) / (w as f64)) - 1.0;
    let ndc_y = 1.0 - (2.0 * (s.mouse[1] as f64) / (h as f64));

    let yaw = (s.cur_cam_yaw as f64).to_radians();
    let pitch = (s.cur_cam_pitch as f64).to_radians();
    let fwd = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
    let right_raw = [-fwd[2], 0.0, fwd[0]];
    let rl = (right_raw[0] * right_raw[0] + right_raw[2] * right_raw[2]).sqrt().max(1e-6);
    let right = [right_raw[0] / rl, 0.0, right_raw[2] / rl];
    let up = [
        right[1] * fwd[2] - right[2] * fwd[1],
        right[2] * fwd[0] - right[0] * fwd[2],
        right[0] * fwd[1] - right[1] * fwd[0],
    ];
    let ray = [
        fwd[0] + right[0] * (ndc_x * aspect * half_tan) + up[0] * (ndc_y * half_tan),
        fwd[1] + right[1] * (ndc_x * aspect * half_tan) + up[1] * (ndc_y * half_tan),
        fwd[2] + right[2] * (ndc_x * aspect * half_tan) + up[2] * (ndc_y * half_tan),
    ];

    let wf = book3d::world_frame(
        [st.x, st.y, st.z],
        st.kind,
        st.facing,
        s.book_size,
        s.book_off_x,
        s.book_off_y,
        s.book_dist,
        s.book_tilt,
        s.book_held_anim,
    );
    let denom = ray[0] * wf.normal[0] + ray[1] * wf.normal[1] + ray[2] * wf.normal[2];
    if denom.abs() < 1e-5 {
        return None;
    }
    let to_o = [
        wf.origin[0] - s.cur_cam_pos[0],
        wf.origin[1] - s.cur_cam_pos[1],
        wf.origin[2] - s.cur_cam_pos[2],
    ];
    let t = (to_o[0] * wf.normal[0] + to_o[1] * wf.normal[1] + to_o[2] * wf.normal[2]) / denom;
    if t <= 0.0 || t > 16.0 {
        return None;
    }
    let hit = [
        s.cur_cam_pos[0] + ray[0] * t - wf.origin[0],
        s.cur_cam_pos[1] + ray[1] * t - wf.origin[1],
        s.cur_cam_pos[2] + ray[2] * t - wf.origin[2],
    ];
    let world_rx = (hit[0] * wf.right[0] + hit[1] * wf.right[1] + hit[2] * wf.right[2]) as f32;
    let world_uy = (hit[0] * wf.up[0] + hit[1] * wf.up[1] + hit[2] * wf.up[2]) as f32;
    let bx = (world_rx as f64 / wf.scale) as f32;
    let by = (world_uy as f64 / wf.scale) as f32;
    let ux = (bx + book3d::PAGE_W) / book3d::UNIT;
    let uy = (book3d::PAGE_H * 0.5 - by) / book3d::UNIT;
    Some((world_rx, world_uy, bx, by, ux, uy))
}

fn compute_book_hover(s: &ClientState, st: &StationSync) -> BookHover {
    let mut hv = BookHover::default();
    let Some((world_rx, world_uy, bx, by, ux, uy)) = ray_on_book_plane(s, st) else {
        return hv;
    };
    hv.world_rx = world_rx;
    hv.world_uy = world_uy;
    hv.ux = ux;
    hv.uy = uy;

    if !s.book_wanted {
        if bx.abs() <= book3d::PAGE_W * 0.72 && by.abs() <= book3d::PAGE_H * 0.65 {
            hv.on_closed = true;
            hv.on_book = true;
        }
        return hv;
    }
    if s.book_open_anim < 0.75 {
        return hv;
    }

    // Overall 3D book cover + tabs bounding area
    let on_cover = ux >= -12.0 && ux <= 156.0 && uy >= -book3d::TAB_HIGH - 4.0 && uy <= 108.0;
    if !on_cover {
        return hv;
    }
    hv.on_book = true;

    let recipes = filtered_recipes(s.book_tab, &s.bar_items, s.book_filter_craftable, &s.book_query);
    let total_pages = recipes.len().div_ceil(12).max(1);
    let page = s.book_page.min(total_pages - 1);
    let page_len = recipes.len().saturating_sub(page * 12).min(12);

    // 1. Red bookmark ribbon (closes book, exact `RecipeBook.java`)
    let rx_rel = ux - book3d::UNITS_WIDE;
    if rx_rel >= book3d::RIBBON_X - 2.0
        && rx_rel <= book3d::RIBBON_X + book3d::RIBBON_W + 2.0
        && uy >= -2.5
        && uy <= book3d::RIBBON_H + 2.0
    {
        hv.ribbon = true;
        return hv;
    }

    // 2. Top-right brass corner (resizes 3D book + 5° corner lift!)
    if ux >= 140.0 && ux <= 156.0 && uy >= -10.0 && uy <= 14.0 {
        hv.on_corner = true;
        hv.on_nothing = true;
        return hv;
    }

    // 3. Top-right Filter & Search tabs
    if uy >= -book3d::TAB_HIGH - 1.0 && uy < 0.0 {
        if rx_rel >= book3d::FILTER_X && rx_rel <= book3d::FILTER_X + book3d::TAB_WIDE {
            hv.filter = true;
            return hv;
        }
        if rx_rel >= book3d::SEARCH_X && rx_rel <= book3d::SEARCH_X + book3d::TAB_WIDE {
            hv.search = true;
            return hv;
        }
        if s.book_searching && ux >= 2.0 && ux <= 70.0 && uy >= -book3d::SLIP_HIGH - 1.0 {
            hv.slip = true;
            return hv;
        }
        if !s.book_searching && st.kind == KIND_BOARD {
            if ux >= book3d::GRID_X && ux <= book3d::GRID_X + book3d::TAB_WIDE {
                hv.board_tab = Some(0);
                return hv;
            }
            if ux >= book3d::GRID_X + book3d::TAB_PITCH
                && ux <= book3d::GRID_X + book3d::TAB_PITCH + book3d::TAB_WIDE
            {
                hv.board_tab = Some(1);
                return hv;
            }
        }
    }

    // 4. Left page 3×4 recipe grid
    if ux >= book3d::GRID_X && ux < book3d::GRID_X + 3.0 * book3d::PITCH && uy >= book3d::GRID_Y && uy < book3d::GRID_Y + 4.0 * book3d::PITCH {
        let col = ((ux - book3d::GRID_X) / book3d::PITCH) as usize;
        let row = ((uy - book3d::GRID_Y) / book3d::PITCH) as usize;
        let in_x = (ux - book3d::GRID_X) - col as f32 * book3d::PITCH;
        let in_y = (uy - book3d::GRID_Y) - row as f32 * book3d::PITCH;
        let slot = row * 3 + col;
        if col < 3 && row < 4 && in_x <= book3d::WELL_SIZE && in_y <= book3d::WELL_SIZE && slot < page_len {
            hv.grid_slot = Some(slot);
            return hv;
        }
    }

    // 5. Left page footer (`<` / `>`, exact `RecipeBook.java::footSide`)
    if total_pages > 1 && ux >= 0.0 && ux < book3d::UNITS_WIDE && uy >= book3d::FOOT_TOP && uy <= book3d::UNITS_HIGH {
        hv.foot_side = if ux < book3d::FOOT_MIDDLE { -1 } else { 1 };
        return hv;
    }

    // 6. Right page dish header & ingredient wells
    if rx_rel >= 6.0 && rx_rel <= book3d::UNITS_WIDE - 3.0 && uy >= 4.0 && uy <= 78.0 {
        let sel_idx = s.book_selected.min(recipes.len().saturating_sub(1));
        if let Some((rec, _)) = recipes.get(sel_idx) {
            if uy >= 4.0 && uy <= 24.0 {
                hv.on_right_dish = true;
                return hv;
            }
            let rw = book3d::UNITS_WIDE - 9.0;
            let ty_base = if st.kind == KIND_POT { 42.2 } else { 35.2 };
            let cnt = rec.ingredients.len().min(6);
            for i in 0..cnt {
                let col = (i % 3) as f32;
                let row = (i / 3) as f32;
                let row_n = if i < 3 { cnt.min(3) } else { cnt.saturating_sub(3).min(3) } as f32;
                let pitch = 17.5f32;
                let ix = 6.0 + (rw - row_n * pitch) * 0.5 + col * pitch;
                let iy = ty_base + row * 17.5;
                if rx_rel >= ix && rx_rel <= ix + 16.0 && uy >= iy && uy <= iy + 16.0 {
                    hv.right_ing = Some(i);
                    return hv;
                }
            }
        }
    }

    // Anywhere else on the 3D book cover/margins -> drag to move or right-click to reset!
    hv.on_nothing = true;
    hv
}

fn trigger_book_flip(s: &mut ClientState, delta: i32, wrap: bool) {
    let recipes = filtered_recipes(s.book_tab, &s.bar_items, s.book_filter_craftable, &s.book_query);
    let total_pages = recipes.len().div_ceil(12).max(1);
    if total_pages <= 1 {
        return;
    }
    let cur = s.book_page.min(total_pages - 1) as i32;
    let next = if wrap {
        (cur + delta).rem_euclid(total_pages as i32) as usize
    } else {
        (cur + delta).clamp(0, total_pages as i32 - 1) as usize
    };
    if next != s.book_page {
        s.book_flip_from_page = s.book_page;
        s.book_page = next;
        s.book_flip_way = if delta >= 0 { 1 } else { -1 };
        s.book_flip = 0.0;
    }
}

fn apply_book_hold(s: &mut ClientState, st: &StationSync) {
    let Some(hold) = s.book_hold else { return };
    // Compute pointer against the START plane so moving doesn't feedback-oscillate!
    let tmp_off_x = s.book_off_x;
    let tmp_off_y = s.book_off_y;
    let tmp_size = s.book_size;
    s.book_off_x = hold.start_off_x;
    s.book_off_y = hold.start_off_y;
    s.book_size = hold.start_size;
    let ray_hit = ray_on_book_plane(s, st);
    s.book_off_x = tmp_off_x;
    s.book_off_y = tmp_off_y;
    s.book_size = tmp_size;

    if let Some((wrx, wuy, _, _, _, _)) = ray_hit {
        match hold.kind {
            BookHoldKind::Move => {
                s.book_off_x = (hold.start_off_x + (wrx - hold.start_rx)).clamp(-0.65, 1.45);
                s.book_off_y = (hold.start_off_y + (wuy - hold.start_uy)).clamp(-0.55, 0.55);
            }
            BookHoldKind::Resize => {
                let start_d = hold.start_rx.hypot(hold.start_uy).max(0.08);
                let cur_d = wrx.hypot(wuy).max(0.08);
                s.book_size = (hold.start_size * (cur_d / start_d)).clamp(0.75, 1.60);
            }
        }
    }
}

/// Update continuous physics each frame: exact `PotBehavior.moveSpoon`, `BoardBehavior` live knife aim,
/// `SkilletBehavior` toss flight arc, and `RecipeBook` 3D cover opening, 3D page turning, and drag-move/resize!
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

    // 3. Skillet handle hover detection + Skillet & Stove airborne flip arc progression
    if st.kind == KIND_SKILLET {
        let plane_y = st.y as f64 + 2.0 / 16.0;
        s.handle_hovered = cursor_on_station_plane(s, &st, plane_y)
            .is_some_and(|[lx, lz]| lx.abs() <= 2.6 && (6.0..=20.0).contains(&lz));
    } else {
        s.handle_hovered = false;
    }

    // 4. Exact `RecipeBook.java` 3D book opening, 3D page turning, drag-to-move, corner-drag-to-resize & corner-rise tilt!
    let open_target = if s.book_wanted && s.cam_blend >= 0.72 { 1.0f32 } else { 0.0f32 };
    let open_step = dt / 0.31; // exact `OPEN_TIME = 0.31s`
    if s.book_open_anim < open_target {
        s.book_open_anim = (s.book_open_anim + open_step).min(open_target);
    } else if s.book_open_anim > open_target {
        s.book_open_anim = (s.book_open_anim - open_step).max(open_target);
    }
    if s.book_flip < 1.0 {
        s.book_flip = (s.book_flip + dt / 0.40).min(1.0); // exact `FLIP_TIME = 0.40s`
    }

    // Update 3D book hover & active drag (move / corner resize)
    apply_book_hold(s, &st);
    s.book_hover = compute_book_hover(s, &st);

    let step = (dt * 14.0).min(1.0);
    s.book_held_anim += ((if s.book_hold.is_some() { 1.0 } else { 0.0 }) - s.book_held_anim) * step;
    let want_rise = matches!(s.book_hold, Some(BookHold { kind: BookHoldKind::Resize, .. }))
        || (s.book_hold.is_none() && s.book_hover.on_corner);
    s.book_rise_x += ((if want_rise { 1.0 } else { 0.0 }) - s.book_rise_x) * step;
    s.book_rise_y += ((if want_rise { 1.0 } else { 0.0 }) - s.book_rise_y) * step;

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

    // Exact Pocky scene JSON camera poses (`cooking_pot.json`, `cutting_board.json`, `skillet.json`, `stove.json`).
    // CRITICAL (`skillet.json` line 3): Skillet faces the way its placer looked, so its handle extends to +Z
    // (toward the cook) — camera stands on the HANDLE SIDE (`[8, 40, 50]` looking at `[8, 1, 14]`)!
    let (target_pos, target_yaw, target_pitch) = if st.kind == KIND_SKILLET {
        // Handle direction in world space (blockstates/skillet.json: north=+Z, east=-X, south=-Z, west=+X)
        let (hx, hz, yaw_deg) = match st.facing {
            0 => (0.0, 1.0, 180.0f32),
            1 => (-1.0, 0.0, -90.0f32),
            2 => (0.0, -1.0, 0.0f32),
            _ => (1.0, 0.0, 90.0f32),
        };
        let cam_dist: f64 = 42.0 / 16.0; // (50 - 8) / 16
        let tgt_dist: f64 = 6.0 / 16.0; // (14 - 8) / 16
        let dist_up: f64 = 40.0 / 16.0;
        let target_y: f64 = 1.0 / 16.0;
        let pitch_deg = (dist_up - target_y).atan2(cam_dist - tgt_dist).to_degrees() as f32;
        (
            [
                st.x as f64 + 0.5 + hx * cam_dist,
                st.y as f64 + dist_up,
                st.z as f64 + 0.5 + hz * cam_dist,
            ],
            yaw_deg,
            pitch_deg,
        )
    } else {
        let (fx, fz, yaw_deg) = match st.facing {
            0 => (0.0, -1.0, 0.0f32),
            1 => (1.0, 0.0, 90.0f32),
            2 => (0.0, 1.0, 180.0f32),
            _ => (-1.0, 0.0, -90.0f32),
        };
        let (dist_front, dist_up, target_y): (f64, f64, f64) = match st.kind {
            KIND_POT => (1.8125, 2.5625, 6.5 / 16.0),
            KIND_BOARD => (1.8125, 2.21875, 1.0 / 16.0),
            KIND_STOVE => (1.8125, 3.15625, 1.0),
            _ => (1.8125, 2.80, 1.0),
        };
        let pitch_deg = (dist_up - target_y).atan2(dist_front).to_degrees() as f32;
        (
            [
                st.x as f64 + 0.5 + fx * dist_front,
                st.y as f64 + dist_up,
                st.z as f64 + 0.5 + fz * dist_front,
            ],
            yaw_deg,
            pitch_deg,
        )
    };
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
    let (stations, focused, over_mark, handle_hovered) = {
        let s = state();
        (
            s.stations.values().cloned().collect::<Vec<_>>(),
            s.focused,
            s.knife_over_mark,
            s.handle_hovered,
        )
    };
    render3d::draw_stations(draw, camera, &stations, focused, over_mark, handle_hovered);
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
                cook_secs: dishes::pot_cook_secs(r.result),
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
                    cook_secs: 0,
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
                cook_secs: 0,
            })
            .collect(),
        _ => FRY_RECIPES
            .iter()
            .map(|r| BookRecipe {
                result_id: r.result.to_owned(),
                label: r.label.to_owned(),
                ingredients: vec![r.input.to_owned()],
                container: String::new(),
                cook_secs: 4, // exact `SkilletCooking`: 600*0.2 / 1.5 = 80t = 4 s!
            })
            .collect(),
    }
}

fn can_craft_recipe(rec: &BookRecipe, bar: &[InvEntry]) -> bool {
    !rec.ingredients.is_empty() && rec.ingredients.iter().all(|ing| bar.iter().any(|e| e.id == *ing))
}

fn filtered_recipes(
    tab: u8,
    bar: &[InvEntry],
    only_craftable: bool,
    query: &str,
) -> Vec<(BookRecipe, bool)> {
    let q = query.trim().to_lowercase();
    let mut list: Vec<(BookRecipe, bool)> = recipes_for_tab(tab)
        .into_iter()
        .map(|r| {
            let ready = can_craft_recipe(&r, bar);
            (r, ready)
        })
        .filter(|(r, ready)| {
            if only_craftable && !*ready {
                return false;
            }
            if !q.is_empty() {
                let hay = format!("{} {}", r.label, r.result_id).to_lowercase();
                if !hay.contains(&q) {
                    return false;
                }
            }
            true
        })
        .collect();
    list.sort_by_key(|(_, ready)| !*ready);
    list
}

struct Layout {
    bar_slots: Vec<[f32; 4]>,
    center_zone: [f32; 4],
}

fn compute_layout(size: [f32; 2], bar_len: usize) -> Layout {
    let [w, h] = size;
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

    let cz_w = (w * 0.62).clamp(160.0, 420.0);
    let cz_h = (h * 0.72).clamp(140.0, 320.0);
    let center_zone = [(w - cz_w) * 0.50, (h - cz_h) * 0.45, cz_w, cz_h];

    Layout {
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

    let (
        book_tab,
        book_page,
        book_selected,
        book_hover,
        filter_craftable,
        searching,
        search_query,
        bar_items,
        carried_slot,
        knife_visible,
        rewards,
    ) = {
        let s = state();
        (
            s.book_tab,
            s.book_page,
            s.book_selected,
            s.book_hover,
            s.book_filter_craftable,
            s.book_searching,
            s.book_query.clone(),
            s.bar_items.clone(),
            s.carried_slot,
            s.knife_visible,
            s.rewards.clone(),
        )
    };
    let lay = compute_layout(size, bar_items.len());
    let recipes = filtered_recipes(book_tab, &bar_items, filter_craftable, &search_query);
    let total_pages = recipes.len().div_ceil(12).max(1);
    let page = book_page.min(total_pages - 1);
    let sel_idx = book_selected.min(recipes.len().saturating_sub(1));
    let stars_f = st.stir_stars_x100 as f32 / 100.0;

    // 3D Recipe Book hover tooltip (the Recipe Book itself is rendered 100% in 3D world space by `book3d::draw_book`!)
    let mut hover_tip: Option<String> = None;
    if book_hover.on_closed {
        hover_tip = Some("Open Recipe Book".to_owned());
    } else if book_hover.ribbon {
        hover_tip = Some("Close Book".to_owned());
    } else if book_hover.filter {
        hover_tip = Some(if filter_craftable {
            "Showing what you can make".to_owned()
        } else {
            "Showing all".to_owned()
        });
    } else if book_hover.search {
        hover_tip = Some(if searching { "Clear search".to_owned() } else { "Search".to_owned() });
    } else if let Some(bt) = book_hover.board_tab {
        hover_tip = Some(if bt == 0 { "Dishes".to_owned() } else { "Cutting".to_owned() });
    } else if let Some(slot) = book_hover.grid_slot
        && let Some((rec, _)) = recipes.get(page * 12 + slot)
    {
        hover_tip = Some(rec.label.clone());
    } else if book_hover.on_right_dish
        && let Some((rec, _)) = recipes.get(sel_idx)
    {
        hover_tip = Some(rec.label.clone());
    } else if let Some(ii) = book_hover.right_ing
        && let Some((rec, _)) = recipes.get(sel_idx)
        && let Some(ing_id) = rec.ingredients.get(ii)
    {
        hover_tip = Some(dishes::pretty_name(ing_id));
    } else if book_hover.on_corner {
        hover_tip = Some("Drag corner to resize".to_owned());
    }

    // ── 3. Exact `PotBehavior` Diegetic Cooking Badge TO THE RIGHT OF THE POT (stars + dish icon + progress bar + tooltip!) ──
    if st.kind == KIND_POT && (!st.preview_id.is_empty() || st.meal_count > 0) {
        let badge_w = 34.0f32;
        let badge_h = 36.0f32;
        let px = (size[0] * 0.68).min(size[0] - badge_w - 22.0);
        let py = (size[1] * 0.25).max(16.0);
        let badge_rect = [px, py, badge_w, badge_h];
        d.fill(badge_rect, PLATE_COLOR);
        // 3 live StirSkill stars across top (middle star stands 1px higher, exact `PotBehavior.java:99`)
        for i in 0..3u8 {
            let lit = stars_f >= (i as f32) + 0.99;
            let earning = !lit && stars_f > (i as f32) + 0.25;
            let col = if lit {
                STAR_OPEN
            } else if earning {
                0x99D08A1E
            } else {
                0x45FFF2DC
            };
            let sy = if i == 1 { py + 0.5 } else { py + 1.5 };
            d.text_scaled("★", [px + 5.0 + i as f32 * 8.5, sy], col, false, 0.72);
        }
        // Dish icon
        let show_id = if !st.meal_id.is_empty() {
            &st.meal_id
        } else {
            &st.preview_id
        };
        draw_item_id_tinted(h, d, show_id, [px + 9.0, py + 11.0], 16.0, None);
        if st.meal_count > 0 {
            let cnt = format!("x{}", st.meal_count);
            d.text_scaled(&cnt, [px + 20.0, py + 20.0], 0xFFFFFFFF, true, 0.65);
            if !st.container_id.is_empty() {
                draw_item_id_tinted(h, d, &st.container_id, [px + badge_w + 3.0, py + 12.0], 14.0, None);
            }
        }
        // Golden progress bar underneath (or unlit red dot if not heated!)
        let bar_x = px + 5.0;
        let bar_y = py + 30.0;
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
        if hit(badge_rect, mouse) {
            let n = st.meal_count.max(1);
            hover_tip = Some(format!("{n} x {}", dishes::pretty_name(show_id)));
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
    let recipes = filtered_recipes(s.book_tab, &s.bar_items, s.book_filter_craftable, &s.book_query);
    let total_pages = recipes.len().div_ceil(12).max(1);
    let page = s.book_page.min(total_pages - 1);
    let hv = compute_book_hover(&s, &st);
    s.book_hover = hv;

    // 1. REAL 3D Recipe Book ray-plane interactions (open/close ribbon, 3D page flip, tabs, filter, search,
    //    recipe pick/fill, drag-to-move, top-right corner drag-to-resize, right-click reset!)
    if hv.on_book {
        if hv.on_closed && button == 0 {
            s.book_wanted = true;
            return true;
        }
        if hv.ribbon && button == 0 {
            s.book_wanted = !s.book_wanted;
            s.book_searching = false;
            return true;
        }
        if hv.filter && button == 0 {
            s.book_filter_craftable = !s.book_filter_craftable;
            s.book_flip_from_page = s.book_page;
            s.book_page = 0;
            s.book_selected = 0;
            s.book_flip_way = 1;
            s.book_flip = 0.0;
            return true;
        }
        if hv.search && button == 0 {
            s.book_searching = !s.book_searching;
            if !s.book_searching {
                s.book_query.clear();
            }
            s.book_page = 0;
            s.book_selected = 0;
            return true;
        }
        if hv.slip && button == 0 {
            return true;
        }
        if let Some(bt) = hv.board_tab && button == 0 {
            s.book_tab = if bt == 0 { 1 } else { 2 };
            s.book_page = 0;
            s.book_selected = 0;
            return true;
        }
        if let Some(slot) = hv.grid_slot && button == 0 {
            let idx = page * 12 + slot;
            let was_sel = idx == s.book_selected;
            s.book_selected = idx;
            if was_sel && let Some((rec, _)) = recipes.get(idx) {
                push_action(&mut s, st.kind, pos, OP_FILL_RECIPE, 0, 0, 0, 0.0, rec.result_id.clone());
            }
            return true;
        }
        if hv.foot_side != 0 && button == 0 {
            trigger_book_flip(&mut s, hv.foot_side as i32, true);
            return true;
        }
        if (hv.on_right_dish || hv.right_ing.is_some()) && button == 0 {
            if let Some((rec, _)) = recipes.get(s.book_selected.min(recipes.len().saturating_sub(1))) {
                push_action(&mut s, st.kind, pos, OP_FILL_RECIPE, 0, 0, 0, 0.0, rec.result_id.clone());
            }
            return true;
        }
        if hv.on_nothing {
            if button == 1 {
                // Exact `RecipeBook.java::take(1)`: right-click on book margin resets position, size, distance & tilt!
                s.book_size = 1.0;
                s.book_off_x = 0.0;
                s.book_off_y = 0.0;
                s.book_dist = 1.0;
                s.book_tilt = 0.0;
                return true;
            }
            if button == 0 {
                // Exact `RecipeBook.java::take(0)`: grab top-right corner to resize, or rest of book to drag-move in 3D!
                s.book_hold = Some(BookHold {
                    kind: if hv.on_corner { BookHoldKind::Resize } else { BookHoldKind::Move },
                    start_rx: hv.world_rx,
                    start_uy: hv.world_uy,
                    start_off_x: s.book_off_x,
                    start_off_y: s.book_off_y,
                    start_size: s.book_size,
                });
                return true;
            }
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
                        // Auto-free hand when placing a cuttable item onto an empty board so the translucent offered knife appears immediately (`vid_java 01:35`)!
                        let will_cut = st.items.is_empty() && dishes::find_cut(&carried.id).is_some();
                        push_action(&mut s, KIND_BOARD, pos, OP_ADD_INV_SLOT, cslot as u16, 0, 0, 0.0, String::new());
                        if will_cut {
                            s.carried_slot = None;
                        }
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
                    let is_one_sided_egg = st.items.first().is_some_and(|id| id == "minecraft:egg");
                    if st.fry_ready {
                        push_action(&mut s, KIND_SKILLET, pos, OP_TOSS_OR_TAKE, 0, 0, 0, 0.0, String::new());
                    } else if !st.items.is_empty() && !is_one_sided_egg {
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
                        && let Some(item_id) = st.items.get(spot).filter(|id| !id.is_empty())
                    {
                        let is_ready = (st.stove_ready & (1 << spot)) != 0;
                        let is_egg = item_id == "minecraft:egg";
                        if is_ready || (!is_egg && clock - s.local_stove_flip_at[spot] >= 0.35) {
                            if !is_ready {
                                s.stove_flip_age[spot] = 0.0;
                                s.local_stove_flip_at[spot] = clock;
                            }
                            push_action(&mut s, KIND_STOVE, pos, OP_TOSS_OR_TAKE, spot as u16, 0, 0, 0.0, String::new());
                        }
                    } else if let Some(spot) = (0..6).find(|&i| st.items.get(i).is_some_and(|id| !id.is_empty())) {
                        let is_ready = (st.stove_ready & (1 << spot)) != 0;
                        let is_egg = st.items.get(spot).is_some_and(|id| id == "minecraft:egg");
                        if is_ready || (!is_egg && clock - s.local_stove_flip_at[spot] >= 0.35) {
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
    if s.book_hold.is_some() {
        apply_book_hold(&mut s, &st);
        return true;
    }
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
    s.book_hold = None;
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
    if s.book_hold.is_some() {
        // Exact `RecipeBook.java::scroll`: while holding the 3D book, scroll wheel pushes it closer/farther!
        let notch = if dy > 0.0 { 1.0f32 } else { -1.0f32 };
        s.book_dist = (s.book_dist - notch * 0.05).clamp(0.65, 1.45);
        return true;
    }
    trigger_book_flip(&mut s, if dy < 0.0 { 1 } else { -1 }, false);
    true
}

pub(crate) fn key_pressed(h: &dyn ClientHost, key: &str) -> bool {
    if !active(h) {
        return false;
    }
    let mut s = state();
    let k = key.to_ascii_lowercase();
    let k = k.strip_prefix("key.keyboard.").unwrap_or(&k);
    if s.book_searching {
        match k {
            "escape" | "esc" => {
                s.book_searching = false;
                s.book_query.clear();
                s.book_page = 0;
                s.book_selected = 0;
                return true;
            }
            "backspace" => {
                s.book_query.pop();
                s.book_page = 0;
                s.book_selected = 0;
                return true;
            }
            "enter" | "return" | "kp_enter" => {
                s.book_searching = false;
                return true;
            }
            _ => return true,
        }
    }
    match k {
        "left" | "arrowleft" | "arrow_left" | "pageup" | "page_up" | "page.up" => {
            trigger_book_flip(&mut s, -1, false);
            true
        }
        "right" | "arrowright" | "arrow_right" | "pagedown" | "page_down" | "page.down" => {
            trigger_book_flip(&mut s, 1, false);
            true
        }
        _ => false,
    }
}

pub(crate) fn char_typed(h: &dyn ClientHost, c: char) -> bool {
    if !active(h) {
        return false;
    }
    let mut s = state();
    if !s.book_searching {
        return false;
    }
    if !c.is_control() && s.book_query.len() < 32 {
        s.book_query.push(c);
        s.book_page = 0;
        s.book_selected = 0;
    }
    true
}
