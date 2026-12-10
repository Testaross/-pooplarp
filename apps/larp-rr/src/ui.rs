//! Custom obsidian & emerald/cyan sidebar launcher UI for LARP-RR, rendered via `larp_imgui::PanelView`
//! with exact Rust-side hit-testing, dynamic pill sizing, strict text bounds, and an in-app
//! shader pre-compilation progress modal.

use larp_imgui::{Align, Font, PanelRect, PanelText, PanelView};

use crate::sys::PrecompileProgress;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitTarget {
    None,
    Tab(usize),
    Row(usize),
    RowPrev(usize),
    RowNext(usize),
    PlayX,
    PlayS,
    Precompile,
    ResetSelected,
    ModalAction,
}

#[derive(Clone, Copy, Debug)]
pub struct HitBox {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub target: HitTarget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Good,
    Warn,
    Accent,
}

#[derive(Clone, Debug)]
pub struct RowModel {
    pub label: String,
    pub value: String,
    pub is_switch: bool,
    pub switch_on: bool,
    pub is_action: bool,
    pub is_default: bool,
    pub badge_tone: BadgeTone,
    #[allow(dead_code)]
    pub index: usize,
    #[allow(dead_code)]
    pub count: usize,
    pub about: String,
    pub status: String,
}

pub struct UiModel<'a> {
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub tabs: &'a [&'a str],
    pub active_tab: usize,
    pub rows: &'a [RowModel],
    pub selected: usize,
    pub hovered: HitTarget,
    pub scroll: usize,
    pub visible_rows: usize,
    pub gpu_name: &'a str,
    pub ready: bool,
    pub ready_msg: &'a str,
    pub game_running: bool,
    pub precompiling: bool,
    pub modal: Option<&'a PrecompileProgress>,
    pub toast: Option<(&'a str, BadgeTone)>,
}

/// Converts `(r, g, b, a)` to ImGui ABGR `u32` (red in low byte).
pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) | ((a as u32) << 24)
}

// --- LARP-RR Obsidian + Cyan/Emerald Palette ---
const BG_SIDEBAR: u32 = rgba(10, 14, 21, 255);
const BG_MAIN: u32 = rgba(16, 22, 32, 255);
const BG_HEADER: u32 = rgba(13, 18, 27, 255);
const BG_CARD: u32 = rgba(22, 30, 44, 255);
const BG_CARD_HOVER: u32 = rgba(28, 39, 57, 255);
const BG_CARD_SEL: u32 = rgba(26, 42, 60, 255);
const BG_INSPECTOR: u32 = rgba(11, 16, 24, 255);
const BG_MODAL: u32 = rgba(15, 22, 34, 255);
const BORDER_SUBTLE: u32 = rgba(38, 52, 74, 255);
const BORDER_ACCENT: u32 = rgba(24, 214, 181, 255);

const ACCENT_CYAN: u32 = rgba(24, 214, 181, 255);
const ACCENT_SKY: u32 = rgba(56, 189, 248, 255);
const ACCENT_EMERALD: u32 = rgba(16, 185, 129, 255);
const ACCENT_EMERALD_HOVER: u32 = rgba(26, 212, 150, 255);
const ACCENT_AMBER: u32 = rgba(245, 179, 66, 255);
const ACCENT_RED: u32 = rgba(235, 87, 107, 255);

const BTN_DARK_BG: u32 = rgba(21, 33, 49, 255);
const BTN_DARK_HOVER: u32 = rgba(30, 48, 70, 255);
const BTN_PRECOMP_BG: u32 = rgba(20, 32, 54, 255);
const BTN_PRECOMP_HOVER: u32 = rgba(28, 46, 76, 255);
const BTN_CANCEL_BG: u32 = rgba(48, 20, 28, 255);
const BTN_CANCEL_HOVER: u32 = rgba(68, 26, 36, 255);
const BTN_DISABLED_BG: u32 = rgba(26, 31, 42, 255);

const TEXT_PRIMARY: u32 = rgba(240, 245, 252, 255);
const TEXT_SECONDARY: u32 = rgba(166, 182, 204, 255);
const TEXT_MUTED: u32 = rgba(110, 126, 150, 255);
const TEXT_DARK: u32 = rgba(8, 16, 20, 255);

fn rect(rects: &mut Vec<PanelRect>, x0: f32, y0: f32, x1: f32, y1: f32, col: u32) {
    if x1 > x0 && y1 > y0 {
        rects.push(PanelRect { x0: x0.round(), y0: y0.round(), x1: x1.round(), y1: y1.round(), rgba: col });
    }
}

fn border_box(rects: &mut Vec<PanelRect>, x0: f32, y0: f32, x1: f32, y1: f32, fill: u32, stroke: u32, bw: f32) {
    let bw = bw.max(1.0).round();
    rect(rects, x0, y0, x1, y1, fill);
    rect(rects, x0, y0, x1, y0 + bw, stroke);
    rect(rects, x0, y1 - bw, x1, y1, stroke);
    rect(rects, x0, y0, x0 + bw, y1, stroke);
    rect(rects, x1 - bw, y0, x1, y1, stroke);
}

fn text(
    texts: &mut Vec<PanelText>,
    s: impl Into<String>,
    x: f32,
    baseline: f32,
    cap: f32,
    col: u32,
    font: Font,
    align: Align,
) {
    texts.push(PanelText {
        text: s.into(),
        x: x.round(),
        baseline: baseline.round(),
        cap: cap.round().max(8.0),
        rgba: col,
        font,
        align,
    });
}

/// Truncates `s` on the right with an ellipsis so it never exceeds `max_chars`.
fn clip_right(s: &str, max_chars: usize) -> String {
    if max_chars <= 1 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('\u{2026}');
        out
    }
}

/// Estimates pixel width conservatively for a given font & cap height so containers always
/// enclose their text cleanly without spillover.
fn approx_width(s: &str, cap: f32, font: Font) -> f32 {
    let factor = match font {
        Font::Mono => 0.88,
        Font::Head => 0.72,
        Font::Body | Font::Bold => 0.76,
    };
    s.chars().count() as f32 * cap * factor
}

fn wrap_to_width(s: &str, max_px: f32, cap: f32) -> Vec<String> {
    let max_chars = ((max_px / (cap * 0.74)).floor() as usize).max(24);
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > max_chars {
            lines.push(cur);
            cur = word.to_owned();
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn tone_color(tone: BadgeTone) -> u32 {
    match tone {
        BadgeTone::Neutral => TEXT_SECONDARY,
        BadgeTone::Good => ACCENT_EMERALD,
        BadgeTone::Warn => ACCENT_AMBER,
        BadgeTone::Accent => ACCENT_CYAN,
    }
}

pub fn hit_test(boxes: &[HitBox], x: f32, y: f32) -> HitTarget {
    for b in boxes.iter().rev() {
        if x >= b.x0 && x < b.x1 && y >= b.y0 && y < b.y1 {
            return b.target;
        }
    }
    HitTarget::None
}

pub fn build(m: &UiModel<'_>) -> (PanelView, Vec<HitBox>) {
    let k = m.scale.max(0.75);
    let w = m.width;
    let h = m.height;
    let mut rects = Vec::with_capacity(160);
    let mut texts = Vec::with_capacity(110);
    let mut hits = Vec::with_capacity(56);

    let sidebar_w = (268.0 * k).round();
    let header_h = (72.0 * k).round();
    let inspector_h = (162.0 * k).round();

    // Base surfaces
    rect(&mut rects, 0.0, 0.0, w, h, BG_MAIN);
    rect(&mut rects, 0.0, 0.0, sidebar_w, h, BG_SIDEBAR);
    rect(&mut rects, sidebar_w, 0.0, sidebar_w + 1.0, h, BORDER_SUBTLE);
    rect(&mut rects, sidebar_w + 1.0, 0.0, w, header_h, BG_HEADER);
    rect(&mut rects, sidebar_w + 1.0, header_h, w, header_h + 1.0, BORDER_SUBTLE);

    // --- Sidebar Header: Brand ---
    let pad_s = 18.0 * k;
    rect(&mut rects, pad_s, 18.0 * k, pad_s + 4.0 * k, 56.0 * k, ACCENT_CYAN);
    text(&mut texts, "LARP-RR", pad_s + 14.0 * k, 40.0 * k, 22.0 * k, TEXT_PRIMARY, Font::Head, Align::Left);
    text(
        &mut texts,
        "DLSS 4.5 RAY RECONSTRUCTION",
        pad_s + 14.0 * k,
        55.0 * k,
        8.5 * k,
        ACCENT_CYAN,
        Font::Mono,
        Align::Left,
    );

    // Status pill under brand
    let pill_y = 68.0 * k;
    let pill_h = 26.0 * k;
    let status_col = if m.ready { ACCENT_EMERALD } else { ACCENT_AMBER };
    let status_bg = if m.ready { rgba(14, 42, 36, 255) } else { rgba(46, 35, 16, 255) };
    let status_txt = if m.game_running {
        "GAME RUNNING"
    } else if m.precompiling {
        "PRE-COMPILING"
    } else if m.ready {
        "READY TO LAUNCH"
    } else {
        "SETUP REQUIRED"
    };
    border_box(&mut rects, pad_s, pill_y, sidebar_w - pad_s, pill_y + pill_h, status_bg, status_col, 1.0);
    rect(&mut rects, pad_s + 10.0 * k, pill_y + 10.0 * k, pad_s + 16.0 * k, pill_y + 16.0 * k, status_col);
    text(&mut texts, status_txt, pad_s + 24.0 * k, pill_y + 17.5 * k, 9.5 * k, status_col, Font::Mono, Align::Left);

    // --- Sidebar Navigation Tabs ---
    let nav_top = 110.0 * k;
    let nav_h = 40.0 * k;
    let nav_gap = 5.0 * k;
    for (i, &name) in m.tabs.iter().enumerate() {
        let y0 = nav_top + i as f32 * (nav_h + nav_gap);
        let y1 = y0 + nav_h;
        let active = i == m.active_tab;
        let hovered = m.hovered == HitTarget::Tab(i);
        if active {
            rect(&mut rects, 12.0 * k, y0, sidebar_w - 12.0 * k, y1, rgba(20, 36, 48, 255));
            rect(&mut rects, 12.0 * k, y0 + 6.0 * k, 15.5 * k, y1 - 6.0 * k, ACCENT_CYAN);
        } else if hovered {
            rect(&mut rects, 12.0 * k, y0, sidebar_w - 12.0 * k, y1, rgba(18, 26, 38, 255));
        }
        let col = if active || hovered { TEXT_PRIMARY } else { TEXT_SECONDARY };
        text(
            &mut texts,
            name,
            26.0 * k,
            y0 + nav_h * 0.5 + 5.5 * k,
            13.0 * k,
            col,
            if active { Font::Head } else { Font::Body },
            Align::Left,
        );
        hits.push(HitBox { x0: 12.0 * k, y0, x1: sidebar_w - 12.0 * k, y1, target: HitTarget::Tab(i) });
    }

    // --- Sidebar Pinned Action Dock (Bottom) ---
    let dock_pad = 16.0 * k;
    let btn_x0 = dock_pad;
    let btn_x1 = sidebar_w - dock_pad;
    let btn_h_play = 44.0 * k;
    let btn_h_sub = 38.0 * k;
    let btn_gap = 10.0 * k;

    let precomp_y1 = h - dock_pad;
    let precomp_y0 = precomp_y1 - btn_h_sub;
    let plays_y1 = precomp_y0 - btn_gap;
    let plays_y0 = plays_y1 - btn_h_sub;
    let playx_y1 = plays_y0 - btn_gap;
    let playx_y0 = playx_y1 - btn_h_play;

    rect(&mut rects, dock_pad, playx_y0 - 14.0 * k, sidebar_w - dock_pad, playx_y0 - 13.0 * k, BORDER_SUBTLE);

    // PLAY SERIES X button
    let playx_bg = if !m.ready || m.game_running || m.precompiling {
        BTN_DISABLED_BG
    } else if m.hovered == HitTarget::PlayX {
        ACCENT_EMERALD_HOVER
    } else {
        ACCENT_EMERALD
    };
    let playx_fg = if !m.ready || m.game_running || m.precompiling { TEXT_MUTED } else { TEXT_DARK };
    rect(&mut rects, btn_x0, playx_y0, btn_x1, playx_y1, playx_bg);
    text(
        &mut texts,
        if m.game_running { "GAME RUNNING" } else { "PLAY SERIES X" },
        btn_x0 + 14.0 * k,
        playx_y0 + btn_h_play * 0.5 + 5.5 * k,
        13.5 * k,
        playx_fg,
        Font::Head,
        Align::Left,
    );
    text(
        &mut texts,
        "4K / RT",
        btn_x1 - 12.0 * k,
        playx_y0 + btn_h_play * 0.5 + 4.0 * k,
        9.5 * k,
        playx_fg,
        Font::Mono,
        Align::Right,
    );
    hits.push(HitBox { x0: btn_x0, y0: playx_y0, x1: btn_x1, y1: playx_y1, target: HitTarget::PlayX });

    // PLAY SERIES S button
    let plays_bg = if !m.ready || m.game_running || m.precompiling {
        BTN_DISABLED_BG
    } else if m.hovered == HitTarget::PlayS {
        BTN_DARK_HOVER
    } else {
        BTN_DARK_BG
    };
    let plays_stroke = if !m.ready || m.game_running || m.precompiling { BORDER_SUBTLE } else { ACCENT_CYAN };
    let plays_fg = if !m.ready || m.game_running || m.precompiling { TEXT_MUTED } else { TEXT_PRIMARY };
    border_box(&mut rects, btn_x0, plays_y0, btn_x1, plays_y1, plays_bg, plays_stroke, 1.0);
    text(
        &mut texts,
        "PLAY SERIES S",
        btn_x0 + 14.0 * k,
        plays_y0 + btn_h_sub * 0.5 + 5.0 * k,
        12.0 * k,
        plays_fg,
        Font::Head,
        Align::Left,
    );
    text(
        &mut texts,
        "LOW VRAM",
        btn_x1 - 12.0 * k,
        plays_y0 + btn_h_sub * 0.5 + 3.5 * k,
        9.0 * k,
        if m.ready && !m.game_running && !m.precompiling { ACCENT_CYAN } else { TEXT_MUTED },
        Font::Mono,
        Align::Right,
    );
    hits.push(HitBox { x0: btn_x0, y0: plays_y0, x1: btn_x1, y1: plays_y1, target: HitTarget::PlayS });

    // PRE-COMPILE SHADERS button
    let pc_bg = if m.precompiling {
        rgba(46, 36, 16, 255)
    } else if m.hovered == HitTarget::Precompile {
        BTN_PRECOMP_HOVER
    } else {
        BTN_PRECOMP_BG
    };
    let pc_stroke = if m.precompiling { ACCENT_AMBER } else { ACCENT_SKY };
    let pc_fg = if m.precompiling { ACCENT_AMBER } else { ACCENT_SKY };
    border_box(&mut rects, btn_x0, precomp_y0, btn_x1, precomp_y1, pc_bg, pc_stroke, 1.0);
    text(
        &mut texts,
        if m.precompiling { "PRE-COMPILING..." } else { "PRE-COMPILE SHADERS" },
        btn_x0 + 14.0 * k,
        precomp_y0 + btn_h_sub * 0.5 + 4.5 * k,
        11.5 * k,
        pc_fg,
        Font::Head,
        Align::Left,
    );
    hits.push(HitBox { x0: btn_x0, y0: precomp_y0, x1: btn_x1, y1: precomp_y1, target: HitTarget::Precompile });

    // --- Main Header ---
    let main_x0 = sidebar_w + 26.0 * k;
    let main_x1 = w - 26.0 * k;
    let tab_title = m.tabs.get(m.active_tab).copied().unwrap_or("");
    text(&mut texts, tab_title.to_uppercase(), main_x0, 34.0 * k, 18.0 * k, TEXT_PRIMARY, Font::Head, Align::Left);
    text(
        &mut texts,
        clip_right(m.gpu_name, 56),
        main_x0,
        55.0 * k,
        10.5 * k,
        TEXT_MUTED,
        Font::Mono,
        Align::Left,
    );
    text(
        &mut texts,
        "Click / Wheel  |  R: Reset  |  Q/E: Tabs",
        main_x1,
        42.0 * k,
        10.5 * k,
        TEXT_MUTED,
        Font::Body,
        Align::Right,
    );

    // --- Option Rows List ---
    let list_y0 = header_h + 16.0 * k;
    let list_y1 = h - inspector_h - 14.0 * k;
    let row_gap = 6.0 * k;
    let avail_h = (list_y1 - list_y0).max(120.0);
    let visible = m.visible_rows.max(1);
    let row_h = ((avail_h - (visible.saturating_sub(1) as f32) * row_gap) / visible as f32)
        .clamp(38.0 * k, 48.0 * k)
        .floor();

    let total_rows = m.rows.len();
    let has_scroll = total_rows > visible;
    let row_x1 = if has_scroll { main_x1 - 16.0 * k } else { main_x1 };
    let row_w = row_x1 - main_x0;

    let end = (m.scroll + visible).min(total_rows);
    for (slot, idx) in (m.scroll..end).enumerate() {
        let r = &m.rows[idx];
        let ry0 = list_y0 + slot as f32 * (row_h + row_gap);
        let ry1 = ry0 + row_h;
        if ry1 > list_y1 + 1.0 {
            break;
        }
        let selected = idx == m.selected;
        let row_hov = matches!(
            m.hovered,
            HitTarget::Row(i) | HitTarget::RowPrev(i) | HitTarget::RowNext(i) if i == idx
        );

        let fill = if selected {
            BG_CARD_SEL
        } else if row_hov {
            BG_CARD_HOVER
        } else {
            BG_CARD
        };
        let stroke = if selected { rgba(34, 96, 110, 255) } else { BORDER_SUBTLE };
        border_box(&mut rects, main_x0, ry0, row_x1, ry1, fill, stroke, 1.0);
        if selected {
            rect(&mut rects, main_x0, ry0, main_x0 + 3.5 * k, ry1, BORDER_ACCENT);
        }

        // Full row hit box (added before prev/next arrows so arrows win)
        hits.push(HitBox { x0: main_x0, y0: ry0, x1: row_x1, y1: ry1, target: HitTarget::Row(idx) });

        let mid_y = ry0 + row_h * 0.5;
        let right_reserved_w: f32;

        if r.is_action {
            let cap = 11.0 * k;
            let max_pill_w = (row_w * 0.44).clamp(150.0 * k, 360.0 * k);
            let max_chars = (((max_pill_w - 28.0 * k) / (cap * 0.88)).floor() as usize).max(12);
            let shown_val = clip_right(&r.value, max_chars);
            let text_w = approx_width(&shown_val, cap, Font::Mono);
            let pill_w = (text_w + 28.0 * k).clamp(112.0 * k, max_pill_w);
            let px1 = row_x1 - 14.0 * k;
            let px0 = px1 - pill_w;
            let py0 = ry0 + 7.0 * k;
            let py1 = ry1 - 7.0 * k;
            let col = tone_color(r.badge_tone);
            border_box(&mut rects, px0, py0, px1, py1, rgba(16, 24, 36, 255), col, 1.0);
            text(&mut texts, shown_val, px1 - 12.0 * k, mid_y + 4.0 * k, cap, col, Font::Mono, Align::Right);
            right_reserved_w = pill_w + 28.0 * k;
        } else if r.is_switch {
            let sw_w = 60.0 * k;
            let sw_h = 24.0 * k;
            let sx1 = row_x1 - 14.0 * k;
            let sx0 = sx1 - sw_w;
            let sy0 = mid_y - sw_h * 0.5;
            let sy1 = sy0 + sw_h;
            let bg = if r.switch_on { rgba(14, 58, 46, 255) } else { rgba(28, 34, 46, 255) };
            let st = if r.switch_on { ACCENT_EMERALD } else { BORDER_SUBTLE };
            border_box(&mut rects, sx0, sy0, sx1, sy1, bg, st, 1.0);
            let knob_w = 22.0 * k;
            let kx0 = if r.switch_on { sx1 - knob_w - 3.0 * k } else { sx0 + 3.0 * k };
            rect(
                &mut rects,
                kx0,
                sy0 + 3.0 * k,
                kx0 + knob_w,
                sy1 - 3.0 * k,
                if r.switch_on { ACCENT_EMERALD } else { TEXT_MUTED },
            );
            text(
                &mut texts,
                &r.value,
                sx0 - 14.0 * k,
                mid_y + 4.5 * k,
                12.5 * k,
                if r.switch_on { ACCENT_CYAN } else { TEXT_SECONDARY },
                Font::Body,
                Align::Right,
            );
            right_reserved_w = sw_w + approx_width(&r.value, 12.5 * k, Font::Body) + 42.0 * k;
        } else {
            let arrow_w = 28.0 * k;
            let arrow_h = 26.0 * k;
            let ay0 = mid_y - arrow_h * 0.5;
            let ay1 = ay0 + arrow_h;
            let rx1 = row_x1 - 14.0 * k;
            let rx0 = rx1 - arrow_w;
            let lx1 = rx0 - 6.0 * k;
            let lx0 = lx1 - arrow_w;

            let hov_r = m.hovered == HitTarget::RowNext(idx);
            let hov_l = m.hovered == HitTarget::RowPrev(idx);
            border_box(
                &mut rects,
                lx0,
                ay0,
                lx1,
                ay1,
                if hov_l { BTN_DARK_HOVER } else { BG_HEADER },
                if hov_l { ACCENT_CYAN } else { BORDER_SUBTLE },
                1.0,
            );
            text(
                &mut texts,
                "<",
                lx0 + 9.0 * k,
                mid_y + 4.5 * k,
                12.5 * k,
                if hov_l { ACCENT_CYAN } else { TEXT_PRIMARY },
                Font::Mono,
                Align::Left,
            );
            hits.push(HitBox { x0: lx0, y0: ry0, x1: lx1, y1: ry1, target: HitTarget::RowPrev(idx) });

            border_box(
                &mut rects,
                rx0,
                ay0,
                rx1,
                ay1,
                if hov_r { BTN_DARK_HOVER } else { BG_HEADER },
                if hov_r { ACCENT_CYAN } else { BORDER_SUBTLE },
                1.0,
            );
            text(
                &mut texts,
                ">",
                rx0 + 9.0 * k,
                mid_y + 4.5 * k,
                12.5 * k,
                if hov_r { ACCENT_CYAN } else { TEXT_PRIMARY },
                Font::Mono,
                Align::Left,
            );
            hits.push(HitBox { x0: rx0, y0: ry0, x1: rx1, y1: ry1, target: HitTarget::RowNext(idx) });

            let val_cap = 12.0 * k;
            let max_val_px = (row_w * 0.44).max(160.0 * k);
            let max_val_chars = ((max_val_px / (val_cap * 0.74)).floor() as usize).max(16);
            let shown_val = clip_right(&r.value, max_val_chars);
            let val_col = if r.is_default { TEXT_SECONDARY } else { ACCENT_CYAN };
            text(&mut texts, &shown_val, lx0 - 14.0 * k, mid_y + 4.5 * k, val_cap, val_col, Font::Body, Align::Right);
            right_reserved_w = (row_x1 - lx0) + approx_width(&shown_val, val_cap, Font::Body) + 32.0 * k;
        }

        // Row label bounded safely away from the right control
        let label_cap = 13.0 * k;
        let max_label_px = (row_w - right_reserved_w - 28.0 * k).max(140.0 * k);
        let max_label_chars = ((max_label_px / (label_cap * 0.74)).floor() as usize).max(16);
        text(
            &mut texts,
            clip_right(&r.label, max_label_chars),
            main_x0 + 18.0 * k,
            mid_y + 5.0 * k,
            label_cap,
            if selected { TEXT_PRIMARY } else { rgba(215, 224, 236, 255) },
            Font::Body,
            Align::Left,
        );
    }

    // Scrollbar when rows overflow
    if has_scroll {
        let sb_x0 = main_x1 - 6.0 * k;
        let sb_x1 = main_x1;
        let track_h = (visible as f32) * row_h + (visible.saturating_sub(1) as f32) * row_gap;
        rect(&mut rects, sb_x0, list_y0, sb_x1, list_y0 + track_h, rgba(24, 32, 46, 255));
        let thumb_h = (track_h * (visible as f32 / total_rows as f32)).max(24.0 * k);
        let max_scroll = (total_rows - visible).max(1) as f32;
        let thumb_y = list_y0 + (track_h - thumb_h) * (m.scroll as f32 / max_scroll);
        rect(&mut rects, sb_x0, thumb_y, sb_x1, thumb_y + thumb_h, ACCENT_CYAN);
    }

    // --- Bottom Inspector Panel ---
    let insp_y0 = h - inspector_h;
    rect(&mut rects, sidebar_w + 1.0, insp_y0, w, h, BG_INSPECTOR);
    rect(&mut rects, sidebar_w + 1.0, insp_y0, w, insp_y0 + 1.0, BORDER_SUBTLE);
    rect(&mut rects, main_x0, insp_y0 + 16.0 * k, main_x0 + 3.0 * k, h - 16.0 * k, ACCENT_CYAN);

    if let Some(sel) = m.rows.get(m.selected) {
        text(
            &mut texts,
            clip_right(&sel.label.to_uppercase(), 48),
            main_x0 + 14.0 * k,
            insp_y0 + 30.0 * k,
            13.0 * k,
            ACCENT_CYAN,
            Font::Head,
            Align::Left,
        );
        if !sel.is_action {
            let rb_w = 136.0 * k;
            let rb_h = 26.0 * k;
            let rx1 = main_x1;
            let rx0 = rx1 - rb_w;
            let ry0 = insp_y0 + 12.0 * k;
            let ry1 = ry0 + rb_h;
            let hov = m.hovered == HitTarget::ResetSelected;
            border_box(
                &mut rects,
                rx0,
                ry0,
                rx1,
                ry1,
                if hov { BTN_DARK_HOVER } else { BG_CARD },
                if hov { ACCENT_CYAN } else { BORDER_SUBTLE },
                1.0,
            );
            text(
                &mut texts,
                "RESET DEFAULT",
                rx1 - 14.0 * k,
                ry0 + 17.5 * k,
                9.5 * k,
                if hov { ACCENT_CYAN } else { TEXT_SECONDARY },
                Font::Mono,
                Align::Right,
            );
            hits.push(HitBox { x0: rx0, y0: ry0, x1: rx1, y1: ry1, target: HitTarget::ResetSelected });
        }

        // Wrapped description strictly inside inspector width
        let desc_cap = 12.0 * k;
        let desc_w = (main_x1 - main_x0 - 28.0 * k).max(300.0 * k);
        let lines = wrap_to_width(&sel.about, desc_w, desc_cap);
        for (li, line) in lines.iter().take(3).enumerate() {
            text(
                &mut texts,
                line,
                main_x0 + 14.0 * k,
                insp_y0 + 54.0 * k + li as f32 * 21.0 * k,
                desc_cap,
                TEXT_PRIMARY,
                Font::Body,
                Align::Left,
            );
        }

        // Footer status line strictly truncated away from the row counter
        let (foot_raw, foot_col) = if let Some((msg, tone)) = m.toast {
            (msg, tone_color(tone))
        } else if !m.ready {
            (m.ready_msg, ACCENT_AMBER)
        } else {
            (sel.status.as_str(), tone_color(sel.badge_tone))
        };
        let foot_cap = 10.5 * k;
        let foot_max_px = (main_x1 - main_x0 - 110.0 * k).max(220.0 * k);
        let foot_max_chars = ((foot_max_px / (foot_cap * 0.88)).floor() as usize).max(24);
        text(
            &mut texts,
            clip_right(foot_raw, foot_max_chars),
            main_x0 + 14.0 * k,
            h - 17.0 * k,
            foot_cap,
            if foot_col == TEXT_SECONDARY { ACCENT_SKY } else { foot_col },
            Font::Mono,
            Align::Left,
        );

        text(
            &mut texts,
            format!("{} / {}", m.selected + 1, m.rows.len()),
            main_x1,
            h - 17.0 * k,
            10.5 * k,
            TEXT_MUTED,
            Font::Mono,
            Align::Right,
        );
    }

    // --- Modal Overlay: Shader Pre-Compilation Progress Popup ---
    if let Some(prog) = m.modal {
        // `larp_panel_draw` renders all rects before all texts, so clear background texts while
        // the modal is open to prevent underlying labels from drawing on top of the modal card.
        hits.clear();
        texts.clear();
        rect(&mut rects, 0.0, 0.0, w, h, rgba(5, 8, 14, 232));

        let mw = (580.0 * k).min(w - 40.0 * k);
        let mh = 252.0 * k;
        let mx0 = ((w - mw) * 0.5).round();
        let my0 = ((h - mh) * 0.5).round();
        let mx1 = mx0 + mw;
        let my1 = my0 + mh;
        let mpad = 28.0 * k;

        let border_col = match prog.phase.as_str() {
            "done" => ACCENT_EMERALD,
            "error" => ACCENT_RED,
            "cancelled" => ACCENT_AMBER,
            _ => ACCENT_CYAN,
        };
        border_box(&mut rects, mx0, my0, mx1, my1, BG_MODAL, border_col, 2.0);
        rect(&mut rects, mx0, my0, mx1, my0 + 4.0 * k, border_col);

        let title = match prog.phase.as_str() {
            "done" => "PRE-COMPILATION COMPLETE",
            "cancelled" => "PRE-COMPILATION CANCELLED",
            "error" => "PRE-COMPILATION ERROR",
            "scanning" => "SCANNING GAME SHADERS (STAGE 1/2)...",
            "pipelines" => "PRE-COMPILING PIPELINES (STAGE 2/2)",
            _ => "PRE-COMPILING SHADERS (STAGE 1/2)",
        };
        text(&mut texts, title, mx0 + mpad, my0 + 42.0 * k, 15.5 * k, TEXT_PRIMARY, Font::Head, Align::Left);

        let (pct, count_line, detail_line) = if prog.phase == "scanning" {
            let p = if prog.total > 0 {
                (prog.done as f32 / prog.total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (
                p,
                format!("Scanning files: {} / {}", fmt_num(prog.done), fmt_num(prog.total.max(1))),
                format!("Unique shaders discovered so far: {}", fmt_num(prog.cached)),
            )
        } else {
            let p = if prog.total > 0 {
                (prog.done as f32 / prog.total as f32).clamp(0.0, 1.0)
            } else if prog.finished && !prog.cancelled && prog.exit_code == Some(0) {
                1.0
            } else {
                0.0
            };
            let noun = if prog.phase == "pipelines" { "Pipelines" } else { "Shaders" };
            let count_str = if prog.total > 0 {
                format!("{noun} compiled: {} / {}", fmt_num(prog.done), fmt_num(prog.total))
            } else {
                "Preparing shader & pipeline cache...".to_owned()
            };
            let eta_str = if prog.finished {
                match prog.phase.as_str() {
                    "done" => "Saved to cache\\shaders\\".to_owned(),
                    "cancelled" => "Cancelled by user".to_owned(),
                    _ => format!("Exit code {}", prog.exit_code.unwrap_or(1)),
                }
            } else if prog.eta_secs > 0 {
                format!("ETA ~{}s", prog.eta_secs)
            } else {
                "Estimating...".to_owned()
            };
            let det = format!(
                "Already cached: {}   |   Newly compiled: {}   |   {eta_str}",
                fmt_num(prog.cached),
                fmt_num(prog.compiled),
            );
            (p, count_str, det)
        };

        // Count line (left) + large percentage (right)
        text(&mut texts, count_line, mx0 + mpad, my0 + 84.0 * k, 13.0 * k, TEXT_PRIMARY, Font::Body, Align::Left);
        text(
            &mut texts,
            format!("{:.1}%", pct * 100.0),
            mx1 - mpad,
            my0 + 85.0 * k,
            16.0 * k,
            border_col,
            Font::Mono,
            Align::Right,
        );

        // Progress bar track + smooth fill
        let bar_x0 = mx0 + mpad;
        let bar_x1 = mx1 - mpad;
        let bar_y0 = my0 + 102.0 * k;
        let bar_y1 = bar_y0 + 24.0 * k;
        border_box(&mut rects, bar_x0, bar_y0, bar_x1, bar_y1, rgba(8, 12, 20, 255), BORDER_SUBTLE, 1.0);
        let fill_w = ((bar_x1 - bar_x0 - 4.0 * k) * pct).round();
        if fill_w > 0.0 {
            rect(&mut rects, bar_x0 + 2.0 * k, bar_y0 + 2.0 * k, bar_x0 + 2.0 * k + fill_w, bar_y1 - 2.0 * k, border_col);
        }

        // Live stats / detail line
        text(
            &mut texts,
            clip_right(&detail_line, 66),
            mx0 + mpad,
            my0 + 154.0 * k,
            10.5 * k,
            TEXT_SECONDARY,
            Font::Mono,
            Align::Left,
        );

        // Bottom button: CANCEL while running, CLOSE when finished
        let b_w = 148.0 * k;
        let b_h = 38.0 * k;
        let bx1 = mx1 - mpad;
        let bx0 = bx1 - b_w;
        let by1 = my1 - 22.0 * k;
        let by0 = by1 - b_h;
        let hov = m.hovered == HitTarget::ModalAction;
        if prog.finished {
            let bg = if hov { ACCENT_EMERALD_HOVER } else { ACCENT_EMERALD };
            rect(&mut rects, bx0, by0, bx1, by1, bg);
            text(
                &mut texts,
                "CLOSE",
                bx0 + 48.0 * k,
                by0 + b_h * 0.5 + 5.0 * k,
                13.0 * k,
                TEXT_DARK,
                Font::Head,
                Align::Left,
            );
        } else {
            let bg = if hov { BTN_CANCEL_HOVER } else { BTN_CANCEL_BG };
            border_box(&mut rects, bx0, by0, bx1, by1, bg, ACCENT_RED, 1.0);
            text(
                &mut texts,
                "CANCEL",
                bx0 + 44.0 * k,
                by0 + b_h * 0.5 + 5.0 * k,
                13.0 * k,
                ACCENT_RED,
                Font::Head,
                Align::Left,
            );
        }
        hits.push(HitBox { x0: bx0, y0: by0, x1: bx1, y1: by1, target: HitTarget::ModalAction });
    }

    let panel = PanelView { x0: 0.0, y0: 0.0, x1: w, y1: h, rects, texts };
    (panel, hits)
}
