use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::Config;
use crate::win32;

const WIN_W: i32 = 720;
const WIN_H: i32 = 500;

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

const TEXT_PRI: [f32; 3] = [0.97, 0.98, 1.0];
const TEXT_SEC: [f32; 3] = [0.70, 0.76, 0.88];
const TEXT_VAL: [f32; 3] = [0.80, 0.93, 1.0];

const CYAN: [f32; 3] = [0.16, 0.84, 0.96];
const INDIGO: [f32; 3] = [0.39, 0.40, 0.96];
const VIOLET: [f32; 3] = [0.68, 0.36, 0.98];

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
    SliderDef { label: "Плотность", y: 108.0, min: 0.0, max: 1000.0 },
    SliderDef { label: "Макс. частиц", y: 142.0, min: 200.0, max: 20000.0 },
    SliderDef { label: "Размер частиц", y: 176.0, min: 0.3, max: 2.5 },
    SliderDef { label: "Высота сугробов", y: 210.0, min: 4.0, max: 80.0 },
    SliderDef { label: "Ветер", y: 244.0, min: -150.0, max: 150.0 },
    SliderDef { label: "Порывы", y: 278.0, min: 0.0, max: 150.0 },
    SliderDef { label: "Позёмка", y: 312.0, min: 0.0, max: 2.5 },
    SliderDef { label: "Оттенок света", y: 346.0, min: -1.0, max: 1.0 },
];

const TOGGLE_LABELS: [&str; 4] = [
    "Снег внутри окон",
    "На панели задач",
    "Сосульки на окнах",
    "Реакция на курсор",
];

// Dashboard grid layout
const CARD_PRESETS: RectF = RectF { x: 24.0, y: 74.0, w: 294.0, h: 76.0 };
const CARD_BEHAVIOR: RectF = RectF { x: 24.0, y: 164.0, w: 294.0, h: 172.0 };
const CARD_PALETTE: RectF = RectF { x: 24.0, y: 350.0, w: 294.0, h: 80.0 };
const CARD_PHYSICS: RectF = RectF { x: 334.0, y: 74.0, w: 362.0, h: 306.0 };
const CARD_FPS: RectF = RectF { x: 334.0, y: 394.0, w: 362.0, h: 36.0 };
const ALL_CARDS: [RectF; 5] = [CARD_PRESETS, CARD_BEHAVIOR, CARD_PALETTE, CARD_PHYSICS, CARD_FPS];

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

    bg_sharp: Vec<[f32; 3]>,
    bg_blur: Vec<[f32; 3]>,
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
            bg_sharp: Vec::new(),
            bg_blur: Vec::new(),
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

// ============================================================ Color & SDF helpers

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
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
    let sr = r.clamp(0.0, 1.0) * a * 255.0;
    let sg = g.clamp(0.0, 1.0) * a * 255.0;
    let sb = b.clamp(0.0, 1.0) * a * 255.0;
    let ex = *dst;
    let db = (ex & 0xFF) as f32;
    let dg = ((ex >> 8) & 0xFF) as f32;
    let dr = ((ex >> 16) & 0xFF) as f32;
    let or_ = (sr + dr * inv + 0.5).clamp(0.0, 255.0) as u32;
    let og = (sg + dg * inv + 0.5).clamp(0.0, 255.0) as u32;
    let ob = (sb + db * inv + 0.5).clamp(0.0, 255.0) as u32;
    *dst = 0xFF00_0000 | (or_ << 16) | (og << 8) | ob;
}

#[inline]
fn pack_rgb(c: [f32; 3]) -> u32 {
    let r = (c[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let g = (c[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let b = (c[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

// ============================================================ Mesh gradient + 3D glass spheres + blur

fn build_backgrounds() -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let w = WIN_W as usize;
    let h = WIN_H as usize;
    let mut sharp = vec![[0.0f32; 3]; w * h];

    // Smooth abstract 3D glass spheres behind the floating dashboard cards
    let spheres: [(f32, f32, f32, [f32; 3], [f32; 3]); 4] = [
        (105.0, 120.0, 118.0, [0.12, 0.85, 1.0], [0.40, 0.36, 0.98]),  // top-left cyan/indigo sphere
        (610.0, 110.0, 134.0, [0.76, 0.36, 1.0], [0.22, 0.72, 1.0]),   // top-right violet/cyan sphere
        (585.0, 415.0, 108.0, [0.10, 0.90, 0.96], [0.36, 0.34, 0.95]), // bottom-right cyan sphere
        (250.0, 435.0, 96.0, [0.82, 0.38, 0.98], [0.38, 0.42, 0.98]),  // bottom-left warm violet sphere
    ];

    for y in 0..h {
        let vy = y as f32 / h as f32;
        for x in 0..w {
            let ux = x as f32 / w as f32;

            // Deep electric indigo / cyan / warm violet mesh gradient
            let mut r = 0.045;
            let mut g = 0.055;
            let mut b = 0.125;

            let m1 = (1.0 - (((ux - 0.12) * 1.45).powi(2) + ((vy - 0.16) * 1.35).powi(2)).sqrt()).max(0.0);
            let m1 = m1 * m1;
            r += m1 * 0.06;
            g += m1 * 0.42;
            b += m1 * 0.62;

            let m2 = (1.0 - (((ux - 0.52) * 1.30).powi(2) + ((vy - 0.48) * 1.35).powi(2)).sqrt()).max(0.0);
            let m2 = m2 * m2;
            r += m2 * 0.24;
            g += m2 * 0.16;
            b += m2 * 0.58;

            let m3 = (1.0 - (((ux - 0.88) * 1.40).powi(2) + ((vy - 0.18) * 1.35).powi(2)).sqrt()).max(0.0);
            let m3 = m3 * m3;
            r += m3 * 0.52;
            g += m3 * 0.16;
            b += m3 * 0.62;

            let m4 = (1.0 - (((ux - 0.82) * 1.50).powi(2) + ((vy - 0.86) * 1.40).powi(2)).sqrt()).max(0.0);
            let m4 = m4 * m4;
            r += m4 * 0.08;
            g += m4 * 0.50;
            b += m4 * 0.68;

            let m5 = (1.0 - (((ux - 0.24) * 1.55).powi(2) + ((vy - 0.88) * 1.40).powi(2)).sqrt()).max(0.0);
            let m5 = m5 * m5;
            r += m5 * 0.42;
            g += m5 * 0.16;
            b += m5 * 0.52;

            // Smooth abstract 3D glass spheres
            for &(sx, sy, sr, c_rim, c_core) in &spheres {
                let dx = (x as f32 - sx) / sr;
                let dy = (y as f32 - sy) / sr;
                let d2 = dx * dx + dy * dy;
                if d2 < 1.0 {
                    let nz = (1.0 - d2).sqrt();
                    let fresnel = (1.0 - nz).powf(2.4);
                    // Directional light from top-left
                    let lx = -0.52f32;
                    let ly = -0.58f32;
                    let lz = 0.63f32;
                    let ndl = (dx * lx + dy * ly + nz * lz).max(0.0);
                    let spec = ndl.powf(18.0) * 0.72;
                    let soft_body = 0.22 + 0.34 * nz;
                    let alpha = (1.0 - (d2.sqrt() - 0.96).max(0.0) / 0.04).clamp(0.0, 1.0) * 0.68;

                    let s_r = c_core[0] * soft_body + c_rim[0] * fresnel * 0.9 + spec;
                    let s_g = c_core[1] * soft_body + c_rim[1] * fresnel * 0.9 + spec;
                    let s_b = c_core[2] * soft_body + c_rim[2] * fresnel * 0.9 + spec;

                    r = lerp(r, s_r, alpha);
                    g = lerp(g, s_g, alpha);
                    b = lerp(b, s_b, alpha);
                }
            }

            sharp[y * w + x] = [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)];
        }
    }

    // Fast separable 2-pass box blur (radius 18) for true frosted glass backdrop
    let radius: usize = 18;
    let mut tmp = vec![[0.0f32; 3]; w * h];
    let mut blur = vec![[0.0f32; 3]; w * h];

    // Horizontal pass
    for y in 0..h {
        let row = y * w;
        let mut sr = 0.0f32;
        let mut sg = 0.0f32;
        let mut sb = 0.0f32;
        let win = (radius * 2 + 1) as f32;
        for i in 0..=radius {
            let px = sharp[row + i.min(w - 1)];
            sr += px[0];
            sg += px[1];
            sb += px[2];
        }
        for _ in 0..radius {
            let px = sharp[row];
            sr += px[0];
            sg += px[1];
            sb += px[2];
        }
        for x in 0..w {
            tmp[row + x] = [sr / win, sg / win, sb / win];
            let add_x = (x + radius + 1).min(w - 1);
            let sub_x = x.saturating_sub(radius);
            let pa = sharp[row + add_x];
            let ps = sharp[row + sub_x];
            sr += pa[0] - ps[0];
            sg += pa[1] - ps[1];
            sb += pa[2] - ps[2];
        }
    }

    // Vertical pass
    for x in 0..w {
        let mut sr = 0.0f32;
        let mut sg = 0.0f32;
        let mut sb = 0.0f32;
        let win = (radius * 2 + 1) as f32;
        for i in 0..=radius {
            let px = tmp[i.min(h - 1) * w + x];
            sr += px[0];
            sg += px[1];
            sb += px[2];
        }
        for _ in 0..radius {
            let px = tmp[x];
            sr += px[0];
            sg += px[1];
            sb += px[2];
        }
        for y in 0..h {
            blur[y * w + x] = [sr / win, sg / win, sb / win];
            let add_y = (y + radius + 1).min(h - 1);
            let sub_y = y.saturating_sub(radius);
            let pa = tmp[add_y * w + x];
            let ps = tmp[sub_y * w + x];
            sr += pa[0] - ps[0];
            sg += pa[1] - ps[1];
            sb += pa[2] - ps[2];
        }
    }

    (sharp, blur)
}

fn draw_frosted_card(buf: &mut [u32], bg_blur: &[[f32; 3]], rect: RectF, radius: f32) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;

    let x0 = (rect.x - 18.0).floor().max(0.0) as i32;
    let x1 = (rect.x + rect.w + 18.0).ceil().min(WIN_W as f32 - 1.0) as i32;
    let y0 = (rect.y - 16.0).floor().max(0.0) as i32;
    let y1 = (rect.y + rect.h + 22.0).ceil().min(WIN_H as f32 - 1.0) as i32;

    for y in y0..=y1 {
        let py = y as f32 + 0.5;
        let vy = ((py - rect.y) / rect.h).clamp(0.0, 1.0);
        let row = (y * WIN_W) as usize;
        for x in x0..=x1 {
            let px = x as f32 + 0.5;
            let d = sd_rounded_rect(px, py, cx, cy, hw, hh, radius);

            // Soft diffused drop shadow behind floating card
            if d > -0.5 {
                let sd = sd_rounded_rect(px, py - 6.0, cx, cy, hw, hh, radius);
                if sd >= 0.0 && sd < 18.0 {
                    let sh = 1.0 - sd / 18.0;
                    blend_px(&mut buf[row + x as usize], 0.02, 0.02, 0.08, sh * sh * 0.44);
                }
            }

            if d < 0.8 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                // Sample blurred mesh gradient + glass spheres directly beneath the card
                let bpx = bg_blur[row + x as usize];
                // Frost tint + delicate inner brightness
                let edge_in = (-d).max(0.0);
                let inner_glow = (-edge_in * 0.14).exp() * 0.09;
                let top_spec = if vy < 0.25 { (1.0 - vy / 0.25).powi(2) * 0.08 } else { 0.0 };

                let r = lerp(bpx[0] * 0.72 + 0.06, 0.94, 0.08 + inner_glow + top_spec);
                let g = lerp(bpx[1] * 0.72 + 0.07, 0.96, 0.08 + inner_glow + top_spec);
                let b = lerp(bpx[2] * 0.76 + 0.10, 1.00, 0.08 + inner_glow + top_spec);

                blend_px(&mut buf[row + x as usize], r, g, b, 0.90 * cov);

                // Crisp 1px semi-transparent white border + brighter top specular edge
                let border = (1.0 - (d + 0.65).abs() / 0.65).clamp(0.0, 1.0);
                if border > 0.01 {
                    let spec_edge = 0.20 + 0.26 * (1.0 - vy);
                    blend_px(&mut buf[row + x as usize], 1.0, 1.0, 1.0, border * spec_edge * cov);
                }
            }
        }
    }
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

fn fill_rrect_grad(buf: &mut [u32], rect: RectF, radius: f32, c0: [f32; 3], c1: [f32; 3], alpha: f32) {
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
                let t = ((x as f32 - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                let col = lerp3(c0, c1, t);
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

// ============================================================ Layout geometry

fn close_btn_center() -> (f32, f32) {
    (WIN_W as f32 - 34.0, 34.0)
}

fn preset_rect(idx: usize) -> RectF {
    let bx = CARD_PRESETS.x + 14.0;
    let bw = CARD_PRESETS.w - 28.0;
    let gap = 6.0;
    let sw = (bw - gap * 2.0) / 3.0;
    RectF { x: bx + idx as f32 * (sw + gap), y: CARD_PRESETS.y + 34.0, w: sw, h: 28.0 }
}

fn toggle_row_y(idx: usize) -> f32 {
    CARD_BEHAVIOR.y + 32.0 + idx as f32 * 33.0
}

fn toggle_rect(idx: usize) -> RectF {
    RectF { x: CARD_BEHAVIOR.x + CARD_BEHAVIOR.w - 54.0, y: toggle_row_y(idx) + 5.0, w: 38.0, h: 20.0 }
}

fn toggle_hit_rect(idx: usize) -> RectF {
    RectF { x: CARD_BEHAVIOR.x + 10.0, y: toggle_row_y(idx), w: CARD_BEHAVIOR.w - 20.0, h: 31.0 }
}

fn palette_rect(idx: usize) -> RectF {
    let bx = CARD_PALETTE.x + 16.0;
    let bw = CARD_PALETTE.w - 32.0;
    let gap = 10.0;
    let w = (bw - gap * 4.0) / 5.0;
    RectF { x: bx + idx as f32 * (w + gap), y: CARD_PALETTE.y + 38.0, w, h: 26.0 }
}

fn slider_track_rect(idx: usize) -> RectF {
    RectF { x: CARD_PHYSICS.x + 124.0, y: SLIDERS[idx].y + 8.5, w: 162.0, h: 5.0 }
}

fn slider_hit_rect(idx: usize) -> RectF {
    RectF { x: CARD_PHYSICS.x + 116.0, y: SLIDERS[idx].y - 3.0, w: 178.0, h: 28.0 }
}

fn fps_rect(idx: usize) -> RectF {
    let bx = CARD_FPS.x + 92.0;
    let bw = CARD_FPS.w - 102.0;
    let gap = 6.0;
    let w = (bw - gap * 4.0) / 5.0;
    RectF { x: bx + idx as f32 * (w + gap), y: CARD_FPS.y + 6.0, w, h: 24.0 }
}

fn save_btn_rect() -> RectF {
    RectF { x: WIN_W as f32 - 154.0, y: 446.0, w: 130.0, h: 34.0 }
}
fn reset_btn_rect() -> RectF {
    RectF { x: WIN_W as f32 - 252.0, y: 446.0, w: 88.0, h: 34.0 }
}
fn file_btn_rect() -> RectF {
    RectF { x: WIN_W as f32 - 348.0, y: 446.0, w: 86.0, h: 34.0 }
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

// ============================================================ Render full dashboard

fn render(st: &mut GlassUi) {
    if st.bits.is_null() {
        return;
    }
    let total = (WIN_W * WIN_H) as usize;
    if st.buf.len() != total {
        st.buf = vec![0; total];
    }

    // Fill vibrant electric indigo / cyan / warm violet mesh gradient + 3D glass spheres
    for i in 0..total {
        st.buf[i] = pack_rgb(st.bg_sharp[i]);
    }

    // Outer subtle white specular window rim
    stroke_rrect(
        &mut st.buf,
        RectF { x: 0.5, y: 0.5, w: WIN_W as f32 - 1.0, h: WIN_H as f32 - 1.0 },
        8.0,
        1.0,
        [1.0, 1.0, 1.0],
        0.22,
    );

    // Header geometric snowflake emblem
    fill_circle(&mut st.buf, 39.0, 36.0, 15.0, [1.0, 1.0, 1.0], 0.14);
    stroke_rrect(&mut st.buf, RectF { x: 24.0, y: 21.0, w: 30.0, h: 30.0 }, 15.0, 1.0, [1.0, 1.0, 1.0], 0.32);
    for i in 0..3 {
        let a = i as f32 * std::f32::consts::PI / 3.0;
        let dx = a.cos() * 7.8;
        let dy = a.sin() * 7.8;
        draw_line_aa(&mut st.buf, 39.0 - dx, 36.0 - dy, 39.0 + dx, 36.0 + dy, 1.7, [1.0, 1.0, 1.0], 0.96);
    }

    // Version pill badge
    let badge = RectF { x: 162.0, y: 26.0, w: 48.0, h: 20.0 };
    fill_rrect(&mut st.buf, badge, 10.0, [1.0, 1.0, 1.0], 0.12);
    stroke_rrect(&mut st.buf, badge, 10.0, 1.0, [1.0, 1.0, 1.0], 0.28);

    // Close button (top-right)
    let (ccx, ccy) = close_btn_center();
    let close_hov = st.hover == Hit::Close;
    fill_circle(&mut st.buf, ccx, ccy, 14.0, if close_hov { [0.95, 0.30, 0.42] } else { [1.0, 1.0, 1.0] }, if close_hov { 0.85 } else { 0.13 });
    stroke_rrect(&mut st.buf, RectF { x: ccx - 14.0, y: ccy - 14.0, w: 28.0, h: 28.0 }, 14.0, 1.0, [1.0, 1.0, 1.0], 0.28);
    draw_line_aa(&mut st.buf, ccx - 4.2, ccy - 4.2, ccx + 4.2, ccy + 4.2, 1.6, [1.0, 1.0, 1.0], 0.95);
    draw_line_aa(&mut st.buf, ccx + 4.2, ccy - 4.2, ccx - 4.2, ccy + 4.2, 1.6, [1.0, 1.0, 1.0], 0.95);

    // Floating frosted glass cards with true blurred backdrop, inner glow, specular top edge & drop shadows
    for card in ALL_CARDS {
        draw_frosted_card(&mut st.buf, &st.bg_blur, card, 16.0);
    }

    // Presets segmented pills
    for i in 0..3 {
        let r = preset_rect(i);
        let active = st.active_preset == Some(i);
        let hov = st.hover == Hit::Preset(i);
        if active {
            fill_rrect_grad(&mut st.buf, r, 10.0, CYAN, VIOLET, 0.88);
            stroke_rrect(&mut st.buf, r, 10.0, 1.0, [1.0, 1.0, 1.0], 0.55);
        } else {
            fill_rrect(&mut st.buf, r, 10.0, [1.0, 1.0, 1.0], if hov { 0.16 } else { 0.08 });
            stroke_rrect(&mut st.buf, r, 10.0, 1.0, [1.0, 1.0, 1.0], 0.16);
        }
    }

    // Toggles inside behavior card
    for i in 0..4 {
        let tr = toggle_rect(i);
        let on = toggle_value(&st.cfg, i);
        if on {
            fill_rrect_grad(&mut st.buf, tr, 10.0, CYAN, INDIGO, 0.95);
            stroke_rrect(&mut st.buf, tr, 10.0, 1.0, [1.0, 1.0, 1.0], 0.45);
        } else {
            fill_rrect(&mut st.buf, tr, 10.0, [1.0, 1.0, 1.0], 0.10);
            stroke_rrect(&mut st.buf, tr, 10.0, 1.0, [1.0, 1.0, 1.0], 0.22);
        }
        let kx = if on { tr.x + tr.w - 10.0 } else { tr.x + 10.0 };
        let ky = tr.y + tr.h * 0.5;
        fill_circle(&mut st.buf, kx, ky + 1.0, 7.5, [0.0, 0.0, 0.1], 0.35);
        fill_circle(&mut st.buf, kx, ky, 7.2, [1.0, 1.0, 1.0], 0.98);
        // Subtle geometric dot icon next to each label
        let iy = toggle_row_y(i) + 15.0;
        fill_circle(&mut st.buf, CARD_BEHAVIOR.x + 22.0, iy, 3.0, if on { CYAN } else { [1.0, 1.0, 1.0] }, if on { 0.95 } else { 0.38 });
    }

    // Palette swatches
    for i in 0..PALETTES.len() {
        let r = palette_rect(i);
        let p = &PALETTES[i];
        let active = is_active_palette(&st.cfg, i);
        let hov = st.hover == Hit::Palette(i);
        fill_rrect_grad(&mut st.buf, r, 10.0, p.top, p.shadow, 0.98);
        if active {
            stroke_rrect(&mut st.buf, r, 10.0, 2.2, [1.0, 1.0, 1.0], 0.98);
        } else if hov {
            stroke_rrect(&mut st.buf, r, 10.0, 1.4, [1.0, 1.0, 1.0], 0.65);
        } else {
            stroke_rrect(&mut st.buf, r, 10.0, 1.0, [1.0, 1.0, 1.0], 0.30);
        }
    }

    // Sliders inside physics card
    for i in 0..SLIDERS.len() {
        let tr = slider_track_rect(i);
        let s = &SLIDERS[i];
        let norm = ((slider_value(&st.cfg, i) - s.min) / (s.max - s.min)).clamp(0.0, 1.0);
        let knob_x = tr.x + norm * tr.w;
        let knob_y = tr.y + tr.h * 0.5;
        let active = st.dragging_slider == Some(i) || st.hover == Hit::Slider(i);

        fill_rrect(&mut st.buf, tr, 2.5, [1.0, 1.0, 1.0], 0.16);
        if norm > 0.01 {
            let fill = RectF { x: tr.x, y: tr.y, w: (norm * tr.w).max(5.0), h: tr.h };
            fill_rrect_grad(&mut st.buf, fill, 2.5, CYAN, VIOLET, 0.96);
        }
        fill_circle(&mut st.buf, knob_x, knob_y + 1.5, if active { 9.0 } else { 7.8 }, [0.02, 0.02, 0.10], 0.42);
        fill_circle(&mut st.buf, knob_x, knob_y, if active { 7.8 } else { 6.8 }, [1.0, 1.0, 1.0], 1.0);
    }

    // FPS pills
    for i in 0..FPS_OPTIONS.len() {
        let r = fps_rect(i);
        let active = st.cfg.fps == FPS_OPTIONS[i];
        let hov = st.hover == Hit::Fps(i);
        if active {
            fill_rrect_grad(&mut st.buf, r, 9.0, CYAN, INDIGO, 0.92);
            stroke_rrect(&mut st.buf, r, 9.0, 1.0, [1.0, 1.0, 1.0], 0.50);
        } else {
            fill_rrect(&mut st.buf, r, 9.0, [1.0, 1.0, 1.0], if hov { 0.16 } else { 0.08 });
            stroke_rrect(&mut st.buf, r, 9.0, 1.0, [1.0, 1.0, 1.0], 0.16);
        }
    }

    // Status indicator dot
    fill_circle(&mut st.buf, 34.0, 463.0, 4.0, CYAN, 0.95);

    // Action buttons
    let sb = save_btn_rect();
    fill_rrect_grad(&mut st.buf, sb, 12.0, CYAN, VIOLET, if st.hover == Hit::Save { 1.0 } else { 0.88 });
    stroke_rrect(&mut st.buf, sb, 12.0, 1.0, [1.0, 1.0, 1.0], 0.55);

    let rb = reset_btn_rect();
    fill_rrect(&mut st.buf, rb, 12.0, [1.0, 1.0, 1.0], if st.hover == Hit::Reset { 0.20 } else { 0.11 });
    stroke_rrect(&mut st.buf, rb, 12.0, 1.0, [1.0, 1.0, 1.0], 0.25);

    let fb = file_btn_rect();
    fill_rrect(&mut st.buf, fb, 12.0, [1.0, 1.0, 1.0], if st.hover == Hit::OpenFile { 0.20 } else { 0.11 });
    stroke_rrect(&mut st.buf, fb, 12.0, 1.0, [1.0, 1.0, 1.0], 0.25);

    // Crisp anti-aliased text pass
    let f_title = st.font_title;
    let f_sec = st.font_sec;
    let f_reg = st.font_reg;
    let f_semi = st.font_semi;
    let f_small = st.font_small;

    draw_text(st, "Winsnowfall", RectF { x: 64.0, y: 20.0, w: 120.0, h: 30.0 }, f_title, TEXT_PRI, 0.98, win32::DT_LEFT);
    draw_text(st, "v0.3.5", badge, f_small, TEXT_VAL, 0.95, win32::DT_CENTER);

    draw_text(st, "ПРЕСЕТЫ", RectF { x: CARD_PRESETS.x + 16.0, y: CARD_PRESETS.y + 11.0, w: 140.0, h: 16.0 }, f_sec, TEXT_SEC, 0.90, win32::DT_LEFT);
    for (i, name) in ["Лёгкий", "Средний", "Метель"].iter().enumerate() {
        let r = preset_rect(i);
        let active = st.active_preset == Some(i);
        draw_text(st, name, r, if active { f_semi } else { f_reg }, TEXT_PRI, if active { 1.0 } else { 0.80 }, win32::DT_CENTER);
    }

    draw_text(st, "ПОВЕДЕНИЕ", RectF { x: CARD_BEHAVIOR.x + 16.0, y: CARD_BEHAVIOR.y + 11.0, w: 160.0, h: 16.0 }, f_sec, TEXT_SEC, 0.90, win32::DT_LEFT);
    for (i, label) in TOGGLE_LABELS.iter().enumerate() {
        draw_text(st, label, RectF { x: CARD_BEHAVIOR.x + 34.0, y: toggle_row_y(i) + 3.0, w: 195.0, h: 24.0 }, f_reg, TEXT_PRI, 0.94, win32::DT_LEFT);
    }

    draw_text(st, "ПАЛИТРА СНЕГА", RectF { x: CARD_PALETTE.x + 16.0, y: CARD_PALETTE.y + 11.0, w: 180.0, h: 16.0 }, f_sec, TEXT_SEC, 0.90, win32::DT_LEFT);

    draw_text(st, "ЧАСТИЦЫ И ФИЗИКА", RectF { x: CARD_PHYSICS.x + 16.0, y: CARD_PHYSICS.y + 11.0, w: 220.0, h: 16.0 }, f_sec, TEXT_SEC, 0.90, win32::DT_LEFT);
    for (i, s) in SLIDERS.iter().enumerate() {
        draw_text(st, s.label, RectF { x: CARD_PHYSICS.x + 16.0, y: s.y, w: 106.0, h: 22.0 }, f_reg, TEXT_PRI, 0.92, win32::DT_LEFT);
        let val_str = slider_label(&st.cfg, i);
        draw_text(st, &val_str, RectF { x: CARD_PHYSICS.x + 294.0, y: s.y, w: 54.0, h: 22.0 }, f_semi, TEXT_VAL, 0.96, win32::DT_RIGHT);
    }

    draw_text(st, "FPS", RectF { x: CARD_FPS.x + 16.0, y: CARD_FPS.y + 7.0, w: 68.0, h: 22.0 }, f_sec, TEXT_SEC, 0.92, win32::DT_LEFT);
    for (i, f) in FPS_OPTIONS.iter().enumerate() {
        let r = fps_rect(i);
        let active = st.cfg.fps == *f;
        draw_text(st, &format!("{}", f), r, if active { f_semi } else { f_small }, TEXT_PRI, if active { 1.0 } else { 0.78 }, win32::DT_CENTER);
    }

    let status_copy = st.status.clone();
    draw_text(st, &status_copy, RectF { x: 46.0, y: 452.0, w: 290.0, h: 22.0 }, f_small, TEXT_SEC, 0.92, win32::DT_LEFT);

    draw_text(st, "Сохранить", sb, f_semi, [1.0, 1.0, 1.0], 1.0, win32::DT_CENTER);
    draw_text(st, "Сбросить", rb, f_reg, TEXT_PRI, 0.94, win32::DT_CENTER);
    draw_text(st, "Конфиг", fb, f_reg, TEXT_PRI, 0.94, win32::DT_CENTER);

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
                match hit_test(mx, my) {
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
                        st.status = format!("Частота: {} FPS", FPS_OPTIONS[i]);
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
                            Ok(_) => st.status = "Сохранено в winsnowfall.conf".to_string(),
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
            let (sharp, blur) = build_backgrounds();
            st.bg_sharp = sharp;
            st.bg_blur = blur;

            let cls = win32::wide("WinsnowfallGlassDashboard");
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
            }

            let (dc, dib, old, bits) = create_dib(WIN_W, WIN_H);
            st.mem_dc = dc; st.dib = dib; st.old_obj = old; st.bits = bits;

            let (tdc, tdib, told, tbits) = create_dib(WIN_W, WIN_H);
            st.txt_dc = tdc; st.txt_dib = tdib; st.txt_old = told; st.txt_bits = tbits;

            let face = win32::wide("Segoe UI");
            unsafe {
                st.font_title = win32::CreateFontW(-19, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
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
