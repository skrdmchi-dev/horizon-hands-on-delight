//! Client-side Diegetic Station UI for Hands-On Delight (1:1 parity with Pocky's MIT original).
//! - Exact Pocky overhead 3D camera framing (`Hooks::camera_pose` + `Hooks::compute_fov`)
//! - Hides vanilla HUD (`Hooks::gui_layer_pre`), hand (`render_hand`), and backdrop (`screen_transparent_background`)
//! - Authentic MIT `recipe_book.png` + `recipe_book_paper.png` double-page cookbook with top tabs,
//!   dimmed uncraftable recipes (`0xFFB6A793`), clean wrapped right-page recipe details, `★★★ +X%`,
//!   red bookmark ribbon (clicking closes book/station), and zero overlap with the 3D station
//! - Bottom compact minimal filtered ingredient bar (`#8C1E140C` slots, crisp white counts, 2-row wrap)
//! - Interactive center 3D station zone (drag in circles to stir ladle, click to chop/flip/scoop)

use crate::dishes::{self, CUT_RECIPES, DISHES, FRY_RECIPES, POT_RECIPES};
use crate::net::{
    KIND_BOARD, KIND_POT, KIND_SKILLET, KIND_STOVE, OP_ADD_INV_SLOT, OP_CHOP, OP_CLOSE,
    OP_FILL_RECIPE, OP_FLIP_OR_TAKE, OP_POP_LAST, OP_SCOOP_MEAL, OP_STIR, StationAction,
    StationSync,
};
use crate::render3d;
use mod_api::{
    ClientHost, DrawContext, Identifier, ItemStack, ScreenView, Text, ToServer, WorldDrawContext,
};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

pub(crate) const SCREEN_ID: &str = "handson_delight";

/// Pocky's exact `RecipeBook.java` palette constants!
const INK: u32 = 0xFF4A3418;
const FADED_ICON: u32 = 0xFFB6A793;
const WELL_READY: u32 = 0x55E0A83C;
const WELL_PICKED: u32 = 0xFF8A5A2B;
const WELL_HOVER: u32 = 0x35D4BA8A;
const STAR_OPEN: u32 = 0xFFD08A1E;
const STAR_SHUT: u32 = 0x555A3C18;
const SLOT_BG: u32 = 0x8C1E140C;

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
    pub swirl: u16,
    pub heated: bool,
    pub broth_rgb: i32,
    pub is_focused: bool,
    pub spoon_angle: f64,
    pub spoon_radius: f64,
}

#[derive(Clone)]
struct InvEntry {
    slot: u32,
    id: String,
    stack: ItemStack,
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
    book_tab: u8, // 0=Pot, 1=Board Dishes, 2=Board Cuts, 3=Skillet
    book_page: usize,
    book_selected: usize,
    dragging_spoon: bool,
    spoon_angle: f64,
    spoon_radius: f64,
    last_stir_angle: Option<f64>,
    stir_accum: f64,
    last_stir_sent: Instant,
    chop_anim: f64,
    flip_anim: f64,
    started_at: Instant,
    bar_items: Vec<InvEntry>,
    last_size: [f32; 2],
    mouse: [f32; 2],
    outgoing: Vec<StationAction>,
    close_requested: bool,
    open_grace: u8,
}

impl Default for ClientState {
    fn default() -> Self {
        Self {
            stations: HashMap::new(),
            focused: None,
            pending_open: None,
            cam_blend: 0.0,
            start_cam_pos: None,
            start_cam_yaw: 0.0,
            start_cam_pitch: 0.0,
            book_tab: 0,
            book_page: 0,
            book_selected: 0,
            dragging_spoon: false,
            spoon_angle: 0.0,
            spoon_radius: 0.0,
            last_stir_angle: None,
            stir_accum: 0.0,
            last_stir_sent: Instant::now(),
            chop_anim: 0.0,
            flip_anim: 0.0,
            started_at: Instant::now(),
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
    Some(PotRenderSnap {
        items: st.items.clone(),
        meal_count: st.meal_count,
        cook_time: st.cook_time,
        cook_total: st.cook_total,
        swirl: st.swirl,
        heated: st.heated,
        broth_rgb: st.broth_rgb,
        is_focused: s.focused == Some(pos),
        spoon_angle: s.spoon_angle,
        spoon_radius: s.spoon_radius,
    })
}

pub(crate) fn board_chop_snapshot(pos: [i32; 3]) -> Option<(f64, u8, u8)> {
    let s = state();
    if s.focused != Some(pos) {
        return None;
    }
    let st = s.stations.get(&pos)?;
    if st.kind != KIND_BOARD {
        return None;
    }
    Some((s.chop_anim, st.chop_done, st.chop_total))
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
    s.stations.insert(pos, sync);
    if open {
        s.pending_open = Some(pos);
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
    s.dragging_spoon = false;
    s.spoon_radius = 0.0;
    s.last_stir_angle = None;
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
            recipe_id: String::new(),
        });
    }
}

fn queue_action(kind: u8, pos: [i32; 3], op: u8, arg: u16, recipe_id: String) {
    state().outgoing.push(StationAction {
        kind,
        x: pos[0],
        y: pos[1],
        z: pos[2],
        op,
        arg,
        recipe_id,
    });
}

pub(crate) fn client_tick(h: &mut dyn ClientHost) {
    if h.local_player().is_none() {
        let mut s = state();
        s.focused = None;
        s.pending_open = None;
        s.stations.clear();
        s.outgoing.clear();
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
            s.dragging_spoon = false;
            s.spoon_radius = 0.0;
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
    if s.chop_anim > 0.0 {
        s.chop_anim = (s.chop_anim - 0.18).max(0.0);
    }
    if s.flip_anim > 0.0 {
        s.flip_anim = (s.flip_anim - 0.12).max(0.0);
    }
    if !s.dragging_spoon && s.spoon_radius > 0.0 {
        s.spoon_radius = (s.spoon_radius - 0.015).max(0.0);
    }
}

/// Exact Pocky `diegesis/scenes/*.json` FOV smoothly blended with `cam_blend`.
pub(crate) fn compute_fov(h: &dyn ClientHost, degrees: &mut f32) {
    if !active(h) {
        return;
    }
    let s = state();
    let Some(pos) = s.focused else { return };
    let Some(st) = s.stations.get(&pos) else { return };
    let target_fov = match st.kind {
        KIND_POT => 32.0f32,
        KIND_BOARD => 34.0f32,
        KIND_SKILLET => 34.0f32,
        _ => 38.0f32,
    };
    let u = s.cam_blend.clamp(0.0, 1.0);
    let t = u * u * (3.0 - 2.0 * u);
    *degrees = *degrees + (target_fov - *degrees) * t;
}

/// Exact Pocky `diegesis/scenes/*.json` overhead camera framing!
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

    // Facing vector toward the front of the station block: 0=north(-z), 1=east(+x), 2=south(+z), 3=west(-x)
    let (fx, fz, target_yaw) = match st.facing {
        0 => (0.0, -1.0, 0.0f32),
        1 => (1.0, 0.0, 90.0f32),
        2 => (0.0, 1.0, 180.0f32),
        _ => (-1.0, 0.0, -90.0f32),
    };

    // Exact scene pixel coordinates from Pocky's `cooking_pot.json`, `cutting_board.json`, `skillet.json`!
    // Pot: pos [8, 41, -21], target [8, 6.5, 8] -> dist_front = 29/16 = 1.8125, dist_up = 41/16 = 2.5625, target_y = 6.5/16
    // Board: pos [8, 42, -16], target [8, 1.2, 8] -> dist_front = 1.50, dist_up = 2.60, target_y = 0.08
    // Skillet: pos [8, 40, -24], target [8, 1.5, 8] -> dist_front = 1.95, dist_up = 2.50, target_y = 0.10
    let (dist_front, dist_up, target_y): (f64, f64, f64) = match st.kind {
        KIND_POT => (1.8125, 2.5625, 6.5 / 16.0),
        KIND_BOARD => (1.50, 2.58, 1.5 / 16.0),
        KIND_SKILLET => (1.85, 2.48, 1.8 / 16.0),
        _ => (1.90, 2.80, 1.0),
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
}

pub(crate) fn draw_world(draw: &mut dyn WorldDrawContext, camera: [f64; 3]) {
    let (stations, time_s) = {
        let s = state();
        (
            s.stations.values().cloned().collect::<Vec<_>>(),
            s.started_at.elapsed().as_secs_f64(),
        )
    };
    render3d::draw_stations(draw, camera, &stations, time_s);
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
    if rec.ingredients.is_empty() {
        return false;
    }
    rec.ingredients
        .iter()
        .all(|ing| bar.iter().any(|e| e.id == *ing))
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
    // Compact authentic book size matching reference screenshots (ZERO overlap with center pot/board!)
    let bw = 132.0f32;
    let bh = 94.0f32;
    let bx = 10.0f32;
    let by = ((h - bh) * 0.48).max(24.0);
    let book = [bx, by, bw, bh];

    let mut tabs = [[0.0; 4]; 4];
    for i in 0..4 {
        tabs[i] = [bx + 3.0 + i as f32 * 16.0, by - 12.0, 15.0, 12.0];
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

    // Minimal bottom ingredient bar (wraps cleanly to 2 rows if > 9 items, matching reference!)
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
            if (size - 16.0).abs() < 0.5 {
                d.gui_draw_item_tinted(&stack, pos, None, argb);
            } else {
                // Draw at native 16px centered inside requested box so tinted icons match Pocky's crisp fade!
                let off = (size - 16.0) * 0.5;
                d.gui_draw_item_tinted(&stack, [pos[0] + off, pos[1] + off], None, argb);
            }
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

/// Draw the 1:1 Hands-On Delight Recipe Book + minimal bottom ingredient bar!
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
        st
    };

    let (book_tab, book_page, book_selected, bar_items) = {
        let s = state();
        (s.book_tab, s.book_page, s.book_selected, s.bar_items.clone())
    };
    let lay = compute_layout(size, bar_items.len());
    let recipes = sorted_recipes(book_tab, &bar_items);
    let per_page = 12usize;
    let total_pages = recipes.len().div_ceil(per_page).max(1);
    let page = book_page.min(total_pages - 1);
    let page_slice = &recipes[page * per_page..((page + 1) * per_page).min(recipes.len())];
    let sel_idx = book_selected.min(recipes.len().saturating_sub(1));
    let selected = recipes.get(sel_idx);

    let mut hover_tip: Option<String> = None;

    // ── 1. Top Paper Category Tabs (exact Pocky `BookTabs` look!) ──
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
            tr[1] += 2.0;
            tr[3] -= 2.0;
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
        draw_item_id_tinted(h, d, icon, [tr[0] + 2.5, tr[1] + 1.0], 10.0, None);
        if hit(tr, mouse) {
            hover_tip = Some((*tip).to_owned());
        }
    }

    // ── 2. Real MIT `recipe_book.png` Cover + Brass Corners + `recipe_book_paper.png` Pages ──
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
    d.sprite(
        "handson_delight:gui/recipe_book_paper",
        [0.0, 0.0, 72.0, 96.0],
        [bx, by, half_w, bh],
        None,
    );
    d.sprite(
        "handson_delight:gui/recipe_book_paper",
        [0.0, 0.0, 72.0, 96.0],
        [bx + half_w, by, half_w, bh],
        None,
    );
    // Center fold shadow
    d.fill([bx + half_w - 2.0, by, 4.0, bh], 0x285A3C18);
    d.fill([bx + half_w - 0.5, by, 1.0, bh], 0x55402610);

    // Real MIT red bookmark ribbon (`recipe_book_paper.png` [80, 0, 6, 13], lit at [88, 0, 6, 13] on hover!)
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

    // ── 3. Left Page: 3×4 Recipe Grid (craftable = full bright, uncraftable = Pocky `0xFFB6A793` faded!) ──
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

    // Page number + subtle arrows at bottom of left page
    if page > 0 {
        d.text_scaled("<", [lay.prev_btn[0] + 4.0, lay.prev_btn[1] + 2.0], 0xFF7B5B36, false, 0.8);
    }
    let page_txt = format!("{}", page + 1);
    let pw = d.text_width(&page_txt) * 0.78;
    d.text_scaled(&page_txt, [bx + half_w * 0.5 - pw * 0.5, by + bh - 12.0], INK, false, 0.78);
    if page + 1 < total_pages {
        d.text_scaled(">", [lay.next_btn[0] + 4.0, lay.next_btn[1] + 2.0], 0xFF7B5B36, false, 0.8);
    }

    // ── 4. Right Page: Clean Dish Icon, 2-line Title, ★★★ +X%, Clean Ingredients (NO green boxes!) ──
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

        // Pot stir stars + bonus % directly under title (matching `media_1798549107349_11360a61.jpg`!)
        if st.kind == KIND_POT {
            let pct = match st.stir_stars {
                3 => 50,
                2 => 25,
                1 => 10,
                _ => 0,
            };
            let star_w = 5.5f32;
            let pct_txt = format!(" +{pct}%");
            let total_w = star_w * 3.0 + d.text_width(&pct_txt) * 0.62;
            let mut sx = rx + ((rw - total_w) * 0.5).max(0.0);
            for i in 0..3u8 {
                let col = if i < st.stir_stars { STAR_OPEN } else { STAR_SHUT };
                d.text_scaled("★", [sx, ty], col, false, 0.62);
                sx += star_w;
            }
            d.text_scaled(&pct_txt, [sx, ty], INK, false, 0.62);
            ty += 8.5;
        } else {
            ty += 2.0;
        }

        // Clean ingredient grid (full bright if in inventory, Pocky faded `0xFFB6A793` if missing — NO green boxes!)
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

        // Foot container icon (e.g. bowl / knife) at bottom of right page
        if !rec.container.is_empty() {
            draw_item_id_tinted(h, d, &rec.container, [rx + (rw - 12.0) * 0.5, by + bh - 15.0], 12.0, None);
        }
    }

    // ── 5. Minimal Bottom Filtered Usable Ingredient Bar (exact `#8C1E140C` Pocky drawer!) ──
    if !bar_items.is_empty() {
        for (i, entry) in bar_items.iter().take(lay.bar_slots.len()).enumerate() {
            let sr = lay.bar_slots[i];
            let hov = hit(sr, mouse);
            d.fill(sr, if hov { 0xA8C8C4BE } else { SLOT_BG });
            let _ = d.item_stack(&entry.stack, [sr[0] + 1.0, sr[1] + 1.0], 16.0);
            if entry.stack.count() > 1 {
                let cnt = entry.stack.count().to_string();
                let cw = d.text_width(&cnt) * 0.78;
                d.text_scaled(&cnt, [sr[0] + sr[2] - cw - 0.5, sr[1] + sr[3] - 7.5], 0xFFFFFFFF, true, 0.78);
            }
            if hov {
                hover_tip = Some(h.hover_name(&entry.stack));
            }
        }
    }

    if let Some(tip) = hover_tip {
        let _ = d.gui_tooltip(&[Text::literal(tip)], [mouse[0] + 8.0, mouse[1] - 8.0]);
    }
}

pub(crate) fn mouse_pressed(h: &dyn ClientHost, screen: &ScreenView<'_>, button: i32) -> bool {
    if !active(h) {
        return false;
    }
    let mouse = screen.mouse;
    let (pos, kind, size, bar_items, book_tab, book_page, book_selected, meal_count) = {
        let s = state();
        let Some(pos) = s.focused else { return false };
        let Some(st) = s.stations.get(&pos) else { return false };
        (
            pos,
            st.kind,
            s.last_size,
            s.bar_items.clone(),
            s.book_tab,
            s.book_page,
            s.book_selected,
            st.meal_count,
        )
    };
    let lay = compute_layout(size, bar_items.len());
    let recipes = sorted_recipes(book_tab, &bar_items);
    let per_page = 12usize;
    let total_pages = recipes.len().div_ceil(per_page).max(1);
    let page = book_page.min(total_pages - 1);

    if button == 0 {
        // Red ribbon closes the station cleanly (exact Pocky behavior!)
        if hit(lay.ribbon_btn, mouse) {
            closing();
            state().close_requested = true;
            return true;
        }
        // Book category tabs
        for (i, tr) in lay.tabs.iter().enumerate() {
            if hit(*tr, mouse) {
                let mut s = state();
                s.book_tab = i as u8;
                s.book_page = 0;
                s.book_selected = 0;
                return true;
            }
        }
        if hit(lay.prev_btn, mouse) {
            state().book_page = page.saturating_sub(1);
            return true;
        }
        if hit(lay.next_btn, mouse) {
            state().book_page = (page + 1).min(total_pages - 1);
            return true;
        }
        // Recipe grid select (double-click or click already-selected fills ingredients!)
        let page_len = recipes.len().saturating_sub(page * per_page).min(per_page);
        for i in 0..page_len {
            if hit(lay.grid[i], mouse) {
                let idx = page * per_page + i;
                let was_sel = idx == book_selected;
                state().book_selected = idx;
                if was_sel && let Some((rec, _)) = recipes.get(idx) {
                    queue_action(kind, pos, OP_FILL_RECIPE, 0, rec.result_id.clone());
                }
                return true;
            }
        }
        // Click right page recipe area to fill ingredients directly
        if hit(lay.fill_btn, mouse) {
            if let Some((rec, _)) = recipes.get(book_selected.min(recipes.len().saturating_sub(1))) {
                queue_action(kind, pos, OP_FILL_RECIPE, 0, rec.result_id.clone());
            }
            return true;
        }
        // Bottom ingredient bar
        for (i, sr) in lay.bar_slots.iter().enumerate() {
            if hit(*sr, mouse) {
                if let Some(entry) = bar_items.get(i) {
                    if kind == KIND_BOARD && (dishes::is_knife(&entry.id) || dishes::is_axe(&entry.id)) {
                        state().chop_anim = 1.0;
                        queue_action(kind, pos, OP_CHOP, entry.slot as u16, String::new());
                    } else if kind == KIND_POT && meal_count > 0 && dishes::is_container(&entry.id) {
                        queue_action(kind, pos, OP_SCOOP_MEAL, entry.slot as u16, String::new());
                    } else {
                        queue_action(kind, pos, OP_ADD_INV_SLOT, entry.slot as u16, String::new());
                    }
                }
                return true;
            }
        }
    }

    // Center 3D Station Zone
    if hit(lay.center_zone, mouse) {
        if button == 1 {
            if kind == KIND_POT && meal_count > 0 {
                queue_action(kind, pos, OP_SCOOP_MEAL, u16::MAX, String::new());
            } else {
                queue_action(kind, pos, OP_POP_LAST, 0, String::new());
            }
            return true;
        }
        if button == 0 {
            match kind {
                KIND_POT => {
                    if meal_count > 0 {
                        queue_action(kind, pos, OP_SCOOP_MEAL, u16::MAX, String::new());
                    } else {
                        let cx = lay.center_zone[0] + lay.center_zone[2] * 0.5;
                        let cy = lay.center_zone[1] + lay.center_zone[3] * 0.5;
                        let ang = ((mouse[1] - cy) as f64).atan2((mouse[0] - cx) as f64);
                        {
                            let mut s = state();
                            s.dragging_spoon = true;
                            s.spoon_angle = ang;
                            s.spoon_radius = 0.08;
                            s.last_stir_angle = Some(ang);
                        }
                        queue_action(kind, pos, OP_STIR, 35, String::new());
                    }
                    return true;
                }
                KIND_BOARD => {
                    state().chop_anim = 1.0;
                    queue_action(kind, pos, OP_CHOP, u16::MAX, String::new());
                    return true;
                }
                KIND_SKILLET | KIND_STOVE => {
                    state().flip_anim = 1.0;
                    queue_action(kind, pos, OP_FLIP_OR_TAKE, 0, String::new());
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
    let send = {
        let mut s = state();
        s.mouse = mouse;
        if !s.dragging_spoon {
            return true;
        }
        let Some(pos) = s.focused else { return true };
        let Some(kind) = s.stations.get(&pos).map(|st| st.kind) else { return true };
        if kind != KIND_POT {
            return true;
        }
        let lay = compute_layout(s.last_size, s.bar_items.len());
        let cx = lay.center_zone[0] + lay.center_zone[2] * 0.5;
        let cy = lay.center_zone[1] + lay.center_zone[3] * 0.5;
        let ang = ((mouse[1] - cy) as f64).atan2((mouse[0] - cx) as f64);
        s.spoon_angle = ang;
        s.spoon_radius = 0.085;
        if let Some(prev) = s.last_stir_angle {
            let mut da = ang - prev;
            while da > std::f64::consts::PI {
                da -= std::f64::consts::TAU;
            }
            while da < -std::f64::consts::PI {
                da += std::f64::consts::TAU;
            }
            s.stir_accum += da.abs();
        }
        s.last_stir_angle = Some(ang);
        if s.stir_accum >= 0.35 && s.last_stir_sent.elapsed().as_millis() >= 110 {
            let amt = (s.stir_accum * 100.0).round().clamp(20.0, 200.0) as u16;
            s.stir_accum = 0.0;
            s.last_stir_sent = Instant::now();
            Some((kind, pos, amt))
        } else {
            None
        }
    };
    if let Some((kind, pos, amt)) = send {
        queue_action(kind, pos, OP_STIR, amt, String::new());
    }
    true
}

pub(crate) fn mouse_released(h: &dyn ClientHost) -> bool {
    if !active(h) {
        return false;
    }
    let mut s = state();
    s.dragging_spoon = false;
    s.last_stir_angle = None;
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
