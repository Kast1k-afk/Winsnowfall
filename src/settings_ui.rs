use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::Config;
use crate::win32;

const PAD: i32 = 20;
const CARD_W: i32 = 440;
const CARD_H: i32 = 640;
const WIN_W: i32 = CARD_W + PAD * 2;
const WIN_H: i32 = CARD_H + PAD * 2;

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

const SLIDERS: [SliderDef; 8] = [
    SliderDef { label: "Интенсивность", y: 122.0, min: 0.0, max: 1000.0 },
    SliderDef { label: "Макс. частиц", y: 158.0, min: 200.0, max: 20000.0 },
    SliderDef { label: "Размер частиц", y: 194.0, min: 0.3, max: 2.5 },
    SliderDef { label: "Высота сугробов", y: 230.0, min: 4.0, max: 80.0 },
    SliderDef { label: "Ветер", y: 266.0, min: -150.0, max: 150.0 },
    SliderDef { label: "Порывы", y: 302.0, min: 0.0, max: 150.0 },
    SliderDef { label: "Позёмка", y: 338.0, min: 0.0, max: 2.5 },
    SliderDef { label: "Оттенок света", y: 374.0, min: -1.0, max: 1.0 },
];

const TOGGLE_LABELS: [&str; 4] = [
    "Снег внутри окон",
    "Снег на панели задач",
    "Сосульки на окнах",
    "Реакция на мышь",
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
            font_sub: std::ptr::null_mut(),
            font_reg: std::ptr::null_mut(),
            font_semi: std::ptr::null_mut(),
            font_small: std::ptr::null_mut(),
            buf: Vec::new(),
            cfg: Config::default(),
            cfg_path: PathBuf::new(),
            visible: false,
            status: "Изменения применяются на лету".to_string(),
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

// ============================================================ SDF & Blend helpers

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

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
    let sr = (r.clamp(0.0, 1.0) * a) * 255.0;
    let sg = (g.clamp(0.0, 1.0) * a) * 255.0;
    let sb = (b.clamp(0.0, 1.0) * a) * 255.0;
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

// ============================================================ Layout helpers

fn close_btn_center() -> (f32, f32) {
    (PAD as f32 + CARD_W as f32 - 28.0, PAD as f32 + 28.0)
}

fn preset_rect(idx: usize) -> RectF {
    let bx = PAD as f32 + 20.0;
    let bw = CARD_W as f32 - 40.0;
    let seg_w = (bw - 8.0) / 3.0;
    RectF {
        x: bx + 4.0 + idx as f32 * seg_w,
        y: PAD as f32 + 72.0,
        w: seg_w,
        h: 30.0,
    }
}

fn slider_track_rect(idx: usize) -> RectF {
    RectF {
        x: PAD as f32 + 162.0,
        y: PAD as f32 + SLIDERS[idx].y + 8.0,
        w: 186.0,
        h: 6.0,
    }
}

fn slider_hit_rect(idx: usize) -> RectF {
    RectF {
        x: PAD as f32 + 154.0,
        y: PAD as f32 + SLIDERS[idx].y - 3.0,
        w: 202.0,
        h: 28.0,
    }
}

fn fps_rect(idx: usize) -> RectF {
    let bx = PAD as f32 + 162.0;
    let gap = 6.0;
    let w = (254.0 - gap * 4.0) / 5.0;
    RectF {
        x: bx + idx as f32 * (w + gap),
        y: PAD as f32 + 412.0,
        w,
        h: 26.0,
    }
}

fn toggle_rect(idx: usize) -> RectF {
    let col = (idx % 2) as f32;
    let row = (idx / 2) as f32;
    let x = PAD as f32 + 20.0 + col * 204.0;
    let y = PAD as f32 + 454.0 + row * 34.0;
    RectF { x: x + 152.0, y: y + 1.0, w: 40.0, h: 22.0 }
}

fn toggle_hit_rect(idx: usize) -> RectF {
    let col = (idx % 2) as f32;
    let row = (idx / 2) as f32;
    RectF {
        x: PAD as f32 + 20.0 + col * 204.0,
        y: PAD as f32 + 451.0 + row * 34.0,
        w: 196.0,
        h: 28.0,
    }
}

fn palette_rect(idx: usize) -> RectF {
    let bx = PAD as f32 + 112.0;
    let gap = 10.0;
    let w = 52.0;
    RectF {
        x: bx + idx as f32 * (w + gap),
        y: PAD as f32 + 530.0,
        w,
        h: 24.0,
    }
}

fn save_btn_rect() -> RectF {
    RectF { x: PAD as f32 + 20.0, y: PAD as f32 + 586.0, w: 170.0, h: 36.0 }
}
fn reset_btn_rect() -> RectF {
    RectF { x: PAD as f32 + 200.0, y: PAD as f32 + 586.0, w: 105.0, h: 36.0 }
}
fn file_btn_rect() -> RectF {
    RectF { x: PAD as f32 + 315.0, y: PAD as f32 + 586.0, w: 105.0, h: 36.0 }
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
    let cdx = mx - ccx;
    let cdy = my - ccy;
    if cdx * cdx + cdy * cdy <= 14.0 * 14.0 {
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
        if palette_rect(i).contains(mx, my) {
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
    // Clear only target region
    for y in 0..rh {
        let row = (y * WIN_W) as usize;
        txt_slice[row..row + rw as usize].fill(0);
    }
    let wtext = win32::wide(text);
    unsafe {
        let old = win32::SelectObject(st.txt_dc, font);
        win32::SetBkMode(st.txt_dc, win32::TRANSPARENT);
        win32::SetTextColor(st.txt_dc, 0x00FF_FFFF);
        let mut rc = win32::RECT {
            left: 0,
            top: 0,
            right: rw,
            bottom: rh,
        };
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
            let px = txt_slice[srow + x as usize];
            let lum = ((px >> 8) & 0xFF) as f32 / 255.0;
            if lum > 0.01 {
                blend_px(&mut st.buf[drow + dx as usize], col[0], col[1], col[2], lum * alpha);
            }
        }
    }
}

// ============================================================ Render full panel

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

    let card = RectF {
        x: PAD as f32,
        y: PAD as f32,
        w: CARD_W as f32,
        h: CARD_H as f32,
    };
    let cx = card.x + card.w * 0.5;
    let cy = card.y + card.h * 0.5;
    let hw = card.w * 0.5;
    let hh = card.h * 0.5;
    const R: f32 = 26.0;

    // Pass 1: Soft outer shadow + frosted Liquid Glass card + refraction orbs + specular sheen
    for y in 0..WIN_H {
        let py = y as f32 + 0.5;
        let row = (y * WIN_W) as usize;
        let vy = (py - card.y) / card.h;
        for x in 0..WIN_W {
            let px = x as f32 + 0.5;
            let d = sd_rounded_rect(px, py, cx, cy, hw, hh, R);

            // Outer drop shadow
            if d > -1.0 {
                let sd = sd_rounded_rect(px, py - 5.0, cx, cy, hw, hh, R);
                if sd >= 0.0 && sd < 20.0 {
                    let sh = 1.0 - sd / 20.0;
                    let sh_a = sh * sh * 0.42;
                    blend_px(&mut st.buf[row + x as usize], 0.0, 0.01, 0.04, sh_a);
                }
            }

            if d < 0.8 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                let ux = (px - card.x) / card.w;

                // Deep frosted translucent glass base
                let mut r = 0.085 + 0.035 * (1.0 - vy);
                let mut g = 0.115 + 0.045 * (1.0 - vy);
                let mut b = 0.175 + 0.065 * (1.0 - vy);

                // Subtle internal Liquid Glass color refraction orbs
                let d1 = ((ux - 0.14).powi(2) + (vy - 0.10).powi(2)).sqrt();
                let orb1 = (1.0 - d1 * 1.9).max(0.0).powi(2);
                r += orb1 * 0.08;
                g += orb1 * 0.16;
                b += orb1 * 0.24;

                let d2 = ((ux - 0.88).powi(2) + (vy - 0.14).powi(2)).sqrt();
                let orb2 = (1.0 - d2 * 2.0).max(0.0).powi(2);
                r += orb2 * 0.16;
                g += orb2 * 0.10;
                b += orb2 * 0.20;

                let d3 = ((ux - 0.78).powi(2) + (vy - 0.90).powi(2)).sqrt();
                let orb3 = (1.0 - d3 * 2.1).max(0.0).powi(2);
                r += orb3 * 0.06;
                g += orb3 * 0.13;
                b += orb3 * 0.22;

                // Top glossy reflection sheen
                let sheen = (1.0 - smoothstep(0.0, 0.34, vy + ux * 0.08)) * 0.12;
                r += sheen;
                g += sheen * 1.04;
                b += sheen * 1.12;

                // Inner luminous glass rim (stronger at top & left like real curved glass)
                let edge_band = (-d).max(0.0);
                let rim = (-edge_band * 0.85).exp();
                let dir_light = (0.55 + 0.45 * (1.0 - vy) + 0.18 * (1.0 - ux)).clamp(0.0, 1.3);
                let rim_glow = rim * 0.24 * dir_light;
                r += rim_glow * 0.92;
                g += rim_glow * 0.97;
                b += rim_glow * 1.05;

                // Crisp 1px bright glass border line
                let border = (1.0 - (d + 0.9).abs() / 0.9).clamp(0.0, 1.0);
                let b_alpha = border * (0.28 + 0.34 * (1.0 - vy));
                let a = (0.84 - 0.05 * vy).clamp(0.76, 0.88) * cov;
                blend_px(&mut st.buf[row + x as usize], r, g, b, a);
                if b_alpha > 0.01 {
                    blend_px(&mut st.buf[row + x as usize], 0.88, 0.95, 1.0, b_alpha * cov);
                }
            }
        }
    }

    // Header snowflake emblem + close button
    let em_x = PAD as f32 + 30.0;
    let em_y = PAD as f32 + 31.0;
    fill_circle(&mut st.buf, em_x, em_y, 13.0, [0.72, 0.88, 1.0], 0.18);
    for i in 0..3 {
        let a = i as f32 * std::f32::consts::PI / 3.0;
        let dx = a.cos() * 7.2;
        let dy = a.sin() * 7.2;
        draw_line_aa(&mut st.buf, em_x - dx, em_y - dy, em_x + dx, em_y + dy, 1.6, [0.92, 0.97, 1.0], 0.95);
    }

    let (ccx, ccy) = close_btn_center();
    let close_hover = st.hover == Hit::Close;
    fill_circle(
        &mut st.buf,
        ccx,
        ccy,
        13.0,
        if close_hover { [0.95, 0.36, 0.42] } else { [1.0, 1.0, 1.0] },
        if close_hover { 0.72 } else { 0.10 },
    );
    draw_line_aa(&mut st.buf, ccx - 4.0, ccy - 4.0, ccx + 4.0, ccy + 4.0, 1.6, [1.0, 1.0, 1.0], 0.92);
    draw_line_aa(&mut st.buf, ccx + 4.0, ccy - 4.0, ccx - 4.0, ccy + 4.0, 1.6, [1.0, 1.0, 1.0], 0.92);

    // Preset segmented glass bar
    let seg_bg = RectF {
        x: PAD as f32 + 20.0,
        y: PAD as f32 + 68.0,
        w: CARD_W as f32 - 40.0,
        h: 38.0,
    };
    fill_rrect(&mut st.buf, seg_bg, 19.0, [1.0, 1.0, 1.0], 0.08);
    stroke_rrect(&mut st.buf, seg_bg, 19.0, 1.0, [1.0, 1.0, 1.0], 0.14);

    let preset_names = ["Лёгкий", "Средний", "Метель"];
    for i in 0..3 {
        let r = preset_rect(i);
        let active = st.active_preset == Some(i);
        let hov = st.hover == Hit::Preset(i);
        if active {
            fill_rrect(&mut st.buf, r, 15.0, [0.76, 0.90, 1.0], 0.30);
            stroke_rrect(&mut st.buf, r, 15.0, 1.0, [1.0, 1.0, 1.0], 0.50);
        } else if hov {
            fill_rrect(&mut st.buf, r, 15.0, [1.0, 1.0, 1.0], 0.12);
        }
    }

    // Sliders
    for i in 0..SLIDERS.len() {
        let tr = slider_track_rect(i);
        let s = &SLIDERS[i];
        let norm = ((slider_value(&st.cfg, i) - s.min) / (s.max - s.min)).clamp(0.0, 1.0);
        let knob_x = tr.x + norm * tr.w;
        let knob_y = tr.y + tr.h * 0.5;
        let hov = st.hover == Hit::Slider(i) || st.dragging_slider == Some(i);

        // Groove
        fill_rrect(&mut st.buf, tr, 3.0, [1.0, 1.0, 1.0], 0.16);
        // Active fill
        if norm > 0.01 {
            let fill = RectF { x: tr.x, y: tr.y, w: (norm * tr.w).max(6.0), h: tr.h };
            fill_rrect(&mut st.buf, fill, 3.0, [0.72, 0.90, 1.0], if hov { 0.95 } else { 0.80 });
        }
        // Soft knob shadow
        fill_circle(&mut st.buf, knob_x, knob_y + 1.5, if hov { 9.5 } else { 8.5 }, [0.0, 0.02, 0.06], 0.42);
        // Glossy glass knob
        fill_circle(&mut st.buf, knob_x, knob_y, if hov { 8.5 } else { 7.5 }, [0.96, 0.98, 1.0], 0.96);
        fill_circle(&mut st.buf, knob_x - 1.5, knob_y - 2.0, 3.0, [1.0, 1.0, 1.0], 0.8);
    }

    // Divider line
    draw_line_aa(&mut st.buf, PAD as f32 + 20.0, PAD as f32 + 402.0, PAD as f32 + CARD_W as f32 - 20.0, PAD as f32 + 402.0, 1.0, [1.0, 1.0, 1.0], 0.10);

    // FPS pills
    for i in 0..FPS_OPTIONS.len() {
        let r = fps_rect(i);
        let active = st.cfg.fps == FPS_OPTIONS[i];
        let hov = st.hover == Hit::Fps(i);
        if active {
            fill_rrect(&mut st.buf, r, 13.0, [0.72, 0.90, 1.0], 0.32);
            stroke_rrect(&mut st.buf, r, 13.0, 1.0, [1.0, 1.0, 1.0], 0.52);
        } else {
            fill_rrect(&mut st.buf, r, 13.0, [1.0, 1.0, 1.0], if hov { 0.14 } else { 0.07 });
            stroke_rrect(&mut st.buf, r, 13.0, 1.0, [1.0, 1.0, 1.0], 0.12);
        }
    }

    // Toggle switches
    for i in 0..4 {
        let tr = toggle_rect(i);
        let on = toggle_value(&st.cfg, i);
        let hov = st.hover == Hit::Toggle(i);
        let col = if on { [0.46, 0.78, 1.0] } else { [1.0, 1.0, 1.0] };
        let alpha = if on {
            if hov { 0.90 } else { 0.78 }
        } else if hov {
            0.22
        } else {
            0.14
        };
        fill_rrect(&mut st.buf, tr, 11.0, col, alpha);
        stroke_rrect(&mut st.buf, tr, 11.0, 1.0, [1.0, 1.0, 1.0], if on { 0.45 } else { 0.18 });
        let kx = if on { tr.x + tr.w - 11.0 } else { tr.x + 11.0 };
        let ky = tr.y + tr.h * 0.5;
        fill_circle(&mut st.buf, kx, ky + 1.0, 8.5, [0.0, 0.02, 0.06], 0.30);
        fill_circle(&mut st.buf, kx, ky, 8.0, [1.0, 1.0, 1.0], 0.96);
    }

    // Palette swatches
    for i in 0..PALETTES.len() {
        let r = palette_rect(i);
        let p = &PALETTES[i];
        let active = is_active_palette(&st.cfg, i);
        let hov = st.hover == Hit::Palette(i);
        let left_r = RectF { x: r.x, y: r.y, w: r.w * 0.5, h: r.h };
        let right_r = RectF { x: r.x + r.w * 0.5, y: r.y, w: r.w * 0.5, h: r.h };
        fill_rrect(&mut st.buf, r, 12.0, p.mid, 0.95);
        fill_rrect(&mut st.buf, left_r, 12.0, p.top, 0.95);
        fill_rrect(&mut st.buf, right_r, 12.0, p.shadow, 0.95);
        if active {
            stroke_rrect(&mut st.buf, r, 12.0, 2.2, [1.0, 1.0, 1.0], 0.95);
        } else if hov {
            stroke_rrect(&mut st.buf, r, 12.0, 1.4, [1.0, 1.0, 1.0], 0.60);
        } else {
            stroke_rrect(&mut st.buf, r, 12.0, 1.0, [1.0, 1.0, 1.0], 0.25);
        }
    }

    // Divider above buttons
    draw_line_aa(&mut st.buf, PAD as f32 + 20.0, PAD as f32 + 562.0, PAD as f32 + CARD_W as f32 - 20.0, PAD as f32 + 562.0, 1.0, [1.0, 1.0, 1.0], 0.10);

    // Bottom buttons
    let sb = save_btn_rect();
    let s_hov = st.hover == Hit::Save;
    fill_rrect(&mut st.buf, sb, 18.0, [0.56, 0.82, 1.0], if s_hov { 0.58 } else { 0.42 });
    stroke_rrect(&mut st.buf, sb, 18.0, 1.2, [1.0, 1.0, 1.0], if s_hov { 0.85 } else { 0.55 });

    let rb = reset_btn_rect();
    fill_rrect(&mut st.buf, rb, 18.0, [1.0, 1.0, 1.0], if st.hover == Hit::Reset { 0.18 } else { 0.09 });
    stroke_rrect(&mut st.buf, rb, 18.0, 1.0, [1.0, 1.0, 1.0], 0.20);

    let fb = file_btn_rect();
    fill_rrect(&mut st.buf, fb, 18.0, [1.0, 1.0, 1.0], if st.hover == Hit::OpenFile { 0.18 } else { 0.09 });
    stroke_rrect(&mut st.buf, fb, 18.0, 1.0, [1.0, 1.0, 1.0], 0.20);

    // Crisp anti-aliased text pass
    let f_title = st.font_title;
    let f_sub = st.font_sub;
    let f_reg = st.font_reg;
    let f_semi = st.font_semi;
    let f_small = st.font_small;

    draw_text(st, "Winsnowfall", RectF { x: PAD as f32 + 52.0, y: PAD as f32 + 12.0, w: 220.0, h: 24.0 }, f_title, [0.98, 0.99, 1.0], 0.96, win32::DT_LEFT);
    draw_text(st, "Liquid Glass · v0.3.1", RectF { x: PAD as f32 + 52.0, y: PAD as f32 + 34.0, w: 220.0, h: 16.0 }, f_sub, [0.74, 0.84, 0.95], 0.72, win32::DT_LEFT);

    for (i, name) in preset_names.iter().enumerate() {
        let r = preset_rect(i);
        let active = st.active_preset == Some(i);
        draw_text(st, name, r, if active { f_semi } else { f_reg }, [1.0, 1.0, 1.0], if active { 0.98 } else { 0.76 }, win32::DT_CENTER);
    }

    for (i, s) in SLIDERS.iter().enumerate() {
        draw_text(st, s.label, RectF { x: PAD as f32 + 20.0, y: PAD as f32 + s.y, w: 135.0, h: 22.0 }, f_reg, [0.92, 0.95, 1.0], 0.88, win32::DT_LEFT);
        let val_str = slider_label(&st.cfg, i);
        draw_text(st, &val_str, RectF { x: PAD as f32 + 356.0, y: PAD as f32 + s.y, w: 64.0, h: 22.0 }, f_semi, [0.80, 0.92, 1.0], 0.94, win32::DT_RIGHT);
    }

    draw_text(st, "Частота кадров", RectF { x: PAD as f32 + 20.0, y: PAD as f32 + 414.0, w: 135.0, h: 22.0 }, f_reg, [0.92, 0.95, 1.0], 0.88, win32::DT_LEFT);
    for (i, f) in FPS_OPTIONS.iter().enumerate() {
        let r = fps_rect(i);
        let active = st.cfg.fps == *f;
        draw_text(st, &format!("{}", f), r, if active { f_semi } else { f_reg }, [1.0, 1.0, 1.0], if active { 0.98 } else { 0.75 }, win32::DT_CENTER);
    }

    for (i, label) in TOGGLE_LABELS.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let lx = PAD as f32 + 20.0 + col * 204.0;
        let ly = PAD as f32 + 454.0 + row * 34.0;
        draw_text(st, label, RectF { x: lx, y: ly + 1.0, w: 148.0, h: 22.0 }, f_reg, [0.93, 0.96, 1.0], 0.90, win32::DT_LEFT);
    }

    draw_text(st, "Палитра", RectF { x: PAD as f32 + 20.0, y: PAD as f32 + 531.0, w: 85.0, h: 22.0 }, f_reg, [0.92, 0.95, 1.0], 0.88, win32::DT_LEFT);

    let status_copy = st.status.clone();
    draw_text(st, &status_copy, RectF { x: PAD as f32 + 20.0, y: PAD as f32 + 566.0, w: CARD_W as f32 - 40.0, h: 16.0 }, f_small, [0.76, 0.88, 1.0], 0.82, win32::DT_CENTER);

    draw_text(st, "Сохранить", sb, f_semi, [1.0, 1.0, 1.0], 0.98, win32::DT_CENTER);
    draw_text(st, "Сбросить", rb, f_reg, [0.94, 0.97, 1.0], 0.88, win32::DT_CENTER);
    draw_text(st, "Конфиг", fb, f_reg, [0.94, 0.97, 1.0], 0.88, win32::DT_CENTER);

    // Copy to DIB and present via UpdateLayeredWindow
    unsafe {
        std::ptr::copy_nonoverlapping(st.buf.as_ptr(), st.bits, total);
        let dst = win32::POINT { x: st.win_x, y: st.win_y };
        let size = win32::SIZE { cx: WIN_W, cy: WIN_H };
        let src = win32::POINT { x: 0, y: 0 };
        let blend = win32::BLENDFUNCTION {
            BlendOp: win32::AC_SRC_OVER,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: win32::AC_SRC_ALPHA,
        };
        win32::UpdateLayeredWindow(
            st.hwnd,
            std::ptr::null_mut(),
            &dst,
            &size,
            st.mem_dc,
            &src,
            0,
            &blend,
            win32::ULW_ALPHA,
        );
    }
}

// ============================================================ Window procedure

fn mouse_xy(lparam: isize) -> (f32, f32) {
    let x = (lparam & 0xFFFF) as i16 as f32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: win32::HWND,
    msg: win32::UINT,
    wparam: win32::WPARAM,
    lparam: win32::LPARAM,
) -> win32::LRESULT {
    match msg {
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
                    st.status = "Применено на лету (не сохранено)".to_string();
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
                let h = hit_test(mx, my);
                match h {
                    Hit::Close => {
                        st.visible = false;
                        win32::ShowWindow(hwnd, win32::SW_HIDE);
                    }
                    Hit::Preset(i) => {
                        let name = match i { 0 => "light", 1 => "medium", _ => "blizzard" };
                        st.cfg.apply_preset(name);
                        st.active_preset = Some(i);
                        st.status = format!("Пресет «{}» применён", ["Лёгкий", "Средний", "Метель"][i]);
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
                        st.status = "Применено на лету (не сохранено)".to_string();
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Fps(i) => {
                        st.cfg.fps = FPS_OPTIONS[i];
                        st.status = format!("FPS: {} (применено на лету)", FPS_OPTIONS[i]);
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Toggle(i) => {
                        flip_toggle(&mut st.cfg, i);
                        st.status = "Применено на лету (не сохранено)".to_string();
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Palette(i) => {
                        let p = &PALETTES[i];
                        st.cfg.top = p.top;
                        st.cfg.mid = p.mid;
                        st.cfg.shadow = p.shadow;
                        st.status = format!("Палитра «{}» применена", p.name);
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Save => {
                        match st.cfg.save(&st.cfg_path) {
                            Ok(_) => st.status = "Сохранено в winsnowfall.conf ✓".to_string(),
                            Err(_) => st.status = "Ошибка сохранения файла".to_string(),
                        }
                        render(&mut st);
                    }
                    Hit::Reset => {
                        st.cfg = Config::default();
                        st.active_preset = Some(1);
                        st.status = "Сброшено на значения по умолчанию".to_string();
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

            let title = win32::wide("Winsnowfall — Настройки");
            let hwnd = unsafe {
                win32::CreateWindowExW(
                    win32::WS_EX_LAYERED | win32::WS_EX_TOPMOST | win32::WS_EX_TOOLWINDOW,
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

            let (dc, dib, old, bits) = create_dib(WIN_W, WIN_H);
            st.mem_dc = dc; st.dib = dib; st.old_obj = old; st.bits = bits;

            let (tdc, tdib, told, tbits) = create_dib(WIN_W, WIN_H);
            st.txt_dc = tdc; st.txt_dib = tdib; st.txt_old = told; st.txt_bits = tbits;

            let face = win32::wide("Segoe UI");
            unsafe {
                st.font_title = win32::CreateFontW(-19, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_sub = win32::CreateFontW(-11, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_reg = win32::CreateFontW(-13, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_semi = win32::CreateFontW(-13, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_small = win32::CreateFontW(-11, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
            }
        }

        st.status = "Изменения применяются на лету".to_string();
        st.visible = true;
        render(&mut st);
        unsafe {
            win32::ShowWindow(st.hwnd, win32::SW_SHOW);
            win32::SetForegroundWindow(st.hwnd);
        }
    });
}
