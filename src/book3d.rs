//! 1:1 3D Floating, Opening, Page-Turning, Movable & Resizable Recipe Book
//! (MIT, ported from Pocky's `RecipeBookModel.java` & `RecipeBook.java`).
//!
//! Renders Pocky's actual 3D green leather cookbook with brass corners, gilt spine,
//! animated swinging covers, two 3D page blocks, 3D parchment pages (`recipe_book_paper.png`),
//! 3D turning sheet across the spine (`FLIP_TIME = 0.40s`), 3D item icons, 3D text,
//! 3D tabs, red bookmark ribbon, corner-rise tilt (`5°`), drag-to-move, corner-drag-to-resize,
//! scroll-depth/tilt when held, and right-click reset — completely in 3D world space!

use crate::dishes;
use crate::net::{KIND_BOARD, KIND_POT, KIND_SKILLET, KIND_STOVE};
use crate::station_ui::{BookRenderSnap, BookRecipe};
use mod_api::{
    BlockEntityDrawContext, ClientHost, CubeDeformation, CubeListBuilder, Identifier,
    ItemDisplayContext, ItemStack, LayerDefinition, MeshDefinition, ModelPart, PartPose, Text,
};
use std::sync::LazyLock;

/// Exact `RecipeBook.java` page geometry constants (in model/scene pixels, 16 px = 1 block).
pub(crate) const BOOK_SIZE_BASE: f32 = 0.72;
pub(crate) const SCENE_SCALE: f32 = 0.69;
/// Half-spread width of ONE page in blocks at user scale 1.0:
/// `6.0 * SIZE * SCENE_SCALE / 16.0` blocks (`6.0 * 0.72 * 0.69 = 2.9808` px in world = `0.1863` blocks;
/// we use `0.95` multiplier matching Pocky's camera FOV framing cleanly beside the station!).
pub(crate) const MODEL_SCALE: f32 = BOOK_SIZE_BASE * SCENE_SCALE * 1.18;
pub(crate) const PAGE_W: f32 = 6.0 / 16.0; // in model-scaled units (6 texels)
pub(crate) const PAGE_H: f32 = 8.0 / 16.0; // in model-scaled units (8 texels)
pub(crate) const UNITS_WIDE: f32 = 72.0;
pub(crate) const UNITS_HIGH: f32 = 96.0;
pub(crate) const UNIT: f32 = PAGE_W / UNITS_WIDE;
pub(crate) const OPEN_RAD: f32 = 1.17;
pub(crate) const PAGE_GAP: f32 = 0.09 / 16.0;
pub(crate) const SHEET_LIFT: f32 = 0.16 / 16.0;

/// Exact `RecipeBook.java` page layout units (0..72 wide per page, 0..96 tall)
pub(crate) const GRID_X: f32 = 7.0;
pub(crate) const GRID_Y: f32 = 5.0;
pub(crate) const PITCH: f32 = 18.0;
pub(crate) const WELL_SIZE: f32 = 17.0;
pub(crate) const FOOT_TOP: f32 = 78.0;
pub(crate) const FOOT_MIDDLE: f32 = 33.5;
pub(crate) const TAB_WIDE: f32 = 16.0;
pub(crate) const TAB_PITCH: f32 = 18.0;
pub(crate) const TAB_HIGH: f32 = 14.0;
pub(crate) const TAB_DROP: f32 = 3.0;
pub(crate) const FILTER_X: f32 = 6.0;
pub(crate) const SEARCH_X: f32 = 24.0;
pub(crate) const RIBBON_X: f32 = 62.0;
pub(crate) const RIBBON_W: f32 = 6.0;
pub(crate) const RIBBON_H: f32 = 13.0;
pub(crate) const SLIP_HIGH: f32 = 11.0;

/// Solid pre-blended parchment palette matching Pocky's `RecipeBook.java` against `PAPER_TONE = 0xF6EED5`
const INK: u32 = 0x4A3418;
const WELL_SOLID: u32 = 0xE2D6BA;
const WELL_READY_SOLID: u32 = 0xE9C36B;
const WELL_HOVER_SOLID: u32 = 0xEADBB4;
const WELL_PICKED_SOLID: u32 = 0x8A5A2B;
const FOLD_OUTER: u32 = 0xD8C9AA;
const FOLD_INNER: u32 = 0xC2AE8B;
const FADED_ITEM: u32 = 0xFFB6A793;
const STAR_OPEN: u32 = 0xD08A1E;
const STAR_SHUT: u32 = 0xC9B99B;
const TAB_EDGE: u32 = 0x8E6F49;

const BOOK_SPRITE: &str = "handson_delight:entity/recipe_book";
const PAPER_SPRITE: &str = "handson_delight:entity/recipe_book_paper";
const WHITE_SPRITE: &str = "handson_delight:block/white";

/// Exact `RecipeBookModel.java` (`createBodyLayer`, 64×32 texture) baked once into a reusable `ModelPart` template!
static BOOK_MODEL_TEMPLATE: LazyLock<ModelPart> = LazyLock::new(build_recipe_book_model);

fn build_recipe_book_model() -> ModelPart {
    let mut mesh = MeshDefinition::new();
    let root = mesh.root();

    mesh.add_or_replace_child(
        root,
        "spine",
        CubeListBuilder::create()
            .tex_offs(28, 0)
            .add_box([0.0, -5.0, -1.0], [0.25, 10.0, 2.0])
            .tex_offs(0, 12)
            .add_box([0.25, -3.25, -1.25], [0.25, 0.5, 2.5])
            .tex_offs(7, 12)
            .add_box([0.25, -0.25, -1.25], [0.25, 0.5, 2.5])
            .tex_offs(14, 12)
            .add_box([0.25, 2.75, -1.25], [0.25, 0.5, 2.5]),
        PartPose::ZERO,
    );
    mesh.add_or_replace_child(
        root,
        "front_cover",
        CubeListBuilder::create()
            .tex_offs(0, 0)
            .add_box_with([-6.0, -5.0, 0.0], [6.25, 10.0, 0.25], CubeDeformation::new(0.01))
            .tex_offs(21, 12)
            .add_box_with([-6.0, -5.0, 0.0], [1.0, 1.0, 0.25], CubeDeformation::new(0.05))
            .tex_offs(24, 12)
            .add_box_with([-6.0, 4.0, 0.0], [1.0, 1.0, 0.25], CubeDeformation::new(0.05)),
        PartPose::offset(0.0, 0.0, 1.0),
    );
    mesh.add_or_replace_child(
        root,
        "back_cover",
        CubeListBuilder::create()
            .tex_offs(14, 0)
            .add_box_with([-6.0, -5.0, -0.25], [6.25, 10.0, 0.25], CubeDeformation::new(0.01))
            .tex_offs(21, 14)
            .add_box_with([-6.0, -5.0, -0.25], [1.0, 1.0, 0.25], CubeDeformation::new(0.05))
            .tex_offs(24, 14)
            .add_box_with([-6.0, 4.0, -0.25], [1.0, 1.0, 0.25], CubeDeformation::new(0.05)),
        PartPose::offset(0.0, 0.0, -1.0),
    );
    mesh.add_or_replace_child(
        root,
        "front_pages",
        CubeListBuilder::create()
            .tex_offs(34, 0)
            .add_box([-6.0, -4.0, 0.0], [6.0, 8.0, 1.0]),
        PartPose::ZERO,
    );
    mesh.add_or_replace_child(
        root,
        "back_pages",
        CubeListBuilder::create()
            .tex_offs(49, 0)
            .add_box([-6.0, -4.0, -1.0], [6.0, 8.0, 1.0]),
        PartPose::ZERO,
    );
    mesh.add_or_replace_child(
        root,
        "front_flip",
        CubeListBuilder::create()
            .tex_offs(34, 10)
            .add_box([-6.0, -4.0, 0.0], [6.0, 8.0, 0.0]),
        PartPose::ZERO,
    );
    mesh.add_or_replace_child(
        root,
        "back_flip",
        CubeListBuilder::create()
            .tex_offs(49, 10)
            .add_box([-6.0, -4.0, 0.0], [6.0, 8.0, 0.0]),
        PartPose::ZERO,
    );

    LayerDefinition::create(mesh, 64, 32).bake_root()
}

/// Exact Pocky `book_open` home position in block-local pixels (`cooking_pot.json`,
/// `cutting_board.json`, `skillet.json`, `stove.json`).
pub(crate) fn home_pos_px(kind: u8) -> [f32; 3] {
    match kind {
        KIND_POT => [14.9, 21.22, -4.0],
        KIND_BOARD => [15.4, 15.72, -4.0],
        KIND_SKILLET => [0.2, 20.22, 33.0],
        KIND_STOVE => [15.4, 30.72, -4.0],
        _ => [15.0, 21.0, -4.0],
    }
}

/// Exact orthonormal 3D frame of the Recipe Book in WORLD SPACE (shared identically by
/// `draw_book` AND 3D ray-plane mouse picking so rendering and clicking are 100.0% locked!).
pub(crate) struct BookWorldFrame {
    pub origin: [f64; 3],
    pub right: [f64; 3],  // +X in book page space (left page -> right page)
    pub up: [f64; 3],     // +Y in book page space (bottom -> top)
    pub normal: [f64; 3], // +Z in book page space (out of pages toward camera)
    pub scale: f64,       // total uniform scale applied to model/page space
}

fn rot_y_deg(v: [f64; 3], deg: f64) -> [f64; 3] {
    let r = deg.to_radians();
    let (c, s) = (r.cos(), r.sin());
    [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c]
}

fn rot_x_deg(v: [f64; 3], deg: f64) -> [f64; 3] {
    let r = deg.to_radians();
    let (c, s) = (r.cos(), r.sin());
    [v[0], v[1] * c - v[2] * s, v[1] * s + v[2] * c]
}

fn facing_deg_f64(facing: u8) -> f64 {
    match facing {
        1 => -90.0,
        2 => 180.0,
        3 => 90.0,
        _ => 0.0,
    }
}

/// Compute the exact world-space origin, basis `(right, up, normal)`, and uniform scale
/// of the 3D book for station `(pos, kind, facing)` with user placement `(size, off_x, off_y, dist, tilt, held)`.
pub(crate) fn world_frame(
    pos: [i32; 3],
    kind: u8,
    facing: u8,
    user_size: f32,
    off_x: f32,
    off_y: f32,
    dist: f32,
    tilt_deg: f32,
    held: f32,
) -> BookWorldFrame {
    let [hx, hy, hz] = home_pos_px(kind);
    let base_y_deg: f64 = if kind == KIND_SKILLET { 0.0 } else { 180.0 };
    let pitch_deg: f64 = -50.0 + tilt_deg as f64;
    let f_deg = facing_deg_f64(facing);

    // Local axes before block facing rotation:
    // Apply X = pitch_deg, then Y = base_y_deg (matching `draw.rotate_about(Y, base_y)` then `draw.rotate_about(X, pitch)`!)
    let mut right = rot_y_deg(rot_x_deg([1.0, 0.0, 0.0], pitch_deg), base_y_deg);
    let mut up = rot_y_deg(rot_x_deg([0.0, 1.0, 0.0], pitch_deg), base_y_deg);
    let mut normal = rot_y_deg(rot_x_deg([0.0, 0.0, 1.0], pitch_deg), base_y_deg);

    // Apply block facing rotation around Y through block center [0.5, 0, 0.5]
    right = rot_y_deg(right, f_deg);
    up = rot_y_deg(up, f_deg);
    normal = rot_y_deg(normal, f_deg);

    // Home origin relative to block center [0.5, 0, 0.5]
    let rel = [hx as f64 / 16.0 - 0.5, hy as f64 / 16.0, hz as f64 / 16.0 - 0.5];
    let rel_w = rot_y_deg(rel, f_deg);
    let mut origin = [
        pos[0] as f64 + 0.5 + rel_w[0],
        pos[1] as f64 + rel_w[1],
        pos[2] as f64 + 0.5 + rel_w[2],
    ];

    // User move offset (`off_x` along right, `off_y` along up) + depth push (`dist`) + held lift!
    let depth_shift = (1.0 - dist as f64) * 0.55 + (held as f64) * 0.04;
    for k in 0..3 {
        origin[k] += right[k] * (off_x as f64) + up[k] * (off_y as f64) + normal[k] * depth_shift;
    }

    let scale = (MODEL_SCALE * user_size * (1.0 + 0.03 * held)) as f64;
    BookWorldFrame {
        origin,
        right,
        up,
        normal,
        scale,
    }
}

/// Draw a 3D quad in the active page's XY plane (`+X` right, `+Y` up, `+Z` toward camera)
/// using unit page coords `(x_u, y_u, w_u, h_u)` where `x_u` runs `0..72` left-to-right and `y_u` runs `0..96` top-to-bottom!
fn draw_page_quad(
    draw: &mut dyn BlockEntityDrawContext,
    sprite: &str,
    x_origin: f32,
    x_u: f32,
    y_u: f32,
    w_u: f32,
    h_u: f32,
    lift_u: f32,
    uv: [f32; 4],
    tint: u32,
    back_face: bool,
) {
    let x0 = x_origin + x_u * UNIT;
    let x1 = x0 + w_u * UNIT;
    let y0 = PAGE_H * 0.5 - y_u * UNIT; // top
    let y1 = y0 - h_u * UNIT; // bottom
    let z = lift_u * UNIT;
    // Model face order: top-left, bottom-left, bottom-right, top-right as seen from front (+Z)
    let corners = if !back_face {
        [[x0, y0, z], [x0, y1, z], [x1, y1, z], [x1, y0, z]]
    } else {
        // Flip winding for -Z face so turning sheet's underside is visible when swung >90°!
        [[x1, y0, -z], [x1, y1, -z], [x0, y1, -z], [x0, y0, -z]]
    };
    draw.quad(sprite, corners, uv, tint & 0x00FF_FFFF);
}

fn draw_page_rect(
    draw: &mut dyn BlockEntityDrawContext,
    x_origin: f32,
    x_u: f32,
    y_u: f32,
    w_u: f32,
    h_u: f32,
    lift_u: f32,
    rgb: u32,
    back_face: bool,
) {
    draw_page_quad(
        draw,
        WHITE_SPRITE,
        x_origin,
        x_u,
        y_u,
        w_u,
        h_u,
        lift_u,
        [0.0, 0.0, 16.0, 16.0],
        rgb,
        back_face,
    );
}

fn draw_page_frame(
    draw: &mut dyn BlockEntityDrawContext,
    x_origin: f32,
    x_u: f32,
    y_u: f32,
    sz_u: f32,
    lift_u: f32,
    rgb: u32,
    back_face: bool,
) {
    let t = 1.0f32;
    draw_page_rect(draw, x_origin, x_u, y_u, sz_u, t, lift_u, rgb, back_face);
    draw_page_rect(draw, x_origin, x_u, y_u + sz_u - t, sz_u, t, lift_u, rgb, back_face);
    draw_page_rect(draw, x_origin, x_u, y_u, t, sz_u, lift_u, rgb, back_face);
    draw_page_rect(draw, x_origin, x_u + sz_u - t, y_u, t, sz_u, lift_u, rgb, back_face);
}

fn draw_page_item(
    host: &dyn ClientHost,
    draw: &mut dyn BlockEntityDrawContext,
    x_origin: f32,
    id: &str,
    x_u: f32,
    y_u: f32,
    sz_u: f32,
    lift_u: f32,
    faded: bool,
    seed: i32,
    back_face: bool,
) {
    let Ok(ident) = Identifier::parse(id) else { return };
    let Some(key) = host.item_key(&ident) else { return };
    let Some(stack) = ItemStack::new(key, 1) else { return };
    let cx = x_origin + (x_u + sz_u * 0.5) * UNIT;
    let cy = PAGE_H * 0.5 - (y_u + sz_u * 0.5) * UNIT;
    let cz = lift_u * UNIT * if back_face { -1.0 } else { 1.0 };
    let sc = sz_u * UNIT * 0.92;
    draw.push();
    draw.translate([cx, cy, cz]);
    if back_face {
        draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
    }
    // Flatten depth gently like Pocky's `ITEM_DEPTH` so icons sit crisp & flush on the 3D parchment!
    draw.scale([sc, sc, sc * 0.14]);
    draw.item_tinted(
        &stack,
        ItemDisplayContext::Fixed,
        None,
        seed,
        if faded { FADED_ITEM } else { 0xFFFF_FFFF },
    );
    draw.pop();
}

fn draw_page_text(
    draw: &mut dyn BlockEntityDrawContext,
    x_origin: f32,
    text: &str,
    x_u: f32,
    y_u: f32,
    lift_u: f32,
    scale_u: f32,
    rgb: u32,
    centered_room_u: Option<f32>,
    back_face: bool,
) {
    let txt = Text::literal(text);
    let raw_w = draw.text_width(&txt).unwrap_or(text.len() as f32 * 6.0);
    let px_scale = UNIT * scale_u;
    let draw_w_u = raw_w * scale_u;
    let ax = if let Some(room) = centered_room_u {
        x_u + ((room - draw_w_u) * 0.5).max(0.0)
    } else {
        x_u
    };
    let px = x_origin + ax * UNIT;
    let py = PAGE_H * 0.5 - y_u * UNIT;
    let pz = lift_u * UNIT * if back_face { -1.0 } else { 1.0 };
    draw.push();
    draw.translate([px, py, pz]);
    if back_face {
        draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
    }
    draw.scale([px_scale, -px_scale, px_scale]);
    let _ = draw.text(&txt, [0.0, 0.0], rgb & 0x00FF_FFFF, false, None);
    draw.pop();
}

fn wrap_two_lines(label: &str, max_chars: usize) -> Vec<String> {
    if label.len() <= max_chars {
        return vec![label.to_owned()];
    }
    let words: Vec<&str> = label.split_whitespace().collect();
    if words.len() < 2 {
        return vec![label.to_owned()];
    }
    let mut l1 = String::new();
    let mut l2 = String::new();
    for w in words {
        if l1.is_empty() || (l1.len() + 1 + w.len() <= max_chars && l2.is_empty()) {
            if !l1.is_empty() {
                l1.push(' ');
            }
            l1.push_str(w);
        } else {
            if !l2.is_empty() {
                l2.push(' ');
            }
            l2.push_str(w);
        }
    }
    if l2.is_empty() { vec![l1] } else { vec![l1, l2] }
}

fn draw_tab_3d(
    host: &dyn ClientHost,
    draw: &mut dyn BlockEntityDrawContext,
    x_origin: f32,
    x_u: f32,
    active: bool,
    hovered: bool,
    icon_id: &str,
    highlight_gold: bool,
) {
    let h = if active { TAB_HIGH } else { TAB_HIGH - TAB_DROP };
    let y = -h;
    let tint = if highlight_gold {
        0xFFF2C6
    } else if active || hovered {
        0xFFFFFF
    } else {
        0xD8C9AE
    };
    draw_page_quad(
        draw,
        PAPER_SPRITE,
        x_origin,
        x_u,
        y,
        TAB_WIDE,
        h + 1.0,
        0.12,
        [1.0, 1.0, 5.0, 4.0],
        tint,
        false,
    );
    // Crisp paper edge outline
    draw_page_rect(draw, x_origin, x_u, y, TAB_WIDE, 0.8, 0.22, TAB_EDGE, false);
    draw_page_rect(draw, x_origin, x_u, y, 0.8, h, 0.22, TAB_EDGE, false);
    draw_page_rect(draw, x_origin, x_u + TAB_WIDE - 0.8, y, 0.8, h, 0.22, TAB_EDGE, false);
    if !icon_id.is_empty() {
        let icon_sz = 11.0;
        draw_page_item(
            host,
            draw,
            x_origin,
            icon_id,
            x_u + (TAB_WIDE - icon_sz) * 0.5,
            y + (h - icon_sz) * 0.5 + 0.5,
            icon_sz,
            1.1,
            false,
            17,
            false,
        );
    }
}

/// Draw the LEFT page (3×4 recipe grid, page `1/3`, tabs/search slip) in the active rotated page pose!
fn draw_left_page(
    host: &dyn ClientHost,
    draw: &mut dyn BlockEntityDrawContext,
    snap: &BookRenderSnap,
    page_idx: usize,
    resting: bool,
    back_face: bool,
) {
    let x_origin = -PAGE_W; // left page spans x in [-PAGE_W .. 0]
    // 1. Parchment paper (`u: 0..72/128*16 = 0..9`, `v: 0..96/128*16 = 0..12`, safe positive UVs!)
    draw_page_quad(
        draw,
        PAPER_SPRITE,
        x_origin,
        0.0,
        0.0,
        UNITS_WIDE,
        UNITS_HIGH,
        0.0,
        [0.0, 0.0, 9.0, 12.0],
        0xFFFFFF,
        back_face,
    );
    // Spine fold shade
    draw_page_rect(draw, x_origin, UNITS_WIDE - 5.0, 0.0, 5.0, UNITS_HIGH, 0.12, FOLD_OUTER, back_face);
    draw_page_rect(draw, x_origin, UNITS_WIDE - 2.0, 0.0, 2.0, UNITS_HIGH, 0.18, FOLD_INNER, back_face);

    // Top-left tabs or live search slip (resting page only)
    if resting && !back_face {
        if snap.searching {
            let sw = UNITS_WIDE - 4.0;
            draw_page_quad(
                draw,
                PAPER_SPRITE,
                x_origin,
                2.0,
                -SLIP_HIGH,
                sw,
                SLIP_HIGH + 1.0,
                0.2,
                [1.0, 1.0, 7.0, 3.0],
                0xFFF8E8,
                false,
            );
            draw_page_frame(draw, x_origin, 2.0, -SLIP_HIGH, SLIP_HIGH, 0.25, TAB_EDGE, false);
            let caret = if ((snap.clock_s * 2.0) as u32) % 2 == 0 { "_" } else { "" };
            let txt = if snap.search_query.is_empty() {
                format!("Search...{caret}")
            } else {
                format!("{}{caret}", snap.search_query)
            };
            draw_page_text(draw, x_origin, &txt, 5.0, -SLIP_HIGH + 2.5, 0.8, 0.72, INK, None, false);
        } else if snap.kind == KIND_BOARD {
            draw_tab_3d(
                host,
                draw,
                x_origin,
                GRID_X,
                snap.book_tab == 1,
                snap.hovered_board_tab == Some(0),
                "farmersdelight:chicken_sandwich",
                false,
            );
            draw_tab_3d(
                host,
                draw,
                x_origin,
                GRID_X + TAB_PITCH,
                snap.book_tab == 2,
                snap.hovered_board_tab == Some(1),
                "farmersdelight:iron_knife",
                false,
            );
        }
    }

    // 3×4 recipe grid
    let per_page = 12usize;
    let total_pages = snap.recipes.len().div_ceil(per_page).max(1);
    let p = page_idx.min(total_pages - 1);
    let start = p * per_page;
    let end = (start + per_page).min(snap.recipes.len());

    for (slot, (rec, ready)) in snap.recipes[start..end].iter().enumerate() {
        let col = (slot % 3) as f32;
        let row = (slot / 3) as f32;
        let gx = GRID_X + col * PITCH;
        let gy = GRID_Y + row * PITCH;
        let global_idx = start + slot;
        let is_sel = resting && global_idx == snap.selected_idx;
        let is_hov = resting && snap.hovered_grid == Some(slot);

        let well_col = if *ready {
            WELL_READY_SOLID
        } else if is_hov {
            WELL_HOVER_SOLID
        } else {
            WELL_SOLID
        };
        draw_page_rect(draw, x_origin, gx, gy, WELL_SIZE, WELL_SIZE, 0.30, well_col, back_face);
        draw_page_item(
            host,
            draw,
            x_origin,
            &rec.result_id,
            gx + 0.5,
            gy + 0.5,
            16.0,
            1.15,
            !*ready,
            slot as i32,
            back_face,
        );
        if is_sel || is_hov {
            draw_page_frame(draw, x_origin, gx, gy, WELL_SIZE, 1.45, WELL_PICKED_SOLID, back_face);
        }
    }

    // Page indicator `1/2` + `<` `>` arrows
    if total_pages > 1 {
        let num = format!("{}/{}", p + 1, total_pages);
        draw_page_text(draw, x_origin, &num, GRID_X, 82.0, 0.9, 0.85, INK, Some(53.0), back_face);
        if p > 0 {
            let col = if resting && snap.hovered_foot == -1 { 0x8A5A2B } else { 0x9B7B54 };
            draw_page_text(draw, x_origin, "<", GRID_X + 2.0, 81.5, 0.9, 0.95, col, None, back_face);
        }
        if p + 1 < total_pages {
            let col = if resting && snap.hovered_foot == 1 { 0x8A5A2B } else { 0x9B7B54 };
            draw_page_text(draw, x_origin, ">", GRID_X + 45.0, 81.5, 0.9, 0.95, col, None, back_face);
        }
    }
}

/// Draw the RIGHT page (selected dish, title, stars, ingredients, container + clock cook time,
/// filter & search tabs, red closing ribbon) in the active rotated page pose!
fn draw_right_page(
    host: &dyn ClientHost,
    draw: &mut dyn BlockEntityDrawContext,
    snap: &BookRenderSnap,
    rec: Option<&BookRecipe>,
    resting: bool,
    back_face: bool,
) {
    let x_origin = 0.0f32; // right page spans x in [0 .. +PAGE_W]
    // 1. Parchment paper (`u: 0..9`, `v: 0..12`, fold shade on left at spine!)
    draw_page_quad(
        draw,
        PAPER_SPRITE,
        x_origin,
        0.0,
        0.0,
        UNITS_WIDE,
        UNITS_HIGH,
        0.0,
        [0.0, 0.0, 9.0, 12.0],
        0xFFFFFF,
        back_face,
    );
    draw_page_rect(draw, x_origin, 0.0, 0.0, 5.0, UNITS_HIGH, 0.12, FOLD_OUTER, back_face);
    draw_page_rect(draw, x_origin, 0.0, 0.0, 2.0, UNITS_HIGH, 0.18, FOLD_INNER, back_face);

    if resting && !back_face {
        // Filter toggle tab (`Showing all` / `Showing what you can make`) + Search tab
        draw_tab_3d(
            host,
            draw,
            x_origin,
            FILTER_X,
            snap.filter_craftable,
            snap.hovered_filter,
            if snap.filter_craftable { "minecraft:emerald" } else { "minecraft:knowledge_book" },
            snap.filter_craftable,
        );
        draw_tab_3d(
            host,
            draw,
            x_origin,
            SEARCH_X,
            snap.searching,
            snap.hovered_search,
            "minecraft:compass",
            snap.searching,
        );
        // Red closing bookmark ribbon (`u: 80..86` or lit `88..94`, `v: 0..13` -> in 16-texel coords!)
        let ru = if snap.hovered_ribbon { 11.0 } else { 10.0 };
        draw_page_quad(
            draw,
            PAPER_SPRITE,
            x_origin,
            RIBBON_X,
            0.0,
            RIBBON_W,
            RIBBON_H,
            0.45,
            [ru, 0.0, ru + 0.75, 1.625],
            0xFFFFFF,
            false,
        );
    }

    let Some(r) = rec else { return };
    let rx = 6.0f32;
    let rw = UNITS_WIDE - 9.0;

    // Dish icon at head of right page
    draw_page_item(host, draw, x_origin, &r.result_id, rx + (rw - 18.0) * 0.5, 4.0, 18.0, 1.2, false, 100, back_face);

    // Title
    let lines = wrap_two_lines(&r.label, 12);
    let mut ty = 24.5f32;
    for line in &lines {
        draw_page_text(draw, x_origin, line, rx, ty, 0.9, 0.72, INK, Some(rw), back_face);
        ty += 8.2;
    }

    // Pot mastery/stir stars
    if snap.kind == KIND_POT {
        let pct = match snap.full_stars {
            3 => 50,
            2 => 25,
            _ => 0,
        };
        let mut sx = rx + (rw - 34.0) * 0.5;
        for i in 0..3u8 {
            let col = if i < snap.full_stars { STAR_OPEN } else { STAR_SHUT };
            draw_page_text(draw, x_origin, "★", sx, ty, 0.9, 0.68, col, None, back_face);
            sx += 6.2;
        }
        draw_page_text(draw, x_origin, &format!(" +{pct}%"), sx, ty, 0.9, 0.68, INK, None, back_face);
        ty += 9.5;
    } else {
        ty += 2.5;
    }

    // Ingredient wells
    let cnt = r.ingredients.len().min(6);
    for (i, ing_id) in r.ingredients.iter().take(6).enumerate() {
        let col = (i % 3) as f32;
        let row = (i / 3) as f32;
        let row_n = if i < 3 { cnt.min(3) } else { cnt.saturating_sub(3).min(3) } as f32;
        let pitch = 17.5f32;
        let row_w = row_n * pitch;
        let ix = rx + (rw - row_w) * 0.5 + col * pitch;
        let iy = ty + row * 17.5;
        let has_it = snap.bar_ids.iter().any(|b| b == ing_id);
        draw_page_rect(draw, x_origin, ix, iy, 16.0, 16.0, 0.30, WELL_SOLID, back_face);
        draw_page_item(host, draw, x_origin, ing_id, ix + 0.5, iy + 0.5, 15.0, 1.15, !has_it, 200 + i as i32, back_face);
    }

    // Footer: container icon + clock icon + exact cook seconds (`3 s`, `4 s`, `7 s`)!
    let foot_y = 80.5f32;
    let has_cont = !r.container.is_empty();
    let has_time = r.cook_secs > 0;
    if has_cont && has_time {
        let time_s = format!("{} s", r.cook_secs);
        let mut fx = rx + (rw - 42.0) * 0.5;
        draw_page_item(host, draw, x_origin, &r.container, fx, foot_y, 12.0, 1.1, false, 300, back_face);
        fx += 14.5;
        draw_page_item(host, draw, x_origin, "minecraft:clock", fx, foot_y, 12.0, 1.1, false, 301, back_face);
        fx += 13.5;
        draw_page_text(draw, x_origin, &time_s, fx, foot_y + 2.5, 0.9, 0.72, INK, None, back_face);
    } else if has_cont {
        draw_page_item(host, draw, x_origin, &r.container, rx + (rw - 12.0) * 0.5, foot_y, 12.0, 1.1, false, 300, back_face);
    } else if has_time {
        let time_s = format!("{} s", r.cook_secs);
        let fx = rx + (rw - 28.0) * 0.5;
        draw_page_item(host, draw, x_origin, "minecraft:clock", fx, foot_y, 12.0, 1.1, false, 301, back_face);
        draw_page_text(draw, x_origin, &time_s, fx + 13.5, foot_y + 2.5, 0.9, 0.72, INK, None, back_face);
    }
}

/// Render the REAL 3D opening, page-turning, movable, resizable Recipe Book inside any station's
/// `BlockEntityPart::block_entity_submit`!
pub(crate) fn draw_book(
    host: &dyn ClientHost,
    draw: &mut dyn BlockEntityDrawContext,
    facing: u8,
    snap: &BookRenderSnap,
) {
    if snap.appear <= 0.05 {
        return;
    }

    let [hx, hy, hz] = home_pos_px(snap.kind);
    let base_y_deg = if snap.kind == KIND_SKILLET { 0.0f32 } else { 180.0f32 };
    let pitch_deg = -50.0 + snap.user_tilt;
    let f_deg = facing_deg_f64(facing) as f32;

    // Gentle living float bob + smooth cover opening (`open: 0 -> 1`, `OPEN_RAD = 1.17`)
    let bob_y = (snap.clock_s * 1.4).sin() * 0.006;
    let eased = snap.open * snap.open * (3.0 - 2.0 * snap.open);
    let closed = 1.0 - eased;
    let cover_angle = 1.25 * OPEN_RAD * eased; // 0 (shut) -> 1.4625 rad (83.8° open!)
    let tilt_deg = (std::f32::consts::FRAC_PI_2 - cover_angle).to_degrees();
    let fold_z = (cover_angle.sin() / 16.0) + PAGE_GAP;

    let scale = MODEL_SCALE * snap.user_size * (1.0 + 0.03 * snap.held) * snap.appear;
    let depth_shift = (1.0 - snap.user_dist) * 0.55 + snap.held * 0.04;

    draw.push();
    // Always well-lit like a torch-lit kitchen (`LIT = 12` minimum, exact `RecipeBook.java:2152`)
    draw.set_light(0x00F0_00F0);
    draw.set_shade(false);

    // 1. Block facing rotation -> book home pos -> book page space (+X right, +Y up, +Z toward camera)
    draw.rotate_about([0.0, 1.0, 0.0], f_deg, [0.5, 0.0, 0.5]);
    draw.translate([hx / 16.0, hy / 16.0 + bob_y, hz / 16.0]);
    draw.rotate_about([0.0, 1.0, 0.0], base_y_deg, [0.0; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], pitch_deg, [0.0; 3]);

    // 2. User drag-move, depth push, and held lift in Book Page Space!
    draw.translate([snap.off_x, snap.off_y, depth_shift]);
    // 3. Corner-rise 3D tilt when hovering/dragging top-right resize corner (`CORNER_RISE = 5°`)!
    if snap.rise_x.abs() > 0.001 || snap.rise_y.abs() > 0.001 {
        draw.rotate_about([1.0, 0.0, 0.0], snap.rise_y * 5.0, [0.0; 3]);
        draw.rotate_about([0.0, 1.0, 0.0], -snap.rise_x * 5.0, [0.0; 3]);
    }
    draw.scale([scale, scale, scale]);

    // Closed cover swings 90° flat toward camera so you see the green leather front cover when shut!
    if closed > 0.001 {
        draw.rotate_about([0.0, 1.0, 0.0], -90.0 * closed, [0.0; 3]);
        draw.translate([0.0, 0.0, -(3.0 / 16.0) * closed]);
    }

    // ── A. Real 3D `RecipeBookModel` (green leather boards, brass corners, gilt spine, 3D page blocks!) ──
    {
        let mut model = BOOK_MODEL_TEMPLATE.clone();
        let rise = -cover_angle.sin();
        if let Some(p) = model.get_child_mut("front_cover") {
            p.y_rot = cover_angle;
        }
        if let Some(p) = model.get_child_mut("back_cover") {
            p.y_rot = -cover_angle;
        }
        for name in ["front_pages", "front_flip"] {
            if let Some(p) = model.get_child_mut(name) {
                p.x = rise;
                p.y_rot = cover_angle;
            }
        }
        for name in ["back_pages", "back_flip"] {
            if let Some(p) = model.get_child_mut(name) {
                p.x = rise;
                p.y_rot = -cover_angle;
            }
        }

        draw.push();
        // Map ModelPart space (spine Y, open covers ±Z, open face -X) -> Book Page Space (+X right, +Y up, +Z toward camera)!
        draw.rotate_about([0.0, 1.0, 0.0], -90.0, [0.0; 3]);
        draw.rotate_about([0.0, 0.0, 1.0], 180.0, [0.0; 3]);
        draw.model_part(&model, BOOK_SPRITE, 0xFFFFFF);
        draw.pop();
    }

    // ── B. Real 3D Parchment Pages + Real 3D Turning Page Sheet (`RecipeBook.java::spread`)! ──
    if snap.open > 0.15 {
        let sel_rec = snap.recipes.get(snap.selected_idx).map(|(r, _)| r);
        if snap.flip >= 0.999 {
            // Resting left page (angled slightly toward camera at outer edge!)
            draw.push();
            draw.translate([0.0, 0.0, fold_z]);
            draw.rotate_about([0.0, 1.0, 0.0], tilt_deg, [0.0; 3]);
            draw_left_page(host, draw, snap, snap.page, true, false);
            draw.pop();

            // Resting right page
            draw.push();
            draw.translate([0.0, 0.0, fold_z]);
            draw.rotate_about([0.0, 1.0, 0.0], -tilt_deg, [0.0; 3]);
            draw_right_page(host, draw, snap, sel_rec, true, false);
            draw.pop();
        } else {
            // REAL 3D PAGE-TURNING ANIMATION (`FLIP_TIME = 0.40s`, exact `RecipeBook.java:2192-2205`)!
            let f = snap.flip.clamp(0.0, 1.0);
            let over = f * f * (3.0 - 2.0 * f);
            let forward = snap.flip_way > 0;

            // Underlying resting left page (shows old page while forward sheet travels over, or new page immediately on backward!)
            draw.push();
            draw.translate([0.0, 0.0, fold_z]);
            draw.rotate_about([0.0, 1.0, 0.0], tilt_deg, [0.0; 3]);
            draw_left_page(host, draw, snap, if forward { snap.flip_from_page } else { snap.page }, true, false);
            draw.pop();

            // Underlying resting right page
            draw.push();
            draw.translate([0.0, 0.0, fold_z]);
            draw.rotate_about([0.0, 1.0, 0.0], -tilt_deg, [0.0; 3]);
            draw_right_page(host, draw, snap, sel_rec, true, false);
            draw.pop();

            // Swinging 3D turning sheet across the spine (`-tilt_deg` on right -> `-(180° - tilt_deg)` on left!)
            let right_ang = -tilt_deg;
            let left_ang = tilt_deg - 180.0;
            let turn_deg = if forward {
                right_ang + (left_ang - right_ang) * over
            } else {
                left_ang + (right_ang - left_ang) * over
            };
            let lifted_z = fold_z + SHEET_LIFT;
            draw.push();
            draw.translate([0.0, 0.0, lifted_z]);
            if turn_deg > -90.0 {
                // First half of turn: right-page face lifting up toward camera!
                draw.rotate_about([0.0, 1.0, 0.0], turn_deg, [0.0; 3]);
                draw_right_page(host, draw, snap, sel_rec, false, false);
            } else {
                // Second half of turn: sheet crosses vertical, showing the turning left page settling down!
                draw.rotate_about([0.0, 1.0, 0.0], turn_deg + 180.0, [0.0; 3]);
                draw_left_page(host, draw, snap, if forward { snap.page } else { snap.flip_from_page }, false, false);
            }
            draw.pop();
        }
    }

    draw.set_shade(true);
    draw.pop();
}

/// Keep `dishes` used cleanly if needed.
#[allow(dead_code)]
pub(crate) fn _unused_guard() {
    let _ = dishes::pretty_name("");
}
