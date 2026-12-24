use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::Config;
use crate::win32;

const WIN_W: i32 = 440;
const WIN_H: i32 = 656;

const FPS_OPTIONS: [u32; 5] = [30, 60, 120, 144, 240];

struct PalettePreset {
    name: &'static str,
    top: [f32; 3],
    mid: [f32; 3],
    shadow: [f32; 3],
}

const PALETTES: [PalettePreset; 5] = [
    PalettePreset { name: "Пастель", top: [1.0, 0.914, 0.953], mid: [1.0, 1.0, 1.0], shadow: [0.863, 0.933, 1.0] },
    PalettePreset { name: "Арктика", top: [0.76, 0.94, 1.0], mid: [0.95, 0.99, 1.0], shadow: [0.46, 0.78, 1.0] },
    PalettePreset { name: "Закат", top: [1.0, 0.80, 0.68], mid: [1.0, 0.95, 0.93], shadow: [0.82, 0.70, 0.96] },
    PalettePreset { name: "Неон", top: [0.68, 0.96, 1.0], mid: [0.96, 0.94, 1.0], shadow: [0.72, 0.56, 1.0] },
    PalettePreset { name: "Белый", top: [1.0, 1.0, 1.0], mid: [1.0, 1.0, 1.0], shadow: [0.86, 0.90, 0.96] },
];

pub static LIVE_DIRTY: AtomicBool = AtomicBool::new(false);
pub static OPEN_FILE_REQ: AtomicBool = AtomicBool::new(false);

// Calm tactile Neumorphism theme tokens (Dark default <-> Light)
#[derive(Clone, Copy)]
struct Theme {
    bg: [f32; 3],
    shadow_dark: [f32; 3],
    shadow_light: [f32; 3],
    shadow_alpha: f32,
    light_alpha: f32,
    text_pri: [f32; 3],
    text_sec: [f32; 3],
    accent: [f32; 3],
    on_accent: [f32; 3],
    divider: f32,
}

const THEME_DARK: Theme = Theme {
    bg: [0.118, 0.125, 0.141],           // #1E2024
    shadow_dark: [0.055, 0.059, 0.071],  // #0E0F12
    shadow_light: [0.220, 0.235, 0.267], // #383C44
    shadow_alpha: 0.78,
    light_alpha: 0.52,
    text_pri: [0.925, 0.933, 0.949],     // #ECEEF2
    text_sec: [0.525, 0.549, 0.596],     // #868C98
    accent: [0.945, 0.949, 0.961],       // #F1F2F5 (pure white monochrome)
    on_accent: [0.098, 0.106, 0.125],    // #191B20
    divider: 0.07,
};

const THEME_LIGHT: Theme = Theme {
    bg: [0.902, 0.914, 0.937],           // #E6E9EF
    shadow_dark: [0.686, 0.718, 0.776],  // #AFB7C6
    shadow_light: [1.0, 1.0, 1.0],       // #FFFFFF
    shadow_alpha: 0.68,
    light_alpha: 0.92,
    text_pri: [0.118, 0.133, 0.161],     // #1E2229
    text_sec: [0.424, 0.455, 0.518],     // #6C7484
    accent: [0.145, 0.157, 0.188],       // #252830 (monochrome graphite for contrast)
    on_accent: [0.965, 0.969, 0.980],    // #F6F7FA
    divider: 0.09,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    None,
    Close,
    ThemeToggle,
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

const SLIDERS: [SliderDef; 8] = [
    SliderDef { label: "Плотность", y: 126.0, min: 0.0, max: 1000.0 },
    SliderDef { label: "Макс. частиц", y: 162.0, min: 200.0, max: 20000.0 },
    SliderDef { label: "Размер частиц", y: 198.0, min: 0.3, max: 2.5 },
    SliderDef { label: "Высота сугробов", y: 234.0, min: 4.0, max: 80.0 },
    SliderDef { label: "Ветер", y: 270.0, min: -150.0, max: 150.0 },
    SliderDef { label: "Порывы", y: 306.0, min: 0.0, max: 150.0 },
    SliderDef { label: "Позёмка", y: 342.0, min: 0.0, max: 2.5 },
    SliderDef { label: "Оттенок света", y: 378.0, min: -1.0, max: 1.0 },
];

const TOGGLE_LABELS: [&str; 4] = [
    "Внутри окон",
    "Панель задач",
    "Сосульки",
    "Мышь",
];

struct NeuUi {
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
    font_sub: win32::HGDIOBJ,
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

impl Default for NeuUi {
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
            font_sub: std::ptr::null_mut(),
            font_reg: std::ptr::null_mut(),
            font_semi: std::ptr::null_mut(),
            font_small: std::ptr::null_mut(),
            buf: Vec::new(),
            cfg: Config::default(),
            cfg_path: PathBuf::new(),
            visible: false,
            status: "Применяется на лету".to_string(),
            active_preset: Some(1),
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
    static UI: RefCell<NeuUi> = RefCell::new(NeuUi::default());
}

// ============================================================ SDF & Neumorphism primitives

#[inline]
fn sd_rounded_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn pack_rgb(c: [f32; 3]) -> u32 {
    let r = (c[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let g = (c[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let b = (c[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

#[inline]
fn blend_px(dst: &mut u32, r: f32, g: f32, b: f32, a: f32) {
    if a <= 0.002 {
        return;
    }
    let a = a.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let ex = *dst;
    let db = (ex & 0xFF) as f32;
    let dg = ((ex >> 8) & 0xFF) as f32;
    let dr = ((ex >> 16) & 0xFF) as f32;
    let or_ = (r.clamp(0.0, 1.0) * a * 255.0 + dr * inv + 0.5).clamp(0.0, 255.0) as u32;
    let og = (g.clamp(0.0, 1.0) * a * 255.0 + dg * inv + 0.5).clamp(0.0, 255.0) as u32;
    let ob = (b.clamp(0.0, 1.0) * a * 255.0 + db * inv + 0.5).clamp(0.0, 255.0) as u32;
    *dst = 0xFF00_0000 | (or_ << 16) | (og << 8) | ob;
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
                blend_px(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * (0.5 - d).clamp(0.0, 1.0));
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
                blend_px(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }
}

fn stroke_circle(buf: &mut [u32], cx: f32, cy: f32, r: f32, thickness: f32, col: [f32; 3], alpha: f32) {
    let x0 = (cx - r - thickness - 1.5).floor().max(0.0) as i32;
    let x1 = (cx + r + thickness + 1.5).ceil().min(WIN_W as f32 - 1.0) as i32;
    let y0 = (cy - r - thickness - 1.5).floor().max(0.0) as i32;
    let y1 = (cy + r + thickness + 1.5).ceil().min(WIN_H as f32 - 1.0) as i32;
    let ht = thickness * 0.5;
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        let row = (y * WIN_W) as usize;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let d = ((dx * dx + dy * dy).sqrt() - r).abs() - ht;
            if d < 0.8 {
                blend_px(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }
}

fn draw_hline(buf: &mut [u32], x0: f32, x1: f32, y: f32, col: [f32; 3], alpha: f32) {
    let yi = y.round() as i32;
    if yi < 0 || yi >= WIN_H { return; }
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
                blend_px(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }
}

/// True tactile raised neumorphic rounded rectangle (soft light top-left, soft dark bottom-right)
fn neu_raised(buf: &mut [u32], rect: RectF, radius: f32, off: f32, blur: f32, th: &Theme) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;
    let pad = off + blur + 2.0;
    let x0 = (rect.x - pad).floor().max(0.0) as i32;
    let x1 = (rect.x + rect.w + pad).ceil().min(WIN_W as f32 - 1.0) as i32;
    let y0 = (rect.y - pad).floor().max(0.0) as i32;
    let y1 = (rect.y + rect.h + pad).ceil().min(WIN_H as f32 - 1.0) as i32;

    for y in y0..=y1 {
        let py = y as f32 + 0.5;
        let row = (y * WIN_W) as usize;
        for x in x0..=x1 {
            let px = x as f32 + 0.5;
            let d = sd_rounded_rect(px, py, cx, cy, hw, hh, radius);
            if d > 0.0 {
                // Dark drop shadow (bottom-right)
                let dd = sd_rounded_rect(px - off, py - off, cx, cy, hw, hh, radius);
                if dd < blur {
                    let s = (1.0 - (dd.max(0.0)) / blur).clamp(0.0, 1.0);
                    blend_px(&mut buf[row + x as usize], th.shadow_dark[0], th.shadow_dark[1], th.shadow_dark[2], s * s * th.shadow_alpha);
                }
                // Light highlight shadow (top-left)
                let dl = sd_rounded_rect(px + off, py + off, cx, cy, hw, hh, radius);
                if dl < blur {
                    let s = (1.0 - (dl.max(0.0)) / blur).clamp(0.0, 1.0);
                    blend_px(&mut buf[row + x as usize], th.shadow_light[0], th.shadow_light[1], th.shadow_light[2], s * s * th.light_alpha);
                }
            }
            if d < 0.8 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                // Very slight matte dome shading for tactile feel
                let vy = ((py - rect.y) / rect.h.max(1.0) - 0.5) * -0.025;
                blend_px(&mut buf[row + x as usize], th.bg[0] + vy, th.bg[1] + vy, th.bg[2] + vy, cov);
            }
        }
    }
}

/// True tactile inset / pressed neumorphic rounded rectangle
fn neu_inset(buf: &mut [u32], rect: RectF, radius: f32, off: f32, blur: f32, th: &Theme) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;
    let x0 = (rect.x - 1.5).floor().max(0.0) as i32;
    let x1 = (rect.x + rect.w + 1.5).ceil().min(WIN_W as f32 - 1.0) as i32;
    let y0 = (rect.y - 1.5).floor().max(0.0) as i32;
    let y1 = (rect.y + rect.h + 1.5).ceil().min(WIN_H as f32 - 1.0) as i32;

    for y in y0..=y1 {
        let py = y as f32 + 0.5;
        let row = (y * WIN_W) as usize;
        for x in x0..=x1 {
            let px = x as f32 + 0.5;
            let d = sd_rounded_rect(px, py, cx, cy, hw, hh, radius);
            if d < 0.8 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(&mut buf[row + x as usize], th.bg[0] - 0.012, th.bg[1] - 0.012, th.bg[2] - 0.012, cov);

                // Inner dark shadow on top-left interior
                let dd = -sd_rounded_rect(px - off, py - off, cx, cy, hw, hh, radius);
                if dd < blur {
                    let s = (1.0 - dd.max(0.0) / blur).clamp(0.0, 1.0);
                    blend_px(&mut buf[row + x as usize], th.shadow_dark[0], th.shadow_dark[1], th.shadow_dark[2], s * s * th.shadow_alpha * 0.85 * cov);
                }
                // Inner light bounce on bottom-right interior
                let dl = -sd_rounded_rect(px + off, py + off, cx, cy, hw, hh, radius);
                if dl < blur {
                    let s = (1.0 - dl.max(0.0) / blur).clamp(0.0, 1.0);
                    blend_px(&mut buf[row + x as usize], th.shadow_light[0], th.shadow_light[1], th.shadow_light[2], s * s * th.light_alpha * 0.72 * cov);
                }
            }
        }
    }
}

fn neu_knob(buf: &mut [u32], cx: f32, cy: f32, r: f32, th: &Theme) {
    let rect = RectF { x: cx - r, y: cy - r, w: r * 2.0, h: r * 2.0 };
    neu_raised(buf, rect, r, 2.2, 4.5, th);
}

// ============================================================ Layout geometry

fn close_btn_center() -> (f32, f32) {
    (WIN_W as f32 - 34.0, 32.0)
}

fn theme_btn_rect() -> RectF {
    RectF { x: WIN_W as f32 - 142.0, y: 18.0, w: 84.0, h: 28.0 }
}

fn preset_rect(idx: usize) -> RectF {
    let bx = 24.0;
    let gap = 14.0;
    let w = (WIN_W as f32 - 48.0 - gap * 2.0) / 3.0;
    RectF { x: bx + idx as f32 * (w + gap), y: 74.0, w, h: 34.0 }
}

fn slider_track_rect(idx: usize) -> RectF {
    RectF { x: 162.0, y: SLIDERS[idx].y + 8.0, w: 196.0, h: 8.0 }
}

fn slider_hit_rect(idx: usize) -> RectF {
    RectF { x: 152.0, y: SLIDERS[idx].y - 3.0, w: 216.0, h: 28.0 }
}

fn fps_rect(idx: usize) -> RectF {
    let bx = 104.0;
    let gap = 10.0;
    let w = (WIN_W as f32 - 128.0 - gap * 4.0) / 5.0;
    RectF { x: bx + idx as f32 * (w + gap), y: 422.0, w, h: 30.0 }
}

fn toggle_switch_rect(idx: usize) -> RectF {
    let col = (idx % 2) as f32;
    let row = (idx / 2) as f32;
    RectF { x: 156.0 + col * 204.0, y: 472.0 + row * 38.0, w: 42.0, h: 22.0 }
}

fn toggle_hit_rect(idx: usize) -> RectF {
    let col = (idx % 2) as f32;
    let row = (idx / 2) as f32;
    RectF { x: 24.0 + col * 204.0, y: 468.0 + row * 38.0, w: 184.0, h: 30.0 }
}

fn palette_dot_center(idx: usize) -> (f32, f32) {
    (176.0 + idx as f32 * 48.0, 566.0)
}

fn save_btn_rect() -> RectF {
    RectF { x: WIN_W as f32 - 156.0, y: 604.0, w: 132.0, h: 34.0 }
}
fn reset_btn_rect() -> RectF {
    RectF { x: WIN_W as f32 - 246.0, y: 604.0, w: 78.0, h: 34.0 }
}
fn file_btn_rect() -> RectF {
    RectF { x: WIN_W as f32 - 332.0, y: 604.0, w: 74.0, h: 34.0 }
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
    let (ccx, ccy) = close_btn_center();
    if (mx - ccx).powi(2) + (my - ccy).powi(2) <= 16.0 * 16.0 {
        return Hit::Close;
    }
    if theme_btn_rect().contains(mx, my) { return Hit::ThemeToggle; }
    for i in 0..3 {
        if preset_rect(i).contains(mx, my) { return Hit::Preset(i); }
    }
    for i in 0..SLIDERS.len() {
        if slider_hit_rect(i).contains(mx, my) { return Hit::Slider(i); }
    }
    for i in 0..FPS_OPTIONS.len() {
        if fps_rect(i).contains(mx, my) { return Hit::Fps(i); }
    }
    for i in 0..4 {
        if toggle_hit_rect(i).contains(mx, my) { return Hit::Toggle(i); }
    }
    for i in 0..PALETTES.len() {
        let (px, py) = palette_dot_center(i);
        if (mx - px).powi(2) + (my - py).powi(2) <= 16.0 * 16.0 {
            return Hit::Palette(i);
        }
    }
    if save_btn_rect().contains(mx, my) { return Hit::Save; }
    if reset_btn_rect().contains(mx, my) { return Hit::Reset; }
    if file_btn_rect().contains(mx, my) { return Hit::OpenFile; }
    Hit::None
}

// ============================================================ Crisp GDI alpha text

fn draw_text(
    st: &mut NeuUi,
    text: &str,
    rect: RectF,
    font: win32::HGDIOBJ,
    col: [f32; 3],
    alpha: f32,
    align: u32,
) {
    if st.txt_bits.is_null() { return; }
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
        if dy < 0 || dy >= WIN_H { continue; }
        let srow = (y * WIN_W) as usize;
        let drow = (dy * WIN_W) as usize;
        for x in 0..rw {
            let dx = ox + x;
            if dx < 0 || dx >= WIN_W { continue; }
            let lum = ((txt_slice[srow + x as usize] >> 8) & 0xFF) as f32 / 255.0;
            if lum > 0.01 {
                blend_px(&mut st.buf[drow + dx as usize], col[0], col[1], col[2], lum * alpha);
            }
        }
    }
}

fn sync_dwm_theme(hwnd: win32::HWND, dark: bool) {
    unsafe {
        let d: i32 = if dark { 1 } else { 0 };
        win32::DwmSetWindowAttribute(
            hwnd,
            win32::DWMWA_USE_IMMERSIVE_DARK_MODE,
            &d as *const _ as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

// ============================================================ Full Neumorphism render

fn render(st: &mut NeuUi) {
    if st.bits.is_null() { return; }
    let total = (WIN_W * WIN_H) as usize;
    if st.buf.len() != total {
        st.buf = vec![0; total];
    }

    let dark = st.cfg.dark_theme;
    let th = if dark { THEME_DARK } else { THEME_LIGHT };
    let bg_u32 = pack_rgb(th.bg);
    st.buf.fill(bg_u32);

    // Header: Theme switch pill (raised) + Close circle button (raised/pressed on hover)
    let tb = theme_btn_rect();
    neu_raised(&mut st.buf, tb, 14.0, 2.8, 5.5, &th);
    // Tiny moon/sun geometric icon
    let ix = tb.x + 17.0;
    let iy = tb.y + tb.h * 0.5;
    if dark {
        fill_circle(&mut st.buf, ix, iy, 5.2, th.text_pri, 0.90);
        fill_circle(&mut st.buf, ix + 2.2, iy - 1.6, 4.4, th.bg, 1.0);
    } else {
        fill_circle(&mut st.buf, ix, iy, 4.0, th.text_pri, 0.90);
        stroke_circle(&mut st.buf, ix, iy, 6.4, 1.1, th.text_pri, 0.45);
    }

    let (ccx, ccy) = close_btn_center();
    let close_rect = RectF { x: ccx - 14.0, y: ccy - 14.0, w: 28.0, h: 28.0 };
    if st.hover == Hit::Close {
        neu_inset(&mut st.buf, close_rect, 14.0, 2.2, 4.5, &th);
    } else {
        neu_raised(&mut st.buf, close_rect, 14.0, 2.8, 5.5, &th);
    }
    draw_line_aa(&mut st.buf, ccx - 4.0, ccy - 4.0, ccx + 4.0, ccy + 4.0, 1.5, th.text_sec, 0.95);
    draw_line_aa(&mut st.buf, ccx + 4.0, ccy - 4.0, ccx - 4.0, ccy + 4.0, 1.5, th.text_sec, 0.95);

    // Subtle hairline under header
    let div_col = if dark { [1.0, 1.0, 1.0] } else { [0.0, 0.0, 0.0] };
    draw_hline(&mut st.buf, 24.0, WIN_W as f32 - 24.0, 60.0, div_col, th.divider);

    // Presets (raised inactive, inset pressed active!)
    for i in 0..3 {
        let r = preset_rect(i);
        if st.active_preset == Some(i) {
            neu_inset(&mut st.buf, r, 11.0, 2.6, 5.5, &th);
        } else {
            neu_raised(&mut st.buf, r, 11.0, 3.2, 6.5, &th);
        }
    }

    // Sliders (recessed inset track + smooth accent fill + raised circular knob)
    for i in 0..SLIDERS.len() {
        let tr = slider_track_rect(i);
        let s = &SLIDERS[i];
        let norm = ((slider_value(&st.cfg, i) - s.min) / (s.max - s.min)).clamp(0.0, 1.0);
        let knob_x = tr.x + norm * tr.w;
        let knob_y = tr.y + tr.h * 0.5;
        let active = st.dragging_slider == Some(i) || st.hover == Hit::Slider(i);

        neu_inset(&mut st.buf, tr, 4.0, 1.6, 3.5, &th);
        if norm > 0.01 {
            let fill = RectF { x: tr.x + 1.0, y: tr.y + 1.5, w: (norm * (tr.w - 2.0)).max(5.0), h: tr.h - 3.0 };
            fill_rrect(&mut st.buf, fill, 2.5, th.accent, 0.92);
        }
        neu_knob(&mut st.buf, knob_x, knob_y, if active { 9.5 } else { 8.5 }, &th);
        fill_circle(&mut st.buf, knob_x, knob_y, 2.8, th.accent, if active { 1.0 } else { 0.80 });
    }

    draw_hline(&mut st.buf, 24.0, WIN_W as f32 - 24.0, 408.0, div_col, th.divider);

    // FPS buttons (raised / inset)
    for i in 0..FPS_OPTIONS.len() {
        let r = fps_rect(i);
        if st.cfg.fps == FPS_OPTIONS[i] {
            neu_inset(&mut st.buf, r, 9.0, 2.2, 4.5, &th);
        } else {
            neu_raised(&mut st.buf, r, 9.0, 2.6, 5.2, &th);
        }
    }

    // Toggle switches (inset pill track + raised sliding knob)
    for i in 0..4 {
        let sw = toggle_switch_rect(i);
        let on = toggle_value(&st.cfg, i);
        neu_inset(&mut st.buf, sw, 11.0, 2.0, 4.0, &th);
        if on {
            let inner = RectF { x: sw.x + 2.0, y: sw.y + 2.0, w: sw.w - 4.0, h: sw.h - 4.0 };
            fill_rrect(&mut st.buf, inner, 9.0, th.accent, 0.25);
        }
        let kx = if on { sw.x + sw.w - 11.0 } else { sw.x + 11.0 };
        let ky = sw.y + sw.h * 0.5;
        neu_knob(&mut st.buf, kx, ky, 8.2, &th);
        fill_circle(&mut st.buf, kx, ky, 2.8, if on { th.accent } else { th.text_sec }, 0.90);
    }

    // Palette dots inside tactile neumorphic rings
    for i in 0..PALETTES.len() {
        let (px, py) = palette_dot_center(i);
        let p = &PALETTES[i];
        let active = is_active_palette(&st.cfg, i);
        let outer = RectF { x: px - 14.0, y: py - 14.0, w: 28.0, h: 28.0 };
        if active {
            neu_inset(&mut st.buf, outer, 14.0, 2.2, 4.5, &th);
            stroke_circle(&mut st.buf, px, py, 10.6, 1.5, th.accent, 0.92);
        } else {
            neu_raised(&mut st.buf, outer, 14.0, 2.6, 5.2, &th);
        }
        fill_circle(&mut st.buf, px, py, 7.6, p.top, 0.98);
        fill_circle(&mut st.buf, px + 1.5, py + 1.5, 4.6, p.shadow, 0.78);
    }

    draw_hline(&mut st.buf, 24.0, WIN_W as f32 - 24.0, 592.0, div_col, th.divider);

    // Bottom action buttons
    let sb = save_btn_rect();
    neu_raised(&mut st.buf, sb, 12.0, 3.0, 6.0, &th);
    fill_rrect(&mut st.buf, RectF { x: sb.x + 1.0, y: sb.y + 1.0, w: sb.w - 2.0, h: sb.h - 2.0 }, 11.0, th.accent, if st.hover == Hit::Save { 1.0 } else { 0.90 });

    let rb = reset_btn_rect();
    if st.hover == Hit::Reset {
        neu_inset(&mut st.buf, rb, 12.0, 2.2, 4.5, &th);
    } else {
        neu_raised(&mut st.buf, rb, 12.0, 2.8, 5.5, &th);
    }

    let fb = file_btn_rect();
    if st.hover == Hit::OpenFile {
        neu_inset(&mut st.buf, fb, 12.0, 2.2, 4.5, &th);
    } else {
        neu_raised(&mut st.buf, fb, 12.0, 2.8, 5.5, &th);
    }

    // Text pass
    let f_title = st.font_title;
    let f_sub = st.font_sub;
    let f_reg = st.font_reg;
    let f_semi = st.font_semi;
    let f_small = st.font_small;

    draw_text(st, "Winsnowfall", RectF { x: 24.0, y: 12.0, w: 180.0, h: 24.0 }, f_title, th.text_pri, 0.96, win32::DT_LEFT);
    draw_text(st, "v0.3.2 · Настройки", RectF { x: 24.0, y: 34.0, w: 180.0, h: 16.0 }, f_sub, th.text_sec, 0.88, win32::DT_LEFT);
    draw_text(st, if dark { "Тёмная" } else { "Светлая" }, RectF { x: tb.x + 25.0, y: tb.y, w: tb.w - 29.0, h: tb.h }, f_small, th.text_pri, 0.92, win32::DT_CENTER);

    for (i, name) in ["Лёгкий", "Средний", "Метель"].iter().enumerate() {
        let active = st.active_preset == Some(i);
        draw_text(st, name, preset_rect(i), if active { f_semi } else { f_reg }, if active { th.accent } else { th.text_sec }, 0.96, win32::DT_CENTER);
    }

    for (i, s) in SLIDERS.iter().enumerate() {
        draw_text(st, s.label, RectF { x: 24.0, y: s.y, w: 132.0, h: 24.0 }, f_reg, th.text_pri, 0.90, win32::DT_LEFT);
        let val_str = slider_label(&st.cfg, i);
        draw_text(st, &val_str, RectF { x: 364.0, y: s.y, w: 52.0, h: 24.0 }, f_semi, th.text_sec, 0.96, win32::DT_RIGHT);
    }

    draw_text(st, "FPS", RectF { x: 24.0, y: 422.0, w: 72.0, h: 30.0 }, f_semi, th.text_pri, 0.90, win32::DT_LEFT);
    for (i, f) in FPS_OPTIONS.iter().enumerate() {
        let active = st.cfg.fps == *f;
        draw_text(st, &format!("{}", f), fps_rect(i), if active { f_semi } else { f_small }, if active { th.accent } else { th.text_sec }, 0.96, win32::DT_CENTER);
    }

    for (i, label) in TOGGLE_LABELS.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        draw_text(st, label, RectF { x: 24.0 + col * 204.0, y: 468.0 + row * 38.0, w: 126.0, h: 30.0 }, f_reg, th.text_pri, 0.90, win32::DT_LEFT);
    }

    draw_text(st, "Палитра", RectF { x: 24.0, y: 551.0, w: 110.0, h: 30.0 }, f_reg, th.text_pri, 0.90, win32::DT_LEFT);

    let status_copy = st.status.clone();
    draw_text(st, &status_copy, RectF { x: 24.0, y: 604.0, w: 82.0, h: 34.0 }, f_sub, th.text_sec, 0.88, win32::DT_LEFT);

    draw_text(st, "Сохранить", sb, f_semi, th.on_accent, 0.98, win32::DT_CENTER);
    draw_text(st, "Сброс", rb, f_reg, th.text_pri, 0.88, win32::DT_CENTER);
    draw_text(st, "Файл", fb, f_reg, th.text_pri, 0.88, win32::DT_CENTER);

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
            let mut ps = std::mem::zeroed::<win32::PAINTSTRUCT>();
            let hdc = win32::BeginPaint(hwnd, &mut ps);
            UI.with(|cell| {
                let st = cell.borrow();
                if !st.mem_dc.is_null() {
                    win32::BitBlt(hdc, 0, 0, WIN_W, WIN_H, st.mem_dc, 0, 0, win32::SRCCOPY);
                }
            });
            win32::EndPaint(hwnd, &ps);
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
                    Hit::ThemeToggle => {
                        st.cfg.dark_theme = !st.cfg.dark_theme;
                        sync_dwm_theme(hwnd, st.cfg.dark_theme);
                        st.status = if st.cfg.dark_theme { "Тёмная тема" } else { "Светлая тема" }.to_string();
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Preset(i) => {
                        let name = match i { 0 => "light", 1 => "medium", _ => "blizzard" };
                        st.cfg.apply_preset(name);
                        st.active_preset = Some(i);
                        st.status = ["Лёгкий", "Средний", "Метель"][i].to_string();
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
                        st.status = p.name.to_string();
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Save => {
                        match st.cfg.save(&st.cfg_path) {
                            Ok(_) => st.status = "Сохранено".to_string(),
                            Err(_) => st.status = "Ошибка".to_string(),
                        }
                        render(&mut st);
                    }
                    Hit::Reset => {
                        let keep_dark = st.cfg.dark_theme;
                        st.cfg = Config::default();
                        st.cfg.dark_theme = keep_dark;
                        st.active_preset = Some(1);
                        st.status = "Сброшено".to_string();
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::OpenFile => {
                        OPEN_FILE_REQ.store(true, Ordering::Relaxed);
                    }
                    Hit::None => {
                        st.dragging_window = true;
                        win32::GetCursorPos(&mut st.drag_start_cursor);
                        st.drag_start_win = win32::POINT { x: st.win_x, y: st.win_y };
                        win32::SetCapture(hwnd);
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
            let cls = win32::wide("WinsnowfallNeuSettings");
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

            unsafe {
                let round: i32 = win32::DWMWCP_ROUND;
                win32::DwmSetWindowAttribute(
                    hwnd,
                    win32::DWMWA_WINDOW_CORNER_PREFERENCE,
                    &round as *const _ as *const c_void,
                    std::mem::size_of::<i32>() as u32,
                );
            }
            sync_dwm_theme(hwnd, st.cfg.dark_theme);

            let (dc, dib, old, bits) = create_dib(WIN_W, WIN_H);
            st.mem_dc = dc; st.dib = dib; st.old_obj = old; st.bits = bits;

            let (tdc, tdib, told, tbits) = create_dib(WIN_W, WIN_H);
            st.txt_dc = tdc; st.txt_dib = tdib; st.txt_old = told; st.txt_bits = tbits;

            let face = win32::wide("Bahnschrift");
            unsafe {
                st.font_title = win32::CreateFontW(-19, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_sub = win32::CreateFontW(-11, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_reg = win32::CreateFontW(-13, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_semi = win32::CreateFontW(-12, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_small = win32::CreateFontW(-11, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
            }
        }

        sync_dwm_theme(st.hwnd, st.cfg.dark_theme);
        st.status = "На лету".to_string();
        st.visible = true;
        render(&mut st);
        unsafe {
            win32::ShowWindow(st.hwnd, win32::SW_SHOW);
            win32::SetForegroundWindow(st.hwnd);
        }
    });
}
