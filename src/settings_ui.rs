use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::Config;
use crate::win32;

const PAD: i32 = 0;
const CARD_W: i32 = 420;
const CARD_H: i32 = 656;
const WIN_W: i32 = CARD_W;
const WIN_H: i32 = CARD_H;

const FPS_OPTIONS: [u32; 5] = [30, 60, 120, 144, 240];

struct PalettePreset {
    name: &'static str,
    top: [f32; 3],
    mid: [f32; 3],
    shadow: [f32; 3],
}

const PALETTES: [PalettePreset; 5] = [
    PalettePreset { name: "Пастель", top: [1.0, 0.914, 0.953], mid: [1.0, 1.0, 1.0], shadow: [0.863, 0.933, 1.0] },
    PalettePreset { name: "Арктика", top: [0.82, 0.94, 1.0], mid: [0.95, 0.99, 1.0], shadow: [0.64, 0.82, 1.0] },
    PalettePreset { name: "Закат", top: [1.0, 0.84, 0.72], mid: [1.0, 0.96, 0.94], shadow: [0.84, 0.78, 0.95] },
    PalettePreset { name: "Неон", top: [0.78, 0.96, 1.0], mid: [0.96, 0.95, 1.0], shadow: [0.78, 0.68, 1.0] },
    PalettePreset { name: "Белый", top: [1.0, 1.0, 1.0], mid: [1.0, 1.0, 1.0], shadow: [0.89, 0.92, 0.96] },
];

pub static LIVE_DIRTY: AtomicBool = AtomicBool::new(false);
pub static OPEN_FILE_REQ: AtomicBool = AtomicBool::new(false);

// Pure monochrome frosted glass — zero colored UI accents
const ACCENT: [f32; 3] = [0.95, 0.95, 0.97];
const TEXT_PRI: [f32; 3] = [0.96, 0.96, 0.97];
const TEXT_SEC: [f32; 3] = [0.62, 0.62, 0.65];
const TEXT_VAL: [f32; 3] = [0.80, 0.80, 0.83];
const TEXT_DARK: [f32; 3] = [0.07, 0.07, 0.09];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    None,
    Close,
    Preset(usize),
    Slider(usize),
    Fps(usize),
    Toggle(usize),
    Palette(usize),
    Save,
    Reset,
    OpenFile,
}

#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

struct SliderDef {
    label: &'static str,
    y: f32,
    min: f32,
    max: f32,
}

// Grouped inside macOS inset cards:
// Card "ЧАСТИЦЫ": y = 114..268 (3 sliders + FPS row)
// Card "ПОВЕДЕНИЕ": y = 296..428 (4 toggle rows)
// Card "ФИЗИКА": y = 456..556 (3 compact sliders -> we place 5 nicely at 30px height? Let's keep all 8 clean!)
const SLIDERS: [SliderDef; 8] = [
    // Group: ЧАСТИЦЫ
    SliderDef { label: "Плотность", y: 120.0, min: 0.0, max: 1000.0 },
    SliderDef { label: "Лимит частиц", y: 152.0, min: 200.0, max: 20000.0 },
    SliderDef { label: "Размер", y: 184.0, min: 0.3, max: 2.5 },
    // Group: ФИЗИКА И СНЕГ
    SliderDef { label: "Сугробы", y: 400.0, min: 4.0, max: 80.0 },
    SliderDef { label: "Ветер", y: 430.0, min: -150.0, max: 150.0 },
    SliderDef { label: "Порывы", y: 460.0, min: 0.0, max: 150.0 },
    SliderDef { label: "Позёмка", y: 490.0, min: 0.0, max: 2.5 },
    SliderDef { label: "Оттенок", y: 520.0, min: -1.0, max: 1.0 },
];

const TOGGLE_LABELS: [&str; 4] = [
    "Снег внутри окон",
    "На панели задач",
    "Сосульки на окнах",
    "Реакция на курсор",
];

struct GlassUi {
    hwnd: win32::HWND,
    mem_dc: win32::HDC,
    dib: win32::HBITMAP,
    old_obj: win32::HGDIOBJ,
    bits: *mut u32,
    txt_dc: win32::HDC,
    txt_dib: win32::HBITMAP,
    txt_old: win32::HGDIOBJ,
    txt_bits: *mut u32,
    font_title: win32::HGDIOBJ,
    font_sec: win32::HGDIOBJ,
    font_reg: win32::HGDIOBJ,
    font_semi: win32::HGDIOBJ,
    font_small: win32::HGDIOBJ,

    buf: Vec<u32>,
    cfg: Config,
    cfg_path: PathBuf,
    visible: bool,
    status: String,
    active_preset: Option<usize>,

    hover: Hit,
    dragging_slider: Option<usize>,
    dragging_window: bool,
    drag_start_cursor: win32::POINT,
    drag_start_win: win32::POINT,
    win_x: i32,
    win_y: i32,
}

impl Default for GlassUi {
    fn default() -> Self {
        Self {
            hwnd: std::ptr::null_mut(),
            mem_dc: std::ptr::null_mut(),
            dib: std::ptr::null_mut(),
            old_obj: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            txt_dc: std::ptr::null_mut(),
            txt_dib: std::ptr::null_mut(),
            txt_old: std::ptr::null_mut(),
            txt_bits: std::ptr::null_mut(),
            font_title: std::ptr::null_mut(),
            font_sec: std::ptr::null_mut(),
            font_reg: std::ptr::null_mut(),
            font_semi: std::ptr::null_mut(),
            font_small: std::ptr::null_mut(),
            buf: Vec::new(),
            cfg: Config::default(),
            cfg_path: PathBuf::new(),
            visible: false,
            status: "Применяется на лету".to_string(),
            active_preset: None,
            hover: Hit::None,
            dragging_slider: None,
            dragging_window: false,
            drag_start_cursor: win32::POINT::default(),
            drag_start_win: win32::POINT::default(),
            win_x: 0,
            win_y: 0,
        }
    }
}

thread_local! {
    static UI: RefCell<GlassUi> = RefCell::new(GlassUi::default());
}

// ============================================================ SDF primitives

#[inline]
fn sd_rounded_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn blend_px(dst: &mut u32, r: f32, g: f32, b: f32, a: f32) {
    if a <= 0.002 {
        return;
    }
    let a = a.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let sr = r.clamp(0.0, 1.0) * a * 255.0;
    let sg = g.clamp(0.0, 1.0) * a * 255.0;
    let sb = b.clamp(0.0, 1.0) * a * 255.0;
    let sa = a * 255.0;

    let ex = *dst;
    if ex == 0 {
        *dst = (((sa + 0.5) as u32) << 24)
            | (((sr + 0.5) as u32) << 16)
            | (((sg + 0.5) as u32) << 8)
            | ((sb + 0.5) as u32);
        return;
    }
    let db = (ex & 0xFF) as f32;
    let dg = ((ex >> 8) & 0xFF) as f32;
    let dr = ((ex >> 16) & 0xFF) as f32;
    let da = ((ex >> 24) & 0xFF) as f32;
    let oa = (sa + da * inv + 0.5).clamp(0.0, 255.0) as u32;
    let or_ = (sr + dr * inv + 0.5).clamp(0.0, 255.0) as u32;
    let og = (sg + dg * inv + 0.5).clamp(0.0, 255.0) as u32;
    let ob = (sb + db * inv + 0.5).clamp(0.0, 255.0) as u32;
    *dst = (oa << 24) | (or_ << 16) | (og << 8) | ob;
}

fn fill_rrect(buf: &mut [u32], rect: RectF, radius: f32, col: [f32; 3], alpha: f32) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;
    let x0 = (rect.x - 1.5).floor().max(0.0) as i32;
    let x1 = (rect.x + rect.w + 1.5).ceil().min(WIN_W as f32 - 1.0) as i32;
    let y0 = (rect.y - 1.5).floor().max(0.0) as i32;
    let y1 = (rect.y + rect.h + 1.5).ceil().min(WIN_H as f32 - 1.0) as i32;
    for y in y0..=y1 {
        let row = (y * WIN_W) as usize;
        for x in x0..=x1 {
            let d = sd_rounded_rect(x as f32 + 0.5, y as f32 + 0.5, cx, cy, hw, hh, radius);
            if d < 0.8 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * cov);
            }
        }
    }
}

fn stroke_rrect(buf: &mut [u32], rect: RectF, radius: f32, thickness: f32, col: [f32; 3], alpha: f32) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;
    let x0 = (rect.x - 2.0).floor().max(0.0) as i32;
    let x1 = (rect.x + rect.w + 2.0).ceil().min(WIN_W as f32 - 1.0) as i32;
    let y0 = (rect.y - 2.0).floor().max(0.0) as i32;
    let y1 = (rect.y + rect.h + 2.0).ceil().min(WIN_H as f32 - 1.0) as i32;
    let ht = thickness * 0.5;
    for y in y0..=y1 {
        let row = (y * WIN_W) as usize;
        for x in x0..=x1 {
            let d = sd_rounded_rect(x as f32 + 0.5, y as f32 + 0.5, cx, cy, hw, hh, radius).abs() - ht;
            if d < 0.8 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * cov);
            }
        }
    }
}

fn fill_circle(buf: &mut [u32], cx: f32, cy: f32, r: f32, col: [f32; 3], alpha: f32) {
    let x0 = (cx - r - 1.5).floor().max(0.0) as i32;
    let x1 = (cx + r + 1.5).ceil().min(WIN_W as f32 - 1.0) as i32;
    let y0 = (cy - r - 1.5).floor().max(0.0) as i32;
    let y1 = (cy + r + 1.5).ceil().min(WIN_H as f32 - 1.0) as i32;
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        let row = (y * WIN_W) as usize;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let d = (dx * dx + dy * dy).sqrt() - r;
            if d < 0.8 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * cov);
            }
        }
    }
}

fn draw_hline(buf: &mut [u32], x0: f32, x1: f32, y: f32, col: [f32; 3], alpha: f32) {
    let yi = y.round() as i32;
    if yi < 0 || yi >= WIN_H {
        return;
    }
    let row = (yi * WIN_W) as usize;
    let sx = x0.round().max(0.0) as i32;
    let ex = x1.round().min(WIN_W as f32 - 1.0) as i32;
    for x in sx..=ex {
        blend_px(&mut buf[row + x as usize], col[0], col[1], col[2], alpha);
    }
}

fn draw_line_aa(buf: &mut [u32], x0: f32, y0: f32, x1: f32, y1: f32, width: f32, col: [f32; 3], alpha: f32) {
    let min_x = (x0.min(x1) - width - 1.0).floor().max(0.0) as i32;
    let max_x = (x0.max(x1) + width + 1.0).ceil().min(WIN_W as f32 - 1.0) as i32;
    let min_y = (y0.min(y1) - width - 1.0).floor().max(0.0) as i32;
    let max_y = (y0.max(y1) + width + 1.0).ceil().min(WIN_H as f32 - 1.0) as i32;
    let vx = x1 - x0;
    let vy = y1 - y0;
    let len2 = (vx * vx + vy * vy).max(1e-4);
    let hr = width * 0.5;
    for y in min_y..=max_y {
        let row = (y * WIN_W) as usize;
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let t = (((px - x0) * vx + (py - y0) * vy) / len2).clamp(0.0, 1.0);
            let dx = px - (x0 + vx * t);
            let dy = py - (y0 + vy * t);
            let d = (dx * dx + dy * dy).sqrt() - hr;
            if d < 0.8 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * cov);
            }
        }
    }
}

// ============================================================ macOS layout geometry

fn close_dot_center() -> (f32, f32) {
    (PAD as f32 + 24.0, PAD as f32 + 22.0)
}

fn preset_bar_rect() -> RectF {
    RectF { x: PAD as f32 + 18.0, y: PAD as f32 + 54.0, w: CARD_W as f32 - 36.0, h: 30.0 }
}

fn preset_rect(idx: usize) -> RectF {
    let bar = preset_bar_rect();
    let sw = (bar.w - 4.0) / 3.0;
    RectF { x: bar.x + 2.0 + idx as f32 * sw, y: bar.y + 2.0, w: sw, h: bar.h - 4.0 }
}

fn slider_track_rect(idx: usize) -> RectF {
    RectF { x: PAD as f32 + 148.0, y: PAD as f32 + SLIDERS[idx].y + 13.5, w: 184.0, h: 3.0 }
}

fn slider_hit_rect(idx: usize) -> RectF {
    RectF { x: PAD as f32 + 140.0, y: PAD as f32 + SLIDERS[idx].y + 1.0, w: 200.0, h: 28.0 }
}

fn fps_bar_rect() -> RectF {
    RectF { x: PAD as f32 + 148.0, y: PAD as f32 + 219.0, w: 240.0, h: 24.0 }
}

fn fps_rect(idx: usize) -> RectF {
    let bar = fps_bar_rect();
    let sw = (bar.w - 4.0) / 5.0;
    RectF { x: bar.x + 2.0 + idx as f32 * sw, y: bar.y + 2.0, w: sw, h: bar.h - 4.0 }
}

fn toggle_row_y(idx: usize) -> f32 {
    PAD as f32 + 278.0 + idx as f32 * 25.5
}

fn toggle_rect(idx: usize) -> RectF {
    RectF { x: PAD as f32 + CARD_W as f32 - 66.0, y: toggle_row_y(idx) + 4.0, w: 34.0, h: 18.0 }
}

fn toggle_hit_rect(idx: usize) -> RectF {
    RectF { x: PAD as f32 + 18.0, y: toggle_row_y(idx), w: CARD_W as f32 - 36.0, h: 25.5 }
}

fn palette_dot_center(idx: usize) -> (f32, f32) {
    (PAD as f32 + 274.0 + idx as f32 * 27.0, PAD as f32 + 577.0)
}

fn save_btn_rect() -> RectF {
    RectF { x: PAD as f32 + CARD_W as f32 - 114.0, y: PAD as f32 + 613.0, w: 96.0, h: 28.0 }
}
fn reset_btn_rect() -> RectF {
    RectF { x: PAD as f32 + CARD_W as f32 - 188.0, y: PAD as f32 + 613.0, w: 66.0, h: 28.0 }
}
fn file_btn_rect() -> RectF {
    RectF { x: PAD as f32 + CARD_W as f32 - 258.0, y: PAD as f32 + 613.0, w: 62.0, h: 28.0 }
}

fn slider_value(cfg: &Config, idx: usize) -> f32 {
    match idx {
        0 => cfg.rate,
        1 => cfg.max_particles as f32,
        2 => cfg.flake_size,
        3 => cfg.max_cap,
        4 => cfg.wind,
        5 => cfg.gust,
        6 => cfg.drift,
        _ => cfg.tint_warmth,
    }
}

fn slider_label(cfg: &Config, idx: usize) -> String {
    match idx {
        0 => format!("{:.0}", cfg.rate),
        1 => format!("{}", cfg.max_particles),
        2 => format!("{:.2}x", cfg.flake_size),
        3 => format!("{:.0} px", cfg.max_cap),
        4 => format!("{:.0}", cfg.wind),
        5 => format!("{:.0}", cfg.gust),
        6 => format!("{:.2}", cfg.drift),
        _ => format!("{:+.2}", cfg.tint_warmth),
    }
}

fn set_slider_value(cfg: &mut Config, idx: usize, norm: f32) {
    let s = &SLIDERS[idx];
    let v = s.min + norm.clamp(0.0, 1.0) * (s.max - s.min);
    match idx {
        0 => cfg.rate = v.round(),
        1 => cfg.max_particles = ((v / 100.0).round() * 100.0).clamp(200.0, 20000.0) as usize,
        2 => cfg.flake_size = (v * 20.0).round() / 20.0,
        3 => cfg.max_cap = v.round(),
        4 => cfg.wind = v.round(),
        5 => cfg.gust = v.round(),
        6 => cfg.drift = (v * 20.0).round() / 20.0,
        _ => cfg.tint_warmth = (v * 20.0).round() / 20.0,
    }
}

fn toggle_value(cfg: &Config, idx: usize) -> bool {
    match idx {
        0 => cfg.snow_in_windows,
        1 => cfg.taskbar_snow,
        2 => cfg.icicles,
        _ => cfg.mouse,
    }
}

fn flip_toggle(cfg: &mut Config, idx: usize) {
    match idx {
        0 => cfg.snow_in_windows = !cfg.snow_in_windows,
        1 => cfg.taskbar_snow = !cfg.taskbar_snow,
        2 => cfg.icicles = !cfg.icicles,
        _ => cfg.mouse = !cfg.mouse,
    }
}

fn is_active_palette(cfg: &Config, idx: usize) -> bool {
    let p = &PALETTES[idx];
    (cfg.top[0] - p.top[0]).abs() < 0.02
        && (cfg.top[1] - p.top[1]).abs() < 0.02
        && (cfg.top[2] - p.top[2]).abs() < 0.02
        && (cfg.shadow[0] - p.shadow[0]).abs() < 0.02
}

fn hit_test(mx: f32, my: f32) -> Hit {
    let (ccx, ccy) = close_dot_center();
    let cdx = mx - ccx;
    let cdy = my - ccy;
    if cdx * cdx + cdy * cdy <= 10.0 * 10.0 {
        return Hit::Close;
    }
    for i in 0..3 {
        if preset_rect(i).contains(mx, my) {
            return Hit::Preset(i);
        }
    }
    for i in 0..SLIDERS.len() {
        if slider_hit_rect(i).contains(mx, my) {
            return Hit::Slider(i);
        }
    }
    for i in 0..FPS_OPTIONS.len() {
        if fps_rect(i).contains(mx, my) {
            return Hit::Fps(i);
        }
    }
    for i in 0..4 {
        if toggle_hit_rect(i).contains(mx, my) {
            return Hit::Toggle(i);
        }
    }
    for i in 0..PALETTES.len() {
        let (px, py) = palette_dot_center(i);
        let dx = mx - px;
        let dy = my - py;
        if dx * dx + dy * dy <= 12.0 * 12.0 {
            return Hit::Palette(i);
        }
    }
    if save_btn_rect().contains(mx, my) {
        return Hit::Save;
    }
    if reset_btn_rect().contains(mx, my) {
        return Hit::Reset;
    }
    if file_btn_rect().contains(mx, my) {
        return Hit::OpenFile;
    }
    Hit::None
}

// ============================================================ Crisp GDI alpha text

fn draw_text(
    st: &mut GlassUi,
    text: &str,
    rect: RectF,
    font: win32::HGDIOBJ,
    col: [f32; 3],
    alpha: f32,
    align: u32,
) {
    if st.txt_bits.is_null() {
        return;
    }
    let rw = (rect.w.ceil() as i32).clamp(1, WIN_W);
    let rh = (rect.h.ceil() as i32).clamp(1, WIN_H);
    let txt_slice = unsafe { std::slice::from_raw_parts_mut(st.txt_bits, (WIN_W * WIN_H) as usize) };
    for y in 0..rh {
        let row = (y * WIN_W) as usize;
        txt_slice[row..row + rw as usize].fill(0);
    }
    let wtext = win32::wide(text);
    unsafe {
        let old = win32::SelectObject(st.txt_dc, font);
        win32::SetBkMode(st.txt_dc, win32::TRANSPARENT);
        win32::SetTextColor(st.txt_dc, 0x00FF_FFFF);
        let mut rc = win32::RECT { left: 0, top: 0, right: rw, bottom: rh };
        win32::DrawTextW(
            st.txt_dc,
            wtext.as_ptr(),
            -1,
            &mut rc,
            align | win32::DT_VCENTER | win32::DT_SINGLELINE | win32::DT_NOCLIP,
        );
        win32::SelectObject(st.txt_dc, old);
    }

    let ox = rect.x.round() as i32;
    let oy = rect.y.round() as i32;
    for y in 0..rh {
        let dy = oy + y;
        if dy < 0 || dy >= WIN_H {
            continue;
        }
        let srow = (y * WIN_W) as usize;
        let drow = (dy * WIN_W) as usize;
        for x in 0..rw {
            let dx = ox + x;
            if dx < 0 || dx >= WIN_W {
                continue;
            }
            let lum = ((txt_slice[srow + x as usize] >> 8) & 0xFF) as f32 / 255.0;
            if lum > 0.01 {
                blend_px(&mut st.buf[drow + dx as usize], col[0], col[1], col[2], lum * alpha);
            }
        }
    }
}

// ============================================================ macOS Dark Liquid Glass render

fn render(st: &mut GlassUi) {
    if st.bits.is_null() {
        return;
    }
    let total = (WIN_W * WIN_H) as usize;
    if st.buf.len() != total {
        st.buf = vec![0; total];
    } else {
        st.buf.fill(0);
    }

    // Base translucent smoked monochrome glass + fine matte frosted noise grain
    // (real live OS Acrylic blur shines right through from behind the window)
    for y in 0..WIN_H {
        let vy = y as f32 / WIN_H as f32;
        let base = 0.09 + 0.025 * (1.0 - vy);
        let sheen = if vy < 0.22 {
            let t = 1.0 - vy / 0.22;
            t * t * 0.05
        } else {
            0.0
        };
        let a = 0.34 + 0.09 * vy;
        let row = (y * WIN_W) as usize;
        let hy = (y as u32).wrapping_mul(668265263);
        for x in 0..WIN_W {
            // Fast deterministic monochrome frosted glass grain
            let mut h = (x as u32).wrapping_mul(374761393).wrapping_add(hy);
            h = (h ^ (h >> 13)).wrapping_mul(1274126177);
            let grain = (((h ^ (h >> 16)) & 0xFF) as f32 * (1.0 / 255.0) - 0.5) * 0.045;
            let lum = (base + sheen + grain).clamp(0.0, 1.0);
            blend_px(&mut st.buf[row + x as usize], lum, lum, lum + 0.008, a);
        }
    }

    // Crisp 1px bright frosted hairline border around the entire glass panel
    stroke_rrect(
        &mut st.buf,
        RectF { x: 0.5, y: 0.5, w: WIN_W as f32 - 1.0, h: WIN_H as f32 - 1.0 },
        8.0,
        1.0,
        [1.0, 1.0, 1.0],
        0.22,
    );

    // Minimal monochrome close control (top-left)
    let (ccx, ccy) = close_dot_center();
    let close_hov = st.hover == Hit::Close;
    fill_circle(
        &mut st.buf,
        ccx,
        ccy,
        7.5,
        [1.0, 1.0, 1.0],
        if close_hov { 0.28 } else { 0.11 },
    );
    stroke_rrect(
        &mut st.buf,
        RectF { x: ccx - 7.5, y: ccy - 7.5, w: 15.0, h: 15.0 },
        7.5,
        1.0,
        [1.0, 1.0, 1.0],
        if close_hov { 0.45 } else { 0.18 },
    );
    draw_line_aa(&mut st.buf, ccx - 2.6, ccy - 2.6, ccx + 2.6, ccy + 2.6, 1.2, [1.0, 1.0, 1.0], if close_hov { 0.95 } else { 0.65 });
    draw_line_aa(&mut st.buf, ccx + 2.6, ccy - 2.6, ccx - 2.6, ccy + 2.6, 1.2, [1.0, 1.0, 1.0], if close_hov { 0.95 } else { 0.65 });

    // Subtle titlebar hairline separator
    draw_hline(&mut st.buf, PAD as f32 + 1.0, PAD as f32 + CARD_W as f32 - 1.0, PAD as f32 + 42.0, [1.0, 1.0, 1.0], 0.12);

    // Segmented Preset Control (pure monochrome glass)
    let p_bar = preset_bar_rect();
    fill_rrect(&mut st.buf, p_bar, 7.0, [1.0, 1.0, 1.0], 0.06);
    stroke_rrect(&mut st.buf, p_bar, 7.0, 1.0, [1.0, 1.0, 1.0], 0.12);
    for i in 0..3 {
        let r = preset_rect(i);
        let active = st.active_preset == Some(i);
        let hov = st.hover == Hit::Preset(i);
        if active {
            fill_rrect(&mut st.buf, r, 5.5, [1.0, 1.0, 1.0], 0.20);
            stroke_rrect(&mut st.buf, r, 5.5, 1.0, [1.0, 1.0, 1.0], 0.34);
        } else if hov {
            fill_rrect(&mut st.buf, r, 5.5, [1.0, 1.0, 1.0], 0.08);
        }
    }

    // Grouped inset cards (ultra-clean translucent glass planes)
    let card_particles = RectF { x: PAD as f32 + 18.0, y: PAD as f32 + 114.0, w: CARD_W as f32 - 36.0, h: 136.0 };
    let card_behavior = RectF { x: PAD as f32 + 18.0, y: PAD as f32 + 276.0, w: CARD_W as f32 - 36.0, h: 104.0 };
    let card_physics = RectF { x: PAD as f32 + 18.0, y: PAD as f32 + 398.0, w: CARD_W as f32 - 36.0, h: 154.0 };
    let card_palette = RectF { x: PAD as f32 + 18.0, y: PAD as f32 + 560.0, w: CARD_W as f32 - 36.0, h: 34.0 };

    for grp in [card_particles, card_behavior, card_physics, card_palette] {
        fill_rrect(&mut st.buf, grp, 10.0, [1.0, 1.0, 1.0], 0.055);
        stroke_rrect(&mut st.buf, grp, 10.0, 1.0, [1.0, 1.0, 1.0], 0.13);
    }

    // Hairline separators inside grouped cards
    for dy in [150.0, 182.0, 214.0] {
        draw_hline(&mut st.buf, PAD as f32 + 30.0, PAD as f32 + CARD_W as f32 - 30.0, PAD as f32 + dy, [1.0, 1.0, 1.0], 0.05);
    }
    for i in 1..4 {
        draw_hline(&mut st.buf, PAD as f32 + 30.0, PAD as f32 + CARD_W as f32 - 30.0, toggle_row_y(i), [1.0, 1.0, 1.0], 0.05);
    }
    for dy in [429.0, 459.0, 489.0, 519.0] {
        draw_hline(&mut st.buf, PAD as f32 + 30.0, PAD as f32 + CARD_W as f32 - 30.0, PAD as f32 + dy, [1.0, 1.0, 1.0], 0.05);
    }

    // Sliders (crisp thin macOS track + solid white thumb)
    for i in 0..SLIDERS.len() {
        let tr = slider_track_rect(i);
        let s = &SLIDERS[i];
        let norm = ((slider_value(&st.cfg, i) - s.min) / (s.max - s.min)).clamp(0.0, 1.0);
        let knob_x = tr.x + norm * tr.w;
        let knob_y = tr.y + tr.h * 0.5;
        let active = st.dragging_slider == Some(i) || st.hover == Hit::Slider(i);

        fill_rrect(&mut st.buf, tr, 1.5, [1.0, 1.0, 1.0], 0.16);
        if norm > 0.005 {
            let fill = RectF { x: tr.x, y: tr.y, w: (norm * tr.w).max(3.0), h: tr.h };
            fill_rrect(&mut st.buf, fill, 1.5, ACCENT, 0.95);
        }
        // Subtle crisp shadow under thumb
        fill_circle(&mut st.buf, knob_x, knob_y + 1.0, if active { 7.4 } else { 6.6 }, [0.0, 0.0, 0.0], 0.36);
        fill_circle(&mut st.buf, knob_x, knob_y, if active { 6.8 } else { 6.0 }, [0.97, 0.97, 0.99], 1.0);
    }

    // FPS segmented control inside ЧАСТИЦЫ card (monochrome frosted)
    let f_bar = fps_bar_rect();
    fill_rrect(&mut st.buf, f_bar, 6.0, [1.0, 1.0, 1.0], 0.06);
    stroke_rrect(&mut st.buf, f_bar, 6.0, 1.0, [1.0, 1.0, 1.0], 0.12);
    for i in 0..FPS_OPTIONS.len() {
        let r = fps_rect(i);
        let active = st.cfg.fps == FPS_OPTIONS[i];
        let hov = st.hover == Hit::Fps(i);
        if active {
            fill_rrect(&mut st.buf, r, 4.5, [1.0, 1.0, 1.0], 0.22);
            stroke_rrect(&mut st.buf, r, 4.5, 1.0, [1.0, 1.0, 1.0], 0.34);
        } else if hov {
            fill_rrect(&mut st.buf, r, 4.5, [1.0, 1.0, 1.0], 0.08);
        }
    }

    // Pure monochrome frosted toggle switches
    for i in 0..4 {
        let tr = toggle_rect(i);
        let on = toggle_value(&st.cfg, i);
        if on {
            fill_rrect(&mut st.buf, tr, 9.0, [1.0, 1.0, 1.0], 0.88);
        } else {
            fill_rrect(&mut st.buf, tr, 9.0, [1.0, 1.0, 1.0], 0.09);
            stroke_rrect(&mut st.buf, tr, 9.0, 1.0, [1.0, 1.0, 1.0], 0.22);
        }
        let kx = if on { tr.x + tr.w - 9.0 } else { tr.x + 9.0 };
        let ky = tr.y + tr.h * 0.5;
        if on {
            fill_circle(&mut st.buf, kx, ky, 6.4, [0.10, 0.10, 0.12], 0.96);
        } else {
            fill_circle(&mut st.buf, kx, ky, 6.2, [0.95, 0.95, 0.97], 0.82);
        }
    }

    // Palette dots (compact macOS color picker row)
    for i in 0..PALETTES.len() {
        let (px, py) = palette_dot_center(i);
        let p = &PALETTES[i];
        let active = is_active_palette(&st.cfg, i);
        let hov = st.hover == Hit::Palette(i);
        if active {
            fill_circle(&mut st.buf, px, py, 9.8, [0.0, 0.0, 0.0], 0.0);
            stroke_rrect(&mut st.buf, RectF { x: px - 10.0, y: py - 10.0, w: 20.0, h: 20.0 }, 10.0, 1.6, [0.94, 0.95, 0.98], 0.95);
        } else if hov {
            stroke_rrect(&mut st.buf, RectF { x: px - 9.5, y: py - 9.5, w: 19.0, h: 19.0 }, 9.5, 1.2, [1.0, 1.0, 1.0], 0.40);
        }
        fill_circle(&mut st.buf, px, py, 7.0, p.top, 0.98);
        fill_circle(&mut st.buf, px + 1.4, py + 1.6, 4.2, p.shadow, 0.72);
    }

    // Footer divider & buttons
    draw_hline(&mut st.buf, PAD as f32 + 1.0, PAD as f32 + CARD_W as f32 - 1.0, PAD as f32 + 603.0, [1.0, 1.0, 1.0], 0.06);

    let sb = save_btn_rect();
    fill_rrect(&mut st.buf, sb, 7.0, [1.0, 1.0, 1.0], if st.hover == Hit::Save { 0.98 } else { 0.88 });

    let rb = reset_btn_rect();
    fill_rrect(&mut st.buf, rb, 7.0, [1.0, 1.0, 1.0], if st.hover == Hit::Reset { 0.14 } else { 0.08 });
    stroke_rrect(&mut st.buf, rb, 7.0, 1.0, [1.0, 1.0, 1.0], 0.10);

    let fb = file_btn_rect();
    fill_rrect(&mut st.buf, fb, 7.0, [1.0, 1.0, 1.0], if st.hover == Hit::OpenFile { 0.14 } else { 0.08 });
    stroke_rrect(&mut st.buf, fb, 7.0, 1.0, [1.0, 1.0, 1.0], 0.10);

    // Text pass
    let f_title = st.font_title;
    let f_sec = st.font_sec;
    let f_reg = st.font_reg;
    let f_semi = st.font_semi;
    let f_small = st.font_small;

    draw_text(st, "Winsnowfall", RectF { x: PAD as f32, y: PAD as f32 + 10.0, w: CARD_W as f32, h: 24.0 }, f_title, TEXT_PRI, 0.95, win32::DT_CENTER);

    for (i, name) in ["Лёгкий", "Средний", "Метель"].iter().enumerate() {
        let r = preset_rect(i);
        let active = st.active_preset == Some(i);
        draw_text(st, name, r, if active { f_semi } else { f_reg }, TEXT_PRI, if active { 0.96 } else { 0.68 }, win32::DT_CENTER);
    }

    // Section headers
    draw_text(st, "ЧАСТИЦЫ", RectF { x: PAD as f32 + 28.0, y: PAD as f32 + 95.0, w: 200.0, h: 16.0 }, f_sec, TEXT_SEC, 0.85, win32::DT_LEFT);
    draw_text(st, "ПОВЕДЕНИЕ", RectF { x: PAD as f32 + 28.0, y: PAD as f32 + 257.0, w: 200.0, h: 16.0 }, f_sec, TEXT_SEC, 0.85, win32::DT_LEFT);
    draw_text(st, "ФИЗИКА И СНЕГ", RectF { x: PAD as f32 + 28.0, y: PAD as f32 + 382.0, w: 200.0, h: 16.0 }, f_sec, TEXT_SEC, 0.85, win32::DT_LEFT);

    for (i, s) in SLIDERS.iter().enumerate() {
        draw_text(st, s.label, RectF { x: PAD as f32 + 30.0, y: PAD as f32 + s.y + 4.0, w: 112.0, h: 22.0 }, f_reg, TEXT_PRI, 0.90, win32::DT_LEFT);
        let val_str = slider_label(&st.cfg, i);
        draw_text(st, &val_str, RectF { x: PAD as f32 + 338.0, y: PAD as f32 + s.y + 4.0, w: 54.0, h: 22.0 }, f_small, TEXT_VAL, 0.86, win32::DT_RIGHT);
    }

    draw_text(st, "Частота", RectF { x: PAD as f32 + 30.0, y: PAD as f32 + 220.0, w: 100.0, h: 22.0 }, f_reg, TEXT_PRI, 0.90, win32::DT_LEFT);
    for (i, f) in FPS_OPTIONS.iter().enumerate() {
        let r = fps_rect(i);
        let active = st.cfg.fps == *f;
        draw_text(st, &format!("{}", f), r, if active { f_semi } else { f_small }, TEXT_PRI, if active { 0.96 } else { 0.64 }, win32::DT_CENTER);
    }

    for (i, label) in TOGGLE_LABELS.iter().enumerate() {
        draw_text(st, label, RectF { x: PAD as f32 + 30.0, y: toggle_row_y(i) + 1.0, w: 280.0, h: 24.0 }, f_reg, TEXT_PRI, 0.90, win32::DT_LEFT);
    }

    draw_text(st, "Палитра снега", RectF { x: PAD as f32 + 30.0, y: PAD as f32 + 566.0, w: 180.0, h: 22.0 }, f_reg, TEXT_PRI, 0.90, win32::DT_LEFT);

    let status_copy = st.status.clone();
    draw_text(st, &status_copy, RectF { x: PAD as f32 + 18.0, y: PAD as f32 + 613.0, w: 140.0, h: 28.0 }, f_small, TEXT_SEC, 0.85, win32::DT_LEFT);

    draw_text(st, "Сохранить", sb, f_semi, TEXT_DARK, 0.96, win32::DT_CENTER);
    draw_text(st, "Сброс", rb, f_reg, TEXT_PRI, 0.88, win32::DT_CENTER);
    draw_text(st, "Файл", fb, f_reg, TEXT_PRI, 0.88, win32::DT_CENTER);

    // Copy premultiplied buffer into DIB and repaint over live DWM Acrylic blur
    unsafe {
        std::ptr::copy_nonoverlapping(st.buf.as_ptr(), st.bits, total);
        win32::InvalidateRect(st.hwnd, std::ptr::null(), 0);
    }
}

// ============================================================ Window procedure

fn mouse_xy(lparam: isize) -> (f32, f32) {
    ((lparam & 0xFFFF) as i16 as f32, ((lparam >> 16) & 0xFFFF) as i16 as f32)
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: win32::HWND,
    msg: win32::UINT,
    wparam: win32::WPARAM,
    lparam: win32::LPARAM,
) -> win32::LRESULT {
    match msg {
        win32::WM_ERASEBKGND => 1,
        win32::WM_PAINT => {
            let mut ps = unsafe { std::mem::zeroed::<win32::PAINTSTRUCT>() };
            let hdc = unsafe { win32::BeginPaint(hwnd, &mut ps) };
            UI.with(|cell| {
                let st = cell.borrow();
                if !st.mem_dc.is_null() {
                    unsafe {
                        win32::BitBlt(hdc, 0, 0, WIN_W, WIN_H, st.mem_dc, 0, 0, win32::SRCCOPY);
                    }
                }
            });
            unsafe { win32::EndPaint(hwnd, &ps) };
            0
        }
        win32::WM_MOUSEMOVE => {
            let (mx, my) = mouse_xy(lparam);
            UI.with(|cell| {
                let mut st = cell.borrow_mut();
                if st.dragging_window {
                    let mut pt = win32::POINT::default();
                    win32::GetCursorPos(&mut pt);
                    st.win_x = st.drag_start_win.x + (pt.x - st.drag_start_cursor.x);
                    st.win_y = st.drag_start_win.y + (pt.y - st.drag_start_cursor.y);
                    win32::SetWindowPos(hwnd, std::ptr::null_mut(), st.win_x, st.win_y, 0, 0, win32::SWP_NOSIZE | win32::SWP_NOACTIVATE);
                    return;
                }
                if let Some(idx) = st.dragging_slider {
                    let tr = slider_track_rect(idx);
                    let norm = ((mx - tr.x) / tr.w).clamp(0.0, 1.0);
                    set_slider_value(&mut st.cfg, idx, norm);
                    st.active_preset = None;
                    st.status = "Не сохранено".to_string();
                    LIVE_DIRTY.store(true, Ordering::Relaxed);
                    render(&mut st);
                    return;
                }
                let mut tme = win32::TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<win32::TRACKMOUSEEVENT>() as u32,
                    dwFlags: win32::TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                win32::TrackMouseEvent(&mut tme);

                let new_hover = hit_test(mx, my);
                if new_hover != st.hover {
                    st.hover = new_hover;
                    let cur = if new_hover == Hit::None { win32::IDC_ARROW } else { win32::IDC_HAND };
                    win32::SetCursor(win32::LoadCursorW(std::ptr::null_mut(), cur as win32::LPCWSTR));
                    render(&mut st);
                }
            });
            0
        }
        win32::WM_MOUSELEAVE => {
            UI.with(|cell| {
                let mut st = cell.borrow_mut();
                if st.hover != Hit::None && st.dragging_slider.is_none() {
                    st.hover = Hit::None;
                    render(&mut st);
                }
            });
            0
        }
        win32::WM_LBUTTONDOWN => {
            let (mx, my) = mouse_xy(lparam);
            UI.with(|cell| {
                let mut st = cell.borrow_mut();
                match hit_test(mx, my) {
                    Hit::Close => {
                        st.visible = false;
                        win32::ShowWindow(hwnd, win32::SW_HIDE);
                    }
                    Hit::Preset(i) => {
                        let name = match i { 0 => "light", 1 => "medium", _ => "blizzard" };
                        st.cfg.apply_preset(name);
                        st.active_preset = Some(i);
                        st.status = format!("Пресет: {}", ["Лёгкий", "Средний", "Метель"][i]);
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Slider(i) => {
                        st.dragging_slider = Some(i);
                        win32::SetCapture(hwnd);
                        let tr = slider_track_rect(i);
                        let norm = ((mx - tr.x) / tr.w).clamp(0.0, 1.0);
                        set_slider_value(&mut st.cfg, i, norm);
                        st.active_preset = None;
                        st.status = "Не сохранено".to_string();
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Fps(i) => {
                        st.cfg.fps = FPS_OPTIONS[i];
                        st.status = format!("{} FPS", FPS_OPTIONS[i]);
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Toggle(i) => {
                        flip_toggle(&mut st.cfg, i);
                        st.status = "Не сохранено".to_string();
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Palette(i) => {
                        let p = &PALETTES[i];
                        st.cfg.top = p.top;
                        st.cfg.mid = p.mid;
                        st.cfg.shadow = p.shadow;
                        st.status = format!("Палитра: {}", p.name);
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Save => {
                        match st.cfg.save(&st.cfg_path) {
                            Ok(_) => st.status = "Сохранено".to_string(),
                            Err(_) => st.status = "Ошибка записи".to_string(),
                        }
                        render(&mut st);
                    }
                    Hit::Reset => {
                        st.cfg = Config::default();
                        st.active_preset = Some(1);
                        st.status = "По умолчанию".to_string();
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::OpenFile => {
                        OPEN_FILE_REQ.store(true, Ordering::Relaxed);
                    }
                    Hit::None => {
                        let card = RectF { x: PAD as f32, y: PAD as f32, w: CARD_W as f32, h: CARD_H as f32 };
                        if card.contains(mx, my) {
                            st.dragging_window = true;
                            win32::GetCursorPos(&mut st.drag_start_cursor);
                            st.drag_start_win = win32::POINT { x: st.win_x, y: st.win_y };
                            win32::SetCapture(hwnd);
                        }
                    }
                }
            });
            0
        }
        win32::WM_LBUTTONUP => {
            UI.with(|cell| {
                let mut st = cell.borrow_mut();
                if st.dragging_slider.is_some() || st.dragging_window {
                    st.dragging_slider = None;
                    st.dragging_window = false;
                    win32::ReleaseCapture();
                    render(&mut st);
                }
            });
            0
        }
        win32::WM_CLOSE => {
            UI.with(|cell| cell.borrow_mut().visible = false);
            win32::ShowWindow(hwnd, win32::SW_HIDE);
            0
        }
        _ => win32::DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn take_live_config() -> Option<Config> {
    if LIVE_DIRTY.swap(false, Ordering::Relaxed) {
        Some(UI.with(|cell| cell.borrow().cfg.clone()))
    } else {
        None
    }
}

fn create_dib(w: i32, h: i32) -> (win32::HDC, win32::HBITMAP, win32::HGDIOBJ, *mut u32) {
    unsafe {
        let sdc = win32::GetDC(std::ptr::null_mut());
        let dc = win32::CreateCompatibleDC(sdc);
        win32::ReleaseDC(std::ptr::null_mut(), sdc);
        let bmi = win32::BITMAPINFO {
            bmiHeader: win32::BITMAPINFOHEADER {
                biSize: std::mem::size_of::<win32::BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: win32::BI_RGB,
                biSizeImage: (w * h * 4) as u32,
                ..Default::default()
            },
            bmiColors: [0],
        };
        let mut pv: *mut c_void = std::ptr::null_mut();
        let dib = win32::CreateDIBSection(dc, &bmi, win32::DIB_RGB_COLORS, &mut pv, std::ptr::null_mut(), 0);
        let old = win32::SelectObject(dc, dib);
        (dc, dib, old, pv as *mut u32)
    }
}

pub fn show_settings(hinst: win32::HINSTANCE, current_cfg: &Config, cfg_path: &PathBuf) {
    UI.with(|cell| {
        let mut st = cell.borrow_mut();
        st.cfg = current_cfg.clone();
        st.cfg_path = cfg_path.clone();

        if st.hwnd.is_null() {
            let cls = win32::wide("WinsnowfallGlassSettings");
            let wc = win32::WNDCLASSEXW {
                cbSize: std::mem::size_of::<win32::WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(settings_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: std::ptr::null_mut(),
                hCursor: unsafe { win32::LoadCursorW(std::ptr::null_mut(), win32::IDC_ARROW as win32::LPCWSTR) },
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: cls.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            unsafe { win32::RegisterClassExW(&wc) };

            let sx = unsafe { win32::GetSystemMetrics(win32::SM_CXSCREEN) };
            let sy = unsafe { win32::GetSystemMetrics(win32::SM_CYSCREEN) };
            st.win_x = (sx - WIN_W) / 2;
            st.win_y = (sy - WIN_H) / 2;

            let title = win32::wide("Winsnowfall");
            let hwnd = unsafe {
                win32::CreateWindowExW(
                    win32::WS_EX_TOPMOST | win32::WS_EX_TOOLWINDOW,
                    cls.as_ptr(),
                    title.as_ptr(),
                    win32::WS_POPUP,
                    st.win_x,
                    st.win_y,
                    WIN_W,
                    WIN_H,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    hinst,
                    std::ptr::null_mut(),
                )
            };
            st.hwnd = hwnd;

            // Enable REAL live Windows 11/10 Acrylic blur behind the window!
            unsafe {
                let margins = win32::MARGINS {
                    cxLeftWidth: -1,
                    cxRightWidth: -1,
                    cyTopHeight: -1,
                    cyBottomHeight: -1,
                };
                win32::DwmExtendFrameIntoClientArea(hwnd, &margins);

                let dark: i32 = 1;
                win32::DwmSetWindowAttribute(
                    hwnd,
                    win32::DWMWA_USE_IMMERSIVE_DARK_MODE,
                    &dark as *const _ as *const c_void,
                    std::mem::size_of::<i32>() as u32,
                );

                let round: i32 = win32::DWMWCP_ROUND;
                win32::DwmSetWindowAttribute(
                    hwnd,
                    win32::DWMWA_WINDOW_CORNER_PREFERENCE,
                    &round as *const _ as *const c_void,
                    std::mem::size_of::<i32>() as u32,
                );

                let backdrop: i32 = win32::DWMSBT_TRANSIENTWINDOW;
                let hr = win32::DwmSetWindowAttribute(
                    hwnd,
                    win32::DWMWA_SYSTEMBACKDROP_TYPE,
                    &backdrop as *const _ as *const c_void,
                    std::mem::size_of::<i32>() as u32,
                );
                if hr != 0 {
                    // Windows 10 fallback: SetWindowCompositionAttribute Acrylic blur
                    let mut policy = win32::ACCENT_POLICY {
                        accent_state: 4, // ACCENT_ENABLE_ACRYLICBLURBEHIND
                        accent_flags: 2,
                        gradient_color: 0x66_1C2026,
                        animation_id: 0,
                    };
                    let mut data = win32::WINDOWCOMPOSITIONATTRIBDATA {
                        attrib: 19, // WCA_ACCENT_POLICY
                        pv_data: &mut policy as *mut _ as *mut c_void,
                        cb_data: std::mem::size_of::<win32::ACCENT_POLICY>(),
                    };
                    win32::set_window_composition_attribute(hwnd, &mut data);
                }
            }

            let (dc, dib, old, bits) = create_dib(WIN_W, WIN_H);
            st.mem_dc = dc; st.dib = dib; st.old_obj = old; st.bits = bits;

            let (tdc, tdib, told, tbits) = create_dib(WIN_W, WIN_H);
            st.txt_dc = tdc; st.txt_dib = tdib; st.txt_old = told; st.txt_bits = tbits;

            let face = win32::wide("Segoe UI");
            unsafe {
                st.font_title = win32::CreateFontW(-14, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_sec = win32::CreateFontW(-10, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_reg = win32::CreateFontW(-13, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_semi = win32::CreateFontW(-12, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_small = win32::CreateFontW(-11, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
            }
        }

        st.status = "Применяется на лету".to_string();
        st.visible = true;
        render(&mut st);
        unsafe {
            win32::ShowWindow(st.hwnd, win32::SW_SHOW);
            win32::SetForegroundWindow(st.hwnd);
        }
    });
}
