//! Client-side Diegetic Station UI for Hands-On Delight.
//! - Smooth overhead 3D camera zoom (`Hooks::camera_pose`)
//! - Hides first-person hand & dark backdrop (`render_hand`, `screen_transparent_background`)
//! - Left double-page parchment Recipe Book with clickable recipes & Fill button
//! - Bottom compact filtered ingredient bar (only usable items/tools from player inventory)
//! - Interactive center 3D station zone (drag in circles to stir pot spoon, click to chop/flip/scoop)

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

static SEND_ACTION: OnceLock<ToServer<StationAction>> = OnceLock::new();

pub(crate) fn set_sender(tx: ToServer<StationAction>) {
    let _ = SEND_ACTION.set(tx);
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
    badge: String,
}

struct ClientState {
    /// Ambient + focused stations synced from server, keyed by block pos.
    stations: HashMap<[i32; 3], StationSync>,
    /// Currently focused station pos (when mod_screen is open).
    focused: Option<[i32; 3]>,
    /// Pending open request from server payload (opened on next client_tick_post).
    pending_open: Option<[i32; 3]>,
    /// Smooth camera transition progress 0.0 -> 1.0.
    cam_blend: f32,
    /// Captured entry camera position/angles so easing is butter-smooth.
    start_cam_pos: Option<[f64; 3]>,
    start_cam_yaw: f32,
    start_cam_pitch: f32,
    /// Recipe book state.
    book_tab: u8, // 0=Pot, 1=Board Dishes, 2=Board Cuts, 3=Skillet
    book_page: usize,
    book_selected: usize,
    /// Mouse interaction state for stirring the spoon in circles!
    dragging_spoon: bool,
    spoon_angle: f64,
    spoon_radius: f64,
    last_stir_angle: Option<f64>,
    stir_accum: f64,
    last_stir_sent: Instant,
    /// Visual feedback animations (0.0..1.0 decay).
    chop_anim: f64,
    flip_anim: f64,
    started_at: Instant,
    /// Cached filtered usable inventory bar for current frame.
    bar_items: Vec<InvEntry>,
    /// Last screen size for hit-testing clicks.
    last_size: [f32; 2],
    /// Mouse position for hover tooltips.
    mouse: [f32; 2],
    /// Outgoing actions queued from `&dyn ClientHost` screen hooks and flushed in `client_tick`.
    outgoing: Vec<StationAction>,
    close_requested: bool,
    /// Grace ticks after calling `mod_screen_open` before checking `h.mod_screen() != Some(SCREEN_ID)`.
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

pub(crate) fn on_sync(mut sync: StationSync) {
    let mut s = state();
    let pos = [sync.x, sync.y, sync.z];
    let open = sync.open_focus;
    let kind = sync.kind;
    // Ambient broadcasts don't carry per-player inventory bars; preserve the focused viewer's bar!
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
    // Only clear state when disconnected / on the title screen — NOT when a Screen (including Screen::Mod!) is open!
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

    // Flush queued client->server actions cleanly on mutable ClientHost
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

    // Open requested focus screen cleanly on client tick
    // Note: `mod_screen_open` queues the screen change, so `h.mod_screen()` becomes `Some(SCREEN_ID)`
    // after this tick — keep a short `open_grace` window so we don't clear `focused` on the same tick!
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

/// Smoothly position the 3D camera over the focused station (Diegesis framing!).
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
    let t = {
        let u = s.cam_blend.clamp(0.0, 1.0);
        // Smoothstep ease-out
        u * u * (3.0 - 2.0 * u)
    };
    let tf = t as f64;

    // Facing vector toward the front of the station block: 0=north(-z), 1=east(+x), 2=south(+z), 3=west(-x)
    let (fx, fz, target_yaw) = match st.facing {
        0 => (0.0, -1.0, 0.0f32),   // standing on north looking south (+Z)
        1 => (1.0, 0.0, 90.0f32),   // standing on east looking west (-X)
        2 => (0.0, 1.0, 180.0f32),  // standing on south looking north (-Z)
        _ => (-1.0, 0.0, -90.0f32), // standing on west looking east (+X)
    };

    let (dist_front, dist_up, target_pitch) = match st.kind {
        KIND_POT => (0.76, 1.48, 60.0f32),
        KIND_BOARD => (0.56, 1.22, 66.0f32),
        KIND_SKILLET => (0.64, 1.24, 62.0f32),
        _ => (0.78, 1.68, 58.0f32), // Stove
    };
    // Shift camera slightly to the viewer's left (`Up x Forward = (-fz, fx)`) so the station centers cleanly right of the Recipe Book!
    let left_x = -fz;
    let left_z = fx;
    let shift_left = 0.22;

    let target_pos = [
        st.x as f64 + 0.5 + fx * dist_front + left_x * shift_left,
        st.y as f64 + dist_up,
        st.z as f64 + 0.5 + fz * dist_front + left_z * shift_left,
    ];
    let start_pos = s.start_cam_pos.unwrap_or(*position);
    position[0] = start_pos[0] + (target_pos[0] - start_pos[0]) * tf;
    position[1] = start_pos[1] + (target_pos[1] - start_pos[1]) * tf;
    position[2] = start_pos[2] + (target_pos[2] - start_pos[2]) * tf;

    // Shortest-angle yaw lerp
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
    let (stations, focused, time_s, spoon_angle, spoon_radius, chop_anim, flip_anim) = {
        let s = state();
        (
            s.stations.values().cloned().collect::<Vec<_>>(),
            s.focused,
            s.started_at.elapsed().as_secs_f64(),
            s.spoon_angle,
            s.spoon_radius,
            s.chop_anim,
            s.flip_anim,
        )
    };
    render3d::draw_stations(
        draw,
        camera,
        &stations,
        time_s,
        focused,
        spoon_angle,
        spoon_radius,
        chop_anim,
        flip_anim,
    );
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
                badge: "Pot".to_owned(),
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
                    badge: "Board".to_owned(),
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
                badge: format!("{} chops", r.chops),
            })
            .collect(),
        _ => FRY_RECIPES
            .iter()
            .map(|r| BookRecipe {
                result_id: r.result.to_owned(),
                label: r.label.to_owned(),
                ingredients: vec![r.input.to_owned()],
                container: String::new(),
                badge: "Fry".to_owned(),
            })
            .collect(),
    }
}

/// Layout geometry for the Recipe Book (left) and compact ingredient bar (bottom).
struct Layout {
    book: [f32; 4], // x, y, w, h
    tabs: [[f32; 4]; 4],
    grid: Vec<[f32; 4]>,
    prev_btn: [f32; 4],
    next_btn: [f32; 4],
    fill_btn: [f32; 4],
    bar_slots: Vec<[f32; 4]>,
    center_zone: [f32; 4],
    close_btn: [f32; 4],
}

fn compute_layout(size: [f32; 2], bar_len: usize) -> Layout {
    let [w, h] = size;
    let bw = 164.0f32;
    let bh = 118.0f32;
    let bx = 10.0f32;
    let by = ((h - bh) * 0.48).max(32.0);
    let book = [bx, by, bw, bh];

    let mut tabs = [[0.0; 4]; 4];
    for i in 0..4 {
        tabs[i] = [bx + 4.0 + i as f32 * 20.0, by - 15.0, 19.0, 15.0];
    }

    let mut grid = Vec::with_capacity(12);
    for row in 0..4 {
        for col in 0..3 {
            grid.push([
                bx + 8.0 + col as f32 * 22.0,
                by + 10.0 + row as f32 * 21.0,
                19.0,
                19.0,
            ]);
        }
    }

    let prev_btn = [bx + 12.0, by + bh - 16.0, 14.0, 12.0];
    let next_btn = [bx + 46.0, by + bh - 16.0, 18.0, 12.0];
    // Clicking the right page recipe detail area fills ingredients directly (no ugly button box, matching real Hands-On Delight!)
    let fill_btn = [bx + bw * 0.5 + 4.0, by + 6.0, bw * 0.5 - 8.0, bh - 12.0];

    let shown = bar_len.min(12);
    let slot_w = 20.0f32;
    let gap = 2.0f32;
    let total_w = if shown > 0 {
        shown as f32 * slot_w + (shown.saturating_sub(1)) as f32 * gap
    } else {
        0.0
    };
    let bar_x = ((w - total_w) * 0.5).floor();
    let bar_y = h - 52.0;
    let mut bar_slots = Vec::with_capacity(shown);
    for i in 0..shown {
        bar_slots.push([bar_x + i as f32 * (slot_w + gap), bar_y, slot_w, slot_w]);
    }

    // Center interactive 3D station zone (covers the pot/board/skillet in the middle of the screen!)
    let cz_w = (w * 0.44).clamp(150.0, 310.0);
    let cz_h = (h * 0.62).clamp(120.0, 260.0);
    let center_zone = [(w - cz_w) * 0.54, (h - cz_h) * 0.44, cz_w, cz_h];
    let close_btn = [0.0, 0.0, 0.0, 0.0]; // ESC closes cleanly just like real Hands-On Delight!

    Layout {
        book,
        tabs,
        grid,
        prev_btn,
        next_btn,
        fill_btn,
        bar_slots,
        center_zone,
        close_btn,
    }
}

fn hit(rect: [f32; 4], pt: [f32; 2]) -> bool {
    pt[0] >= rect[0]
        && pt[0] <= rect[0] + rect[2]
        && pt[1] >= rect[1]
        && pt[1] <= rect[1] + rect[3]
}

fn draw_item_id(h: &dyn ClientHost, d: &mut dyn DrawContext, id: &str, pos: [f32; 2], scale: f32) {
    if let Ok(ident) = Identifier::parse(id)
        && let Some(key) = h.item_key(&ident)
    {
        let _ = d.item(key, pos, scale);
    }
}

fn draw_rect_border(d: &mut dyn DrawContext, r: [f32; 4], fill: u32, border: u32) {
    d.fill(r, fill);
    let [x, y, w, h] = r;
    d.fill([x, y, w, 1.0], border);
    d.fill([x, y + h - 1.0, w, 1.0], border);
    d.fill([x, y, 1.0, h], border);
    d.fill([x + w - 1.0, y, 1.0, h], border);
}

/// Draw the authentic Hands-On Delight Recipe Book + compact filtered hotbar + live station HUD!
pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let size = d.size();
    let mouse = screen.mouse;
    let st = {
        let mut s = state();
        s.last_size = size;
        s.mouse = mouse;
        let Some(pos) = s.focused else { return };
        let Some(st) = s.stations.get(&pos).cloned() else { return };

        // Refresh filtered usable inventory bar from server-synced StationSync!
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
    let recipes = recipes_for_tab(book_tab);
    let per_page = 12usize;
    let total_pages = recipes.len().div_ceil(per_page).max(1);
    let page = book_page.min(total_pages - 1);
    let page_slice = &recipes[page * per_page..((page + 1) * per_page).min(recipes.len())];
    let sel_idx = book_selected.min(recipes.len().saturating_sub(1));
    let selected = recipes.get(sel_idx);

    let mut hover_tip: Option<String> = None;

    // ── 1. Left Double-Page Recipe Book rendered with REAL MIT Hands-On Delight sprites! ──
    let tab_icons = [
        ("farmersdelight:cooking_pot", "Pot Meals"),
        ("farmersdelight:chicken_sandwich", "Board Dishes"),
        ("farmersdelight:iron_knife", "Board Cuts"),
        ("farmersdelight:skillet", "Skillet Fry"),
    ];
    for (i, (icon, tip)) in tab_icons.iter().enumerate() {
        let tr = lay.tabs[i];
        let active_tab = i as u8 == book_tab;
        d.sprite(
            "handson_delight:gui/recipe_book_paper",
            [6.0, 6.0, 36.0, 28.0],
            tr,
            Some(if active_tab { 0xFFFFFFFF } else { 0xFFD8CCB4 }),
        );
        d.fill([tr[0], tr[1], tr[2], 1.0], 0xFF6B4223);
        d.fill([tr[0], tr[1], 1.0, tr[3]], 0xFF6B4223);
        d.fill([tr[0] + tr[2] - 1.0, tr[1], 1.0, tr[3]], 0xFF6B4223);
        draw_item_id(h, d, icon, [tr[0] + 3.0, tr[1] + 1.0], 13.0);
        if hit(tr, mouse) {
            hover_tip = Some((*tip).to_owned());
        }
    }

    // Real MIT leather book cover + ornate brass corners + hand-painted parchment pages!
    let [bx, by, bw, bh] = lay.book;
    let cover = [bx - 5.0, by - 5.0, bw + 10.0, bh + 10.0];
    d.sprite("handson_delight:gui/recipe_book", [0.0, 0.0, 52.0, 41.0], cover, None);
    for (cx, cy) in [
        (bx - 6.0, by - 6.0),
        (bx + bw - 2.0, by - 6.0),
        (bx - 6.0, by + bh - 2.0),
        (bx + bw - 2.0, by + bh - 2.0),
    ] {
        d.sprite("handson_delight:gui/recipe_book", [84.0, 48.0, 8.0, 5.0], [cx, cy, 8.0, 7.0], None);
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
    d.fill([bx + half_w - 2.0, by, 4.0, bh], 0x385A3A18);
    d.fill([bx + half_w - 0.5, by, 1.0, bh], 0x60402610);
    // Real MIT red wavy bookmark ribbon from `recipe_book_paper.png` [80, 0, 6, 13]!
    d.sprite(
        "handson_delight:gui/recipe_book_paper",
        [80.0, 0.0, 6.0, 13.0],
        [bx + bw - 13.0, by + 1.0, 7.0, 15.0],
        None,
    );

    // Left page: 3x4 recipe icon grid (exact Hands-On Delight parchment look!)
    for (i, rec) in page_slice.iter().enumerate() {
        let cell = lay.grid[i];
        let global_idx = page * per_page + i;
        let is_sel = global_idx == sel_idx;
        let is_hov = hit(cell, mouse);
        if is_sel {
            draw_rect_border(d, cell, 0x55E0C480, 0xFF8A541C);
        } else if is_hov {
            draw_rect_border(d, cell, 0x38D4BA8A, 0x88A88C60);
        }
        draw_item_id(h, d, &rec.result_id, [cell[0] + 2.0, cell[1] + 2.0], 15.0);
        if is_hov {
            hover_tip = Some(rec.label.clone());
        }
    }

    // Minimalist page number + arrows matching real Hands-On Delight
    if page > 0 {
        d.text("<", [lay.prev_btn[0] + 4.0, lay.prev_btn[1] + 2.0], 0xFF7B5B36, false);
    }
    let page_txt = format!("{}", page + 1);
    d.text_scaled(&page_txt, [bx + 34.0, by + bh - 14.0], 0xFF5A3F22, false, 0.85);
    if page + 1 < total_pages {
        d.text(">", [lay.next_btn[0] + 5.0, lay.next_btn[1] + 2.0], 0xFF7B5B36, false);
    }

    // Right page: clean dish icon, title, live ★★★ +X% stir mastery (for Pot), and clickable ingredients!
    if let Some(rec) = selected {
        let rx = bx + half_w + 5.0;
        let rw = half_w - 10.0;
        draw_item_id(h, d, &rec.result_id, [rx + (rw - 18.0) * 0.5, by + 6.0], 18.0);
        let lw = d.text_width(&rec.label) * 0.72;
        d.text_scaled(
            &rec.label,
            [rx + ((rw - lw) * 0.5).max(0.0), by + 27.0],
            0xFF3E2610,
            false,
            0.72,
        );
        if st.kind == KIND_POT {
            let mut stars = String::new();
            for i in 0..3u8 {
                stars.push(if i < st.stir_stars { '★' } else { '☆' });
            }
            let pct = if st.meal_count > 0 {
                100
            } else if st.cook_total > 0 {
                ((st.cook_time as f32 / st.cook_total as f32) * 100.0).round() as u32
            } else {
                match st.stir_stars {
                    3 => 50,
                    2 => 25,
                    1 => 10,
                    _ => 0,
                }
            };
            let sub = format!("{stars} +{pct}%");
            let sw = d.text_width(&sub) * 0.68;
            d.text_scaled(
                &sub,
                [rx + ((rw - sw) * 0.5).max(0.0), by + 37.0],
                if st.stir_stars > 0 { 0xFFC47A12 } else { 0xFF7B5B36 },
                false,
                0.68,
            );
        } else if st.kind == KIND_BOARD && st.chop_total > 0 {
            let sub = format!("{}/{} cuts", st.chop_done, st.chop_total);
            let sw = d.text_width(&sub) * 0.68;
            d.text_scaled(&sub, [rx + ((rw - sw) * 0.5).max(0.0), by + 37.0], 0xFF7B5B36, false, 0.68);
        } else if (st.kind == KIND_SKILLET || st.kind == KIND_STOVE) && !st.items.is_empty() {
            let pct = ((st.fry_down.min(1000) + st.fry_up.min(1000)) / 20).min(100);
            let sub = if st.fry_down >= 900 && !st.flipped {
                "Click pan to flip!".to_owned()
            } else {
                format!("Searing {pct}%")
            };
            let sw = d.text_width(&sub) * 0.66;
            d.text_scaled(&sub, [rx + ((rw - sw) * 0.5).max(0.0), by + 37.0], 0xFF9E4B18, false, 0.66);
        }

        let count_ing = rec.ingredients.len().min(6);
        for (i, ing_id) in rec.ingredients.iter().take(6).enumerate() {
            let col = i % 3;
            let row = i / 3;
            let row_items = if row == 0 { count_ing.min(3) } else { count_ing.saturating_sub(3).min(3) };
            let row_w = row_items as f32 * 20.0;
            let ix = rx + (rw - row_w) * 0.5 + col as f32 * 20.0;
            let iy = by + 50.0 + row as f32 * 21.0;
            let has_it = bar_items.iter().any(|e| e.id == *ing_id);
            if has_it {
                draw_rect_border(d, [ix, iy, 18.0, 18.0], 0x4488C452, 0x885D963C);
            }
            draw_item_id(h, d, ing_id, [ix + 1.0, iy + 1.0], 16.0);
            if hit([ix, iy, 18.0, 18.0], mouse) {
                hover_tip = Some(format!("{} (Click page to fill)", dishes::pretty_name(ing_id)));
            }
        }
        if !rec.container.is_empty() {
            draw_item_id(h, d, &rec.container, [rx + 6.0, by + bh - 18.0], 12.0);
        }
        if st.kind == KIND_POT && st.meal_count > 0 && !st.meal_id.is_empty() {
            let srv = format!("x{} Ready!", st.meal_count);
            d.text_scaled(&srv, [rx + 22.0, by + bh - 15.0], 0xFF2D6E1E, false, 0.72);
        }
    }

    // ── 2. Bottom Compact Filtered Usable Ingredient Bar (exact minimal look of real Hands-On Delight!) ──
    if !bar_items.is_empty() {
        for (i, entry) in bar_items.iter().take(lay.bar_slots.len()).enumerate() {
            let sr = lay.bar_slots[i];
            let hov = hit(sr, mouse);
            d.fill(sr, if hov { 0xCC706860 } else { 0x881A1614 });
            if hov {
                draw_rect_border(d, sr, 0x40FFFFFF, 0xCCFFFFFF);
            }
            let _ = d.item_stack(&entry.stack, [sr[0] + 2.0, sr[1] + 2.0], 16.0);
            if entry.stack.count() > 1 {
                let cnt = entry.stack.count().to_string();
                let cw = d.text_width(&cnt) * 0.78;
                d.text_scaled(&cnt, [sr[0] + sr[2] - cw - 1.0, sr[1] + sr[3] - 8.0], 0xFFFFFFFF, true, 0.78);
            }
            if hov {
                hover_tip = Some(h.hover_name(&entry.stack));
            }
        }
    }

    // Hover tooltip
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
    let recipes = recipes_for_tab(book_tab);
    let per_page = 12usize;
    let total_pages = recipes.len().div_ceil(per_page).max(1);
    let page = book_page.min(total_pages - 1);

    // 1. Close button
    if button == 0 && hit(lay.close_btn, mouse) {
        closing();
        state().close_requested = true;
        return true;
    }

    // 2. Book tabs
    if button == 0 {
        for (i, tr) in lay.tabs.iter().enumerate() {
            if hit(*tr, mouse) {
                let mut s = state();
                s.book_tab = i as u8;
                s.book_page = 0;
                s.book_selected = 0;
                return true;
            }
        }
        // Page navigation
        if hit(lay.prev_btn, mouse) {
            let mut s = state();
            s.book_page = page.saturating_sub(1);
            return true;
        }
        if hit(lay.next_btn, mouse) {
            let mut s = state();
            s.book_page = (page + 1).min(total_pages - 1);
            return true;
        }
        // Recipe grid select (clicking already-selected recipe also fills!)
        let page_len = recipes.len().saturating_sub(page * per_page).min(per_page);
        for i in 0..page_len {
            if hit(lay.grid[i], mouse) {
                let idx = page * per_page + i;
                let was_sel = idx == book_selected;
                {
                    state().book_selected = idx;
                }
                if was_sel && let Some(rec) = recipes.get(idx) {
                    queue_action(kind, pos, OP_FILL_RECIPE, 0, rec.result_id.clone());
                }
                return true;
            }
        }
        // "Add Ingredients" button
        if hit(lay.fill_btn, mouse) {
            if let Some(rec) = recipes.get(book_selected.min(recipes.len().saturating_sub(1))) {
                queue_action(kind, pos, OP_FILL_RECIPE, 0, rec.result_id.clone());
            }
            return true;
        }
        // Compact bottom usable ingredient bar!
        for (i, sr) in lay.bar_slots.iter().enumerate() {
            if hit(*sr, mouse) {
                if let Some(entry) = bar_items.get(i) {
                    // On Cutting Board, clicking a knife/axe performs a chop!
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

    // 3. Center 3D Station Zone!
    if hit(lay.center_zone, mouse) {
        if button == 1 {
            // Right-click: scoop meal if ready, else pop last ingredient back into inventory!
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
                            s.spoon_radius = 0.13;
                            s.last_stir_angle = Some(ang);
                        }
                        // Immediate gentle stir pulse on click too!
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
        s.spoon_radius = 0.14;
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
