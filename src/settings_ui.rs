use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::{format_hex, Config};
use crate::win32;

// Full layered window includes room around the 720x476 glass panel so 3D liquid-chrome
// torus rings and spheres partially protrude beyond the panel edges.
const WIN_W: i32 = 820;
const WIN_H: i32 = 560;
const PANEL_X: f32 = 50.0;
const PANEL_Y: f32 = 42.0;
const PANEL_W: f32 = 720.0;
const PANEL_H: f32 = 476.0;
const PANEL_R: f32 = 20.0;
const HEADER_H: f32 = 44.0;

// Design tokens (exported in README / final CSS vars)
const BG_DARK_TOP: [f32; 3] = [0.067, 0.067, 0.067];    // #111111
const BG_DARK_BOT: [f32; 3] = [0.086, 0.086, 0.086];    // #161616
const GLASS_TINT: [f32; 3] = [0.094, 0.094, 0.102];     // rgb(24, 24, 26)
const GLASS_ALPHA: f32 = 0.58;                          // rgba(24, 24, 26, 0.58)
const GRAIN_OPACITY: f32 = 0.055;                       // 0.04..0.07 matte SVG noise
const SATURATE: f32 = 1.15;                             // saturate(115%)

// Liquid chrome metallic reflections
const CHROME_CHAMPAGNE: [f32; 3] = [0.847, 0.824, 0.745]; // #d8d2be
const CHROME_TAUPE: [f32; 3] = [0.561, 0.549, 0.510];     // #8f8c82
const CHROME_STEEL: [f32; 3] = [0.494, 0.522, 0.549];     // #7e858c

// Strictly monochrome UI typography & accents
const TEXT_MUTED: [f32; 3] = [0.557, 0.557, 0.576];     // #8e8e93
const TEXT_BRIGHT: [f32; 3] = [0.949, 0.949, 0.949];    // #f2f2f2
const TEXT_ON_LIGHT: [f32; 3] = [0.086, 0.086, 0.094];  // #161618

// macOS glossy window controls
const DOT_RED: [f32; 3] = [1.0, 0.373, 0.337];          // #ff5f56
const DOT_YELLOW: [f32; 3] = [1.0, 0.741, 0.180];       // #ffbd2e
const DOT_GREEN: [f32; 3] = [0.153, 0.788, 0.247];      // #27c93f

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Snow = 0,
    Physics = 1,
    Look = 2,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    None,
    Close,
    Minimize,
    Zoom,
    Tab(usize),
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
    idx: usize,
    label: &'static str,
    y: f32,
    min: f32,
    max: f32,
}

const SNOW_SLIDERS: [SliderDef; 3] = [
    SliderDef { idx: 0, label: "Плотность", y: 178.0, min: 0.0, max: 1000.0 },
    SliderDef { idx: 1, label: "Макс. частиц", y: 224.0, min: 200.0, max: 20000.0 },
    SliderDef { idx: 2, label: "Размер частиц", y: 270.0, min: 0.3, max: 2.5 },
];

const PHYSICS_SLIDERS: [SliderDef; 4] = [
    SliderDef { idx: 3, label: "Высота сугробов", y: 178.0, min: 4.0, max: 80.0 },
    SliderDef { idx: 4, label: "Ветер", y: 224.0, min: -150.0, max: 150.0 },
    SliderDef { idx: 5, label: "Порывы ветра", y: 270.0, min: 0.0, max: 150.0 },
    SliderDef { idx: 6, label: "Позёмка", y: 316.0, min: 0.0, max: 2.5 },
];

const LOOK_SLIDERS: [SliderDef; 1] = [
    SliderDef { idx: 7, label: "Оттенок света", y: 178.0, min: -1.0, max: 1.0 },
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
    font_display: win32::HGDIOBJ,
    font_display_sub: win32::HGDIOBJ,
    font_header: win32::HGDIOBJ,
    font_nav: win32::HGDIOBJ,
    font_reg: win32::HGDIOBJ,
    font_semi: win32::HGDIOBJ,
    font_badge: win32::HGDIOBJ,

    // Pre-rendered scene:
    // chrome_outside: premultiplied RGBA of protruding 3D liquid-chrome rings/spheres outside panel
    // panel_blurred_rgb: heavily blurred & 115%-saturated chrome over #111111-#161616 inside panel
    // grain: fine matte noise values [-0.5..0.5]
    chrome_outside: Vec<[f32; 4]>,
    panel_blurred_rgb: Vec<[f32; 3]>,
    grain: Vec<f32>,
    buf: Vec<u32>,

    cfg: Config,
    cfg_path: PathBuf,
    visible: bool,
    tab: Tab,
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
            font_display: std::ptr::null_mut(),
            font_display_sub: std::ptr::null_mut(),
            font_header: std::ptr::null_mut(),
            font_nav: std::ptr::null_mut(),
            font_reg: std::ptr::null_mut(),
            font_semi: std::ptr::null_mut(),
            font_badge: std::ptr::null_mut(),
            chrome_outside: Vec::new(),
            panel_blurred_rgb: Vec::new(),
            grain: Vec::new(),
            buf: Vec::new(),
            cfg: Config::default(),
            cfg_path: PathBuf::new(),
            visible: false,
            tab: Tab::Snow,
            status: "LIVE".to_string(),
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
    static UI: RefCell<GlassUi> = RefCell::new(GlassUi::default());
}

// ============================================================ Vector & Math helpers

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn v_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn v_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn v_mul(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn v_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn v_len(a: [f32; 3]) -> f32 {
    v_dot(a, a).sqrt()
}

#[inline]
fn v_norm(a: [f32; 3]) -> [f32; 3] {
    let l = v_len(a).max(1e-6);
    [a[0] / l, a[1] / l, a[2] / l]
}

#[inline]
fn v_reflect(d: [f32; 3], n: [f32; 3]) -> [f32; 3] {
    v_sub(d, v_mul(n, 2.0 * v_dot(d, n)))
}

#[inline]
fn rot_x(p: [f32; 3], c: f32, s: f32) -> [f32; 3] {
    [p[0], c * p[1] - s * p[2], s * p[1] + c * p[2]]
}

#[inline]
fn rot_y(p: [f32; 3], c: f32, s: f32) -> [f32; 3] {
    [c * p[0] + s * p[2], p[1], -s * p[0] + c * p[2]]
}

#[inline]
fn rot_z(p: [f32; 3], c: f32, s: f32) -> [f32; 3] {
    [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]]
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
fn blend_premul(dst: &mut u32, r: f32, g: f32, b: f32, a: f32) {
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

#[inline]
fn saturate_rgb(c: [f32; 3], sat: f32) -> [f32; 3] {
    let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    [
        (luma + (c[0] - luma) * sat).clamp(0.0, 1.0),
        (luma + (c[1] - luma) * sat).clamp(0.0, 1.0),
        (luma + (c[2] - luma) * sat).clamp(0.0, 1.0),
    ]
}

// ============================================================ Liquid Chrome 3D Scene (SDF Raymarch)

#[inline]
fn sd_torus(p: [f32; 3], major_r: f32, minor_r: f32) -> f32 {
    let qx = (p[0] * p[0] + p[2] * p[2]).sqrt() - major_r;
    (qx * qx + p[1] * p[1]).sqrt() - minor_r
}

#[inline]
fn scene_sdf(p: [f32; 3]) -> f32 {
    // 1. Large liquid-chrome torus protruding past bottom-right corner
    let mut q1 = v_sub(p, [1.55, 1.05, 0.0]);
    q1 = rot_z(q1, 0.88, -0.47);
    q1 = rot_x(q1, 0.52, 0.85);
    let d1 = sd_torus(q1, 1.18, 0.29);

    // 2. Second chrome torus peeking past top-left / left edge
    let mut q2 = v_sub(p, [-2.15, -0.15, -0.25]);
    q2 = rot_y(q2, 0.72, 0.69);
    q2 = rot_x(q2, 0.60, 0.80);
    let d2 = sd_torus(q2, 0.92, 0.21);

    // 3. Large chrome sphere behind top-right protruding out
    let d3 = v_len(v_sub(p, [2.20, -0.78, -0.10])) - 0.62;

    // 4. Small crisp liquid-chrome sphere hovering off right edge
    let d4 = v_len(v_sub(p, [2.62, 0.16, 0.40])) - 0.22;

    // 5. Chrome sphere partially protruding above top-right header
    let d5 = v_len(v_sub(p, [1.28, -1.62, -0.35])) - 0.42;

    d1.min(d2).min(d3).min(d4).min(d5)
}

#[inline]
fn calc_normal(p: [f32; 3]) -> [f32; 3] {
    const E: f32 = 0.0025;
    let dx = scene_sdf([p[0] + E, p[1], p[2]]) - scene_sdf([p[0] - E, p[1], p[2]]);
    let dy = scene_sdf([p[0], p[1] + E, p[2]]) - scene_sdf([p[0], p[1] - E, p[2]]);
    let dz = scene_sdf([p[0], p[1], p[2] + E]) - scene_sdf([p[0], p[1], p[2] - E]);
    v_norm([dx, dy, dz])
}

// Studio environment map for liquid chrome:
// warm champagne-silver (#d8d2be, #8f8c82) + cool steel (#7e858c) + matte dark ribs
fn sample_chrome_env(r: [f32; 3], ndv: f32) -> [f32; 3] {
    let mut col = [0.075, 0.075, 0.078];

    // Warm champagne overhead softbox band
    let l1 = v_dot(r, v_norm([-0.45, -0.72, 0.53])).max(0.0);
    let band1 = l1.powf(4.0) * 0.78 + l1.powf(28.0) * 0.65;
    col = v_add(col, v_mul(CHROME_CHAMPAGNE, band1));

    // Warm taupe-silver mid-right reflection
    let l2 = v_dot(r, v_norm([0.78, -0.18, 0.60])).max(0.0);
    let band2 = l2.powf(3.0) * 0.68 + l2.powf(20.0) * 0.38;
    col = v_add(col, v_mul(CHROME_TAUPE, band2));

    // Cool steel lower/side bounce reflection
    let l3 = v_dot(r, v_norm([-0.68, 0.58, 0.44])).max(0.0);
    let band3 = l3.powf(2.6) * 0.72 + l3.powf(16.0) * 0.25;
    col = v_add(col, v_mul(CHROME_STEEL, band3));

    // Dark studio horizon stripe for crisp metallic liquid contrast
    let stripe = (1.0 - (r[1] * 3.4 - 0.35).abs()).clamp(0.0, 1.0);
    col = v_mul(col, 1.0 - stripe * 0.52);

    // Subtle specular rim reflection (Fresnel)
    let fresnel = (1.0 - ndv).clamp(0.0, 1.0).powf(3.0);
    col = v_add(col, v_mul(CHROME_CHAMPAGNE, fresnel * 0.26));

    // Sharp studio highlight strip
    let hi = v_dot(r, v_norm([0.12, -0.88, 0.46])).max(0.0).powf(48.0);
    col = v_add(col, [hi * 0.85, hi * 0.82, hi * 0.74]);

    [col[0].clamp(0.0, 1.0), col[1].clamp(0.0, 1.0), col[2].clamp(0.0, 1.0)]
}

fn build_scene() -> (Vec<[f32; 4]>, Vec<[f32; 3]>, Vec<f32>) {
    let w = WIN_W as usize;
    let h = WIN_H as usize;
    let mut chrome_outside = vec![[0.0f32; 4]; w * h];
    let mut scene_rgb = vec![[0.0f32; 3]; w * h];
    let mut grain = vec![0.0f32; w * h];

    let aspect = WIN_W as f32 / WIN_H as f32;
    let ro = [0.0f32, 0.0f32, 4.4f32];

    for y in 0..h {
        let vy = y as f32 / h as f32;
        let ny = (vy * 2.0 - 1.0) * 1.95;
        let hy = (y as u32).wrapping_mul(668265263);
        for x in 0..w {
            let ux = x as f32 / w as f32;
            let nx = (ux * 2.0 - 1.0) * 1.95 * aspect;

            // Fine matte frosted noise grain
            let mut hv = (x as u32).wrapping_mul(374761393).wrapping_add(hy);
            hv = (hv ^ (hv >> 13)).wrapping_mul(1274126177);
            grain[y * w + x] = ((hv ^ (hv >> 16)) & 0xFF) as f32 * (1.0 / 255.0) - 0.5;

            // Base matte-black studio gradient (#111111 -> #161616)
            let bg = [
                lerp(BG_DARK_TOP[0], BG_DARK_BOT[0], vy),
                lerp(BG_DARK_TOP[1], BG_DARK_BOT[1], vy),
                lerp(BG_DARK_TOP[2], BG_DARK_BOT[2], vy),
            ];

            // Orthographic-feel low-FOV raymarch into liquid chrome scene
            let rd = v_norm([nx * 0.28, ny * 0.28, -1.0]);
            let ro_px = [ro[0] + nx * 0.65, ro[1] + ny * 0.65, ro[2]];

            let mut t = 0.0f32;
            let mut hit = false;
            let mut min_d = 100.0f32;
            for _ in 0..38 {
                let p = v_add(ro_px, v_mul(rd, t));
                let d = scene_sdf(p);
                if d < min_d {
                    min_d = d;
                }
                if d < 0.004 {
                    hit = true;
                    break;
                }
                t += d;
                if t > 8.5 {
                    break;
                }
            }

            if hit {
                let p = v_add(ro_px, v_mul(rd, t));
                let n = calc_normal(p);
                let refl = v_reflect(rd, n);
                let ndv = v_dot(n, v_mul(rd, -1.0)).max(0.0);
                let col = sample_chrome_env(refl, ndv);
                scene_rgb[y * w + x] = col;
                chrome_outside[y * w + x] = [col[0], col[1], col[2], 1.0];
            } else {
                // Soft anti-aliased silhouette edge for protruding objects
                let edge_cov = if min_d < 0.028 {
                    (1.0 - min_d / 0.028).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                scene_rgb[y * w + x] = bg;
                if edge_cov > 0.01 {
                    let p = v_add(ro_px, v_mul(rd, 4.4));
                    let n = calc_normal(p);
                    let col = sample_chrome_env(v_reflect(rd, n), 0.3);
                    chrome_outside[y * w + x] = [col[0], col[1], col[2], edge_cov * 0.8];
                }
            }
        }
    }

    // Two-pass separable box blur (radius 15 repeated twice => silky Gaussian ~28px blur!)
    let mut blur = scene_rgb;
    let mut tmp = vec![[0.0f32; 3]; w * h];
    let radius: usize = 15;
    let win = (radius * 2 + 1) as f32;

    for _ in 0..2 {
        for y in 0..h {
            let row = y * w;
            let (mut sr, mut sg, mut sb) = (0.0f32, 0.0f32, 0.0f32);
            for i in 0..=radius {
                let px = blur[row + i.min(w - 1)];
                sr += px[0]; sg += px[1]; sb += px[2];
            }
            for _ in 0..radius {
                let px = blur[row];
                sr += px[0]; sg += px[1]; sb += px[2];
            }
            for x in 0..w {
                tmp[row + x] = [sr / win, sg / win, sb / win];
                let pa = blur[row + (x + radius + 1).min(w - 1)];
                let ps = blur[row + x.saturating_sub(radius)];
                sr += pa[0] - ps[0]; sg += pa[1] - ps[1]; sb += pa[2] - ps[2];
            }
        }
        for x in 0..w {
            let (mut sr, mut sg, mut sb) = (0.0f32, 0.0f32, 0.0f32);
            for i in 0..=radius {
                let px = tmp[i.min(h - 1) * w + x];
                sr += px[0]; sg += px[1]; sb += px[2];
            }
            for _ in 0..radius {
                let px = tmp[x];
                sr += px[0]; sg += px[1]; sb += px[2];
            }
            for y in 0..h {
                blur[y * w + x] = saturate_rgb([sr / win, sg / win, sb / win], SATURATE);
                let pa = tmp[(y + radius + 1).min(h - 1) * w + x];
                let ps = tmp[y.saturating_sub(radius) * w + x];
                sr += pa[0] - ps[0]; sg += pa[1] - ps[1]; sb += pa[2] - ps[2];
            }
        }
    }

    (chrome_outside, blur, grain)
}

// ============================================================ Drawing primitives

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
                blend_premul(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * (0.5 - d).clamp(0.0, 1.0));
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
                blend_premul(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * (0.5 - d).clamp(0.0, 1.0));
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
                blend_premul(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * (0.5 - d).clamp(0.0, 1.0));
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
        blend_premul(&mut buf[row + x as usize], col[0], col[1], col[2], alpha);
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
                blend_premul(&mut buf[row + x as usize], col[0], col[1], col[2], alpha * (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }
}

// ============================================================ Layout geometry

fn traffic_center(idx: usize) -> (f32, f32) {
    (PANEL_X + 24.0 + idx as f32 * 21.0, PANEL_Y + HEADER_H * 0.5)
}

fn tab_rect(idx: usize) -> RectF {
    let labels_x = [PANEL_X + 430.0, PANEL_X + 516.0, PANEL_X + 608.0];
    let widths = [74.0, 80.0, 72.0];
    RectF { x: labels_x[idx], y: PANEL_Y + HEADER_H + 28.0, w: widths[idx], h: 26.0 }
}

fn preset_rect(idx: usize) -> RectF {
    let xs = [PANEL_X + 42.0, PANEL_X + 124.0, PANEL_X + 214.0];
    let ws = [74.0, 82.0, 74.0];
    RectF { x: xs[idx], y: PANEL_Y + 332.0, w: ws[idx], h: 26.0 }
}

fn active_sliders(tab: Tab) -> &'static [SliderDef] {
    match tab {
        Tab::Snow => &SNOW_SLIDERS,
        Tab::Physics => &PHYSICS_SLIDERS,
        Tab::Look => &LOOK_SLIDERS,
    }
}

fn slider_track_rect(def: &SliderDef) -> RectF {
    RectF { x: PANEL_X + 360.0, y: PANEL_Y + def.y + 10.0, w: 256.0, h: 2.0 }
}

fn slider_hit_rect(def: &SliderDef) -> RectF {
    RectF { x: PANEL_X + 350.0, y: PANEL_Y + def.y - 2.0, w: 276.0, h: 26.0 }
}

fn fps_rect(idx: usize) -> RectF {
    let bx = PANEL_X + 360.0;
    let gap = 8.0;
    let w = (316.0 - gap * 4.0) / 5.0;
    RectF { x: bx + idx as f32 * (w + gap), y: PANEL_Y + 318.0, w, h: 26.0 }
}

fn toggle_row(local_idx: usize) -> RectF {
    RectF { x: PANEL_X + 360.0, y: PANEL_Y + 360.0 + local_idx as f32 * 34.0, w: 316.0, h: 26.0 }
}

fn toggle_switch_rect(local_idx: usize) -> RectF {
    let row = toggle_row(local_idx);
    RectF { x: row.x + row.w - 36.0, y: row.y + 4.0, w: 36.0, h: 18.0 }
}

fn palette_rect(idx: usize) -> RectF {
    let bx = PANEL_X + 360.0;
    let gap = 10.0;
    let w = (316.0 - gap * 4.0) / 5.0;
    RectF { x: bx + idx as f32 * (w + gap), y: PANEL_Y + 232.0, w, h: 30.0 }
}

fn save_btn_rect() -> RectF {
    RectF { x: PANEL_X + PANEL_W - 142.0, y: PANEL_Y + PANEL_H - 50.0, w: 102.0, h: 28.0 }
}
fn reset_btn_rect() -> RectF {
    RectF { x: PANEL_X + PANEL_W - 220.0, y: PANEL_Y + PANEL_H - 50.0, w: 68.0, h: 28.0 }
}
fn file_btn_rect() -> RectF {
    RectF { x: PANEL_X + PANEL_W - 294.0, y: PANEL_Y + PANEL_H - 50.0, w: 64.0, h: 28.0 }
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
    let all = [
        (0.0, 1000.0), (200.0, 20000.0), (0.3, 2.5), (4.0, 80.0),
        (-150.0, 150.0), (0.0, 150.0), (0.0, 2.5), (-1.0, 1.0),
    ];
    let (min, max) = all[idx];
    let v = min + norm.clamp(0.0, 1.0) * (max - min);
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

fn tab_toggles(tab: Tab) -> [(usize, &'static str); 2] {
    match tab {
        Tab::Snow => [(0, "Снег внутри окон"), (1, "На нижней панели задач")],
        Tab::Physics => [(2, "Сосульки на краях окон"), (3, "Реакция на курсор")],
        Tab::Look => [(0, "Снег внутри окон"), (2, "Сосульки на краях окон")],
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

fn hit_test(tab: Tab, mx: f32, my: f32) -> Hit {
    let dots = [Hit::Close, Hit::Minimize, Hit::Zoom];
    for (i, &h) in dots.iter().enumerate() {
        let (cx, cy) = traffic_center(i);
        let dx = mx - cx;
        let dy = my - cy;
        if dx * dx + dy * dy <= 9.0 * 9.0 {
            return h;
        }
    }
    for i in 0..3 {
        if tab_rect(i).contains(mx, my) {
            return Hit::Tab(i);
        }
        if preset_rect(i).contains(mx, my) {
            return Hit::Preset(i);
        }
    }
    for def in active_sliders(tab) {
        if slider_hit_rect(def).contains(mx, my) {
            return Hit::Slider(def.idx);
        }
    }
    if tab == Tab::Snow {
        for i in 0..FPS_OPTIONS.len() {
            if fps_rect(i).contains(mx, my) {
                return Hit::Fps(i);
            }
        }
    }
    if tab == Tab::Look {
        for i in 0..PALETTES.len() {
            if palette_rect(i).contains(mx, my) {
                return Hit::Palette(i);
            }
        }
    }
    if tab != Tab::Look {
        let ts = tab_toggles(tab);
        for (li, &(tidx, _)) in ts.iter().enumerate() {
            if toggle_row(li).contains(mx, my) {
                return Hit::Toggle(tidx);
            }
        }
    }
    if save_btn_rect().contains(mx, my) { return Hit::Save; }
    if reset_btn_rect().contains(mx, my) { return Hit::Reset; }
    if file_btn_rect().contains(mx, my) { return Hit::OpenFile; }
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
                blend_premul(&mut st.buf[drow + dx as usize], col[0], col[1], col[2], lum * alpha);
            }
        }
    }
}

fn draw_badge(st: &mut GlassUi, text: &str, x: f32, y: f32, w: f32) {
    let r = RectF { x, y, w, h: 20.0 };
    stroke_rrect(&mut st.buf, r, 4.0, 1.0, [1.0, 1.0, 1.0], 0.45);
    let f = st.font_badge;
    draw_text(st, text, r, f, TEXT_BRIGHT, 0.92, win32::DT_CENTER);
}

// ============================================================ Full Smoked Glass Render

fn render(st: &mut GlassUi) {
    if st.bits.is_null() { return; }
    let total = (WIN_W * WIN_H) as usize;
    if st.buf.len() != total {
        st.buf = vec![0; total];
    } else {
        st.buf.fill(0);
    }

    let cx = PANEL_X + PANEL_W * 0.5;
    let cy = PANEL_Y + PANEL_H * 0.5;
    let hw = PANEL_W * 0.5;
    let hh = PANEL_H * 0.5;

    // Pass 1: Protruding 3D liquid-chrome rings/spheres outside panel + diffused shadow + smoked glass panel
    for y in 0..WIN_H {
        let py = y as f32 + 0.5;
        let row = (y * WIN_W) as usize;
        let vy_panel = ((py - PANEL_Y) / PANEL_H).clamp(0.0, 1.0);
        for x in 0..WIN_W {
            let px = x as f32 + 0.5;
            let idx = row + x as usize;
            let d = sd_rounded_rect(px, py, cx, cy, hw, hh, PANEL_R);

            // Protruding liquid chrome behind/outside panel edges
            let chr = st.chrome_outside[idx];
            if chr[3] > 0.005 {
                blend_premul(&mut st.buf[idx], chr[0], chr[1], chr[2], chr[3]);
            }

            // Soft diffused outer shadow under glass window
            if d > -0.5 {
                let sd = sd_rounded_rect(px, py - 8.0, cx, cy, hw, hh, PANEL_R);
                if sd >= 0.0 && sd < 28.0 {
                    let sh = 1.0 - sd / 28.0;
                    blend_premul(&mut st.buf[idx], 0.02, 0.02, 0.02, sh * sh * 0.52);
                }
            }

            // Main rounded smoked-graphite glass panel (border-radius: 20px)
            if d < 0.8 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                // Blurred chrome + #111111-#161616 backdrop (already saturate 115%)
                let bp = st.panel_blurred_rgb[idx];
                // Smoked graphite overlay rgba(24, 24, 26, 0.58)
                let mut r = lerp(bp[0], GLASS_TINT[0], GLASS_ALPHA);
                let mut g = lerp(bp[1], GLASS_TINT[1], GLASS_ALPHA);
                let mut b = lerp(bp[2], GLASS_TINT[2], GLASS_ALPHA);

                // Subtle top specular highlight on glass surface
                let spec = if vy_panel < 0.16 {
                    let t = 1.0 - vy_panel / 0.16;
                    t * t * 0.045
                } else {
                    0.0
                };
                // Fine matte frosted noise grain (opacity ~0.055)
                let gn = st.grain[idx] * GRAIN_OPACITY;
                r = (r + spec + gn).clamp(0.0, 1.0);
                g = (g + spec + gn).clamp(0.0, 1.0);
                b = (b + spec + gn).clamp(0.0, 1.0);

                // Panel opacity slightly translucent so real desktop subtly breathes through edges
                blend_premul(&mut st.buf[idx], r, g, b, 0.94 * cov);

                // Crisp 1px outer rim rgba(255, 255, 255, 0.24) + brighter top edge specular
                let rim = (1.0 - (d + 0.65).abs() / 0.65).clamp(0.0, 1.0);
                if rim > 0.01 {
                    let top_boost = if vy_panel < 0.08 { 0.18 * (1.0 - vy_panel / 0.08) } else { 0.0 };
                    blend_premul(&mut st.buf[idx], 1.0, 1.0, 1.0, rim * (0.24 + top_boost) * cov);
                }
            }
        }
    }

    // Header separator line: 1px rgba(255, 255, 255, 0.14)
    draw_hline(&mut st.buf, PANEL_X + 1.0, PANEL_X + PANEL_W - 1.0, PANEL_Y + HEADER_H, [1.0, 1.0, 1.0], 0.14);

    // Three glossy macOS traffic lights (#ff5f56, #ffbd2e, #27c93f)
    let dot_cols = [DOT_RED, DOT_YELLOW, DOT_GREEN];
    let dot_hits = [Hit::Close, Hit::Minimize, Hit::Zoom];
    for i in 0..3 {
        let (dx, dy) = traffic_center(i);
        fill_circle(&mut st.buf, dx, dy, 6.2, dot_cols[i], 0.98);
        // Glossy top specular dot
        fill_circle(&mut st.buf, dx - 1.6, dy - 1.8, 2.2, [1.0, 1.0, 1.0], 0.36);
        if st.hover == dot_hits[i] && i == 0 {
            draw_line_aa(&mut st.buf, dx - 2.4, dy - 2.4, dx + 2.4, dy + 2.4, 1.2, [0.32, 0.04, 0.04], 0.9);
            draw_line_aa(&mut st.buf, dx + 2.4, dy - 2.4, dx - 2.4, dy + 2.4, 1.2, [0.32, 0.04, 0.04], 0.9);
        }
    }

    // Top-right monochrome navigation tabs
    for i in 0..3 {
        let r = tab_rect(i);
        let active = st.tab as usize == i;
        if active {
            draw_hline(&mut st.buf, r.x + 12.0, r.x + r.w - 12.0, r.y + r.h - 1.0, TEXT_BRIGHT, 0.65);
        }
    }

    // Outlined 4px-radius badges (RUST, v0.3.6, live FPS)
    draw_badge(st, "RUST", PANEL_X + 42.0, PANEL_Y + 286.0, 44.0);
    draw_badge(st, "v0.3.6", PANEL_X + 94.0, PANEL_Y + 286.0, 50.0);
    let fps_badge = format!("{} FPS", st.cfg.fps);
    draw_badge(st, &fps_badge, PANEL_X + 152.0, PANEL_Y + 286.0, 58.0);

    // Preset pills (strictly monochrome)
    for i in 0..3 {
        let r = preset_rect(i);
        let active = st.active_preset == Some(i);
        let hov = st.hover == Hit::Preset(i);
        if active {
            stroke_rrect(&mut st.buf, r, 4.0, 1.0, [1.0, 1.0, 1.0], 0.45);
            fill_rrect(&mut st.buf, r, 4.0, [1.0, 1.0, 1.0], 0.10);
        } else if hov {
            stroke_rrect(&mut st.buf, r, 4.0, 1.0, [1.0, 1.0, 1.0], 0.22);
        }
    }

    // Subtle vertical divider between left display column & right controls column
    for y in (PANEL_Y as i32 + 78)..(PANEL_Y as i32 + 408) {
        let idx = (y * WIN_W) as usize + (PANEL_X + 332.0) as usize;
        blend_premul(&mut st.buf[idx], 1.0, 1.0, 1.0, 0.08);
    }

    // Active tab controls
    let tab = st.tab;
    for def in active_sliders(tab) {
        let tr = slider_track_rect(def);
        let norm = ((slider_value(&st.cfg, def.idx) - def.min) / (def.max - def.min)).clamp(0.0, 1.0);
        let knob_x = tr.x + norm * tr.w;
        let knob_y = tr.y + tr.h * 0.5;
        let active = st.dragging_slider == Some(def.idx) || st.hover == Hit::Slider(def.idx);

        fill_rrect(&mut st.buf, tr, 1.0, [1.0, 1.0, 1.0], 0.18);
        if norm > 0.005 {
            let fill = RectF { x: tr.x, y: tr.y, w: (norm * tr.w).max(2.0), h: tr.h };
            fill_rrect(&mut st.buf, fill, 1.0, TEXT_BRIGHT, 0.90);
        }
        fill_circle(&mut st.buf, knob_x, knob_y, if active { 6.6 } else { 5.6 }, TEXT_BRIGHT, 0.98);
    }

    if tab == Tab::Snow {
        for i in 0..FPS_OPTIONS.len() {
            let r = fps_rect(i);
            let active = st.cfg.fps == FPS_OPTIONS[i];
            let hov = st.hover == Hit::Fps(i);
            if active {
                fill_rrect(&mut st.buf, r, 4.0, [1.0, 1.0, 1.0], 0.12);
                stroke_rrect(&mut st.buf, r, 4.0, 1.0, [1.0, 1.0, 1.0], 0.45);
            } else {
                stroke_rrect(&mut st.buf, r, 4.0, 1.0, [1.0, 1.0, 1.0], if hov { 0.28 } else { 0.12 });
            }
        }
    }

    if tab == Tab::Look {
        for i in 0..PALETTES.len() {
            let r = palette_rect(i);
            let p = &PALETTES[i];
            let active = is_active_palette(&st.cfg, i);
            let hov = st.hover == Hit::Palette(i);
            // Split swatch: top / shadow
            let left = RectF { x: r.x, y: r.y, w: r.w * 0.5, h: r.h };
            let right = RectF { x: r.x + r.w * 0.5, y: r.y, w: r.w * 0.5, h: r.h };
            fill_rrect(&mut st.buf, r, 4.0, p.mid, 0.95);
            fill_rrect(&mut st.buf, left, 4.0, p.top, 0.95);
            fill_rrect(&mut st.buf, right, 4.0, p.shadow, 0.95);
            stroke_rrect(
                &mut st.buf,
                r,
                4.0,
                if active { 1.6 } else { 1.0 },
                [1.0, 1.0, 1.0],
                if active { 0.95 } else if hov { 0.55 } else { 0.24 },
            );
        }
        // Outlined HEX readout badges
        draw_badge(st, &format_hex(st.cfg.top), PANEL_X + 360.0, PANEL_Y + 292.0, 76.0);
        draw_badge(st, &format_hex(st.cfg.mid), PANEL_X + 446.0, PANEL_Y + 292.0, 76.0);
        draw_badge(st, &format_hex(st.cfg.shadow), PANEL_X + 532.0, PANEL_Y + 292.0, 76.0);
    } else {
        let ts = tab_toggles(tab);
        for (li, &(tidx, _)) in ts.iter().enumerate() {
            let sw = toggle_switch_rect(li);
            let on = toggle_value(&st.cfg, tidx);
            if on {
                fill_rrect(&mut st.buf, sw, 9.0, TEXT_BRIGHT, 0.90);
            } else {
                fill_rrect(&mut st.buf, sw, 9.0, [1.0, 1.0, 1.0], 0.08);
                stroke_rrect(&mut st.buf, sw, 9.0, 1.0, [1.0, 1.0, 1.0], 0.28);
            }
            let kx = if on { sw.x + sw.w - 9.0 } else { sw.x + 9.0 };
            let ky = sw.y + sw.h * 0.5;
            fill_circle(&mut st.buf, kx, ky, 6.2, if on { TEXT_ON_LIGHT } else { TEXT_BRIGHT }, 0.96);
        }
    }

    // Bottom hairline + action buttons
    draw_hline(&mut st.buf, PANEL_X + 40.0, PANEL_X + PANEL_W - 40.0, PANEL_Y + PANEL_H - 62.0, [1.0, 1.0, 1.0], 0.10);

    let sb = save_btn_rect();
    fill_rrect(&mut st.buf, sb, 4.0, TEXT_BRIGHT, if st.hover == Hit::Save { 1.0 } else { 0.90 });

    let rb = reset_btn_rect();
    stroke_rrect(&mut st.buf, rb, 4.0, 1.0, [1.0, 1.0, 1.0], if st.hover == Hit::Reset { 0.45 } else { 0.20 });

    let fb = file_btn_rect();
    stroke_rrect(&mut st.buf, fb, 4.0, 1.0, [1.0, 1.0, 1.0], if st.hover == Hit::OpenFile { 0.45 } else { 0.20 });

    // ============================================================ Typography Pass
    let f_disp = st.font_display;
    let f_dsub = st.font_display_sub;
    let f_hdr = st.font_header;
    let f_nav = st.font_nav;
    let f_reg = st.font_reg;
    let f_semi = st.font_semi;
    let f_badge = st.font_badge;

    // Centered muted title bar address
    draw_text(st, "winsnowfall.conf", RectF { x: PANEL_X, y: PANEL_Y, w: PANEL_W, h: HEADER_H }, f_hdr, TEXT_MUTED, 0.88, win32::DT_CENTER);

    // Top-right monochrome navigation links
    for (i, name) in ["СНЕГ", "ФИЗИКА", "ВИД"].iter().enumerate() {
        let active = st.tab as usize == i;
        let hov = st.hover == Hit::Tab(i);
        draw_text(
            st,
            name,
            tab_rect(i),
            f_nav,
            if active || hov { TEXT_BRIGHT } else { TEXT_MUTED },
            if active { 0.98 } else if hov { 0.90 } else { 0.80 },
            win32::DT_CENTER,
        );
    }

    // Left editorial display heading (#8e8e93 large muted + #f2f2f2 crisp subtitle)
    draw_text(st, "Smoke", RectF { x: PANEL_X + 42.0, y: PANEL_Y + 96.0, w: 260.0, h: 46.0 }, f_disp, TEXT_MUTED, 0.92, win32::DT_LEFT);
    draw_text(st, "Glass.", RectF { x: PANEL_X + 42.0, y: PANEL_Y + 138.0, w: 260.0, h: 46.0 }, f_disp, TEXT_MUTED, 0.92, win32::DT_LEFT);
    draw_text(st, "winsnowfall.", RectF { x: PANEL_X + 44.0, y: PANEL_Y + 206.0, w: 260.0, h: 36.0 }, f_dsub, TEXT_BRIGHT, 0.95, win32::DT_LEFT);

    draw_text(st, "Пресет", RectF { x: PANEL_X + 42.0, y: PANEL_Y + 312.0, w: 120.0, h: 16.0 }, f_badge, TEXT_MUTED, 0.85, win32::DT_LEFT);
    for (i, name) in ["ЛЁГКИЙ", "СРЕДНИЙ", "МЕТЕЛЬ"].iter().enumerate() {
        let active = st.active_preset == Some(i);
        draw_text(st, name, preset_rect(i), f_badge, if active { TEXT_BRIGHT } else { TEXT_MUTED }, 0.92, win32::DT_CENTER);
    }

    draw_text(st, "Настройки применяются на лету", RectF { x: PANEL_X + 42.0, y: PANEL_Y + 372.0, w: 260.0, h: 18.0 }, f_badge, TEXT_MUTED, 0.78, win32::DT_LEFT);

    // Right column labels
    let section_title = match tab {
        Tab::Snow => "СНЕГ И ЧАСТОТА",
        Tab::Physics => "ФИЗИКА И ВЕТЕР",
        Tab::Look => "СВЕТ И ПАЛИТРА",
    };
    draw_text(st, section_title, RectF { x: PANEL_X + 360.0, y: PANEL_Y + 136.0, w: 260.0, h: 20.0 }, f_nav, TEXT_BRIGHT, 0.92, win32::DT_LEFT);

    for def in active_sliders(tab) {
        draw_text(st, def.label, RectF { x: PANEL_X + 360.0, y: PANEL_Y + def.y - 12.0, w: 200.0, h: 20.0 }, f_reg, TEXT_MUTED, 0.92, win32::DT_LEFT);
        let v_str = slider_label(&st.cfg, def.idx);
        draw_text(st, &v_str, RectF { x: PANEL_X + 616.0, y: PANEL_Y + def.y - 12.0, w: 60.0, h: 20.0 }, f_semi, TEXT_BRIGHT, 0.96, win32::DT_RIGHT);
    }

    if tab == Tab::Snow {
        draw_text(st, "Частота кадров", RectF { x: PANEL_X + 360.0, y: PANEL_Y + 296.0, w: 200.0, h: 18.0 }, f_reg, TEXT_MUTED, 0.92, win32::DT_LEFT);
        for (i, f) in FPS_OPTIONS.iter().enumerate() {
            let active = st.cfg.fps == *f;
            draw_text(st, &format!("{}", f), fps_rect(i), f_badge, if active { TEXT_BRIGHT } else { TEXT_MUTED }, 0.95, win32::DT_CENTER);
        }
    }

    if tab == Tab::Look {
        draw_text(st, "Цветовая палитра", RectF { x: PANEL_X + 360.0, y: PANEL_Y + 208.0, w: 200.0, h: 18.0 }, f_reg, TEXT_MUTED, 0.92, win32::DT_LEFT);
        draw_text(st, "HEX-значения", RectF { x: PANEL_X + 360.0, y: PANEL_Y + 269.0, w: 200.0, h: 18.0 }, f_badge, TEXT_MUTED, 0.85, win32::DT_LEFT);
    } else {
        let ts = tab_toggles(tab);
        for (li, &(_, label)) in ts.iter().enumerate() {
            let row = toggle_row(li);
            draw_text(st, label, RectF { x: row.x, y: row.y, w: 240.0, h: row.h }, f_reg, TEXT_BRIGHT, 0.92, win32::DT_LEFT);
        }
    }

    // Bottom status & buttons
    let status_copy = st.status.clone();
    draw_text(st, &status_copy, RectF { x: PANEL_X + 42.0, y: PANEL_Y + PANEL_H - 50.0, w: 300.0, h: 28.0 }, f_badge, TEXT_MUTED, 0.90, win32::DT_LEFT);
    draw_text(st, "СОХРАНИТЬ", sb, f_badge, TEXT_ON_LIGHT, 0.98, win32::DT_CENTER);
    draw_text(st, "СБРОС", rb, f_badge, TEXT_MUTED, 0.92, win32::DT_CENTER);
    draw_text(st, "ФАЙЛ", fb, f_badge, TEXT_MUTED, 0.92, win32::DT_CENTER);

    // Present layered window with full per-pixel alpha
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
    ((lparam & 0xFFFF) as i16 as f32, ((lparam >> 16) & 0xFFFF) as i16 as f32)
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
                    if let Some(def) = active_sliders(st.tab).iter().find(|d| d.idx == idx) {
                        let tr = slider_track_rect(def);
                        let norm = ((mx - tr.x) / tr.w).clamp(0.0, 1.0);
                        set_slider_value(&mut st.cfg, idx, norm);
                        st.active_preset = None;
                        st.status = "ИЗМЕНЕНО · НЕ СОХРАНЕНО".to_string();
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    return;
                }
                let mut tme = win32::TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<win32::TRACKMOUSEEVENT>() as u32,
                    dwFlags: win32::TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                win32::TrackMouseEvent(&mut tme);
                let new_hover = hit_test(st.tab, mx, my);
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
                match hit_test(st.tab, mx, my) {
                    Hit::Close | Hit::Minimize => {
                        st.visible = false;
                        win32::ShowWindow(hwnd, win32::SW_HIDE);
                    }
                    Hit::Zoom => {
                        st.tab = match st.tab {
                            Tab::Snow => Tab::Physics,
                            Tab::Physics => Tab::Look,
                            Tab::Look => Tab::Snow,
                        };
                        render(&mut st);
                    }
                    Hit::Tab(i) => {
                        st.tab = match i { 0 => Tab::Snow, 1 => Tab::Physics, _ => Tab::Look };
                        render(&mut st);
                    }
                    Hit::Preset(i) => {
                        let name = match i { 0 => "light", 1 => "medium", _ => "blizzard" };
                        st.cfg.apply_preset(name);
                        st.active_preset = Some(i);
                        st.status = format!("ПРЕСЕТ · {}", ["ЛЁГКИЙ", "СРЕДНИЙ", "МЕТЕЛЬ"][i]);
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Slider(idx) => {
                        st.dragging_slider = Some(idx);
                        win32::SetCapture(hwnd);
                        if let Some(def) = active_sliders(st.tab).iter().find(|d| d.idx == idx) {
                            let tr = slider_track_rect(def);
                            let norm = ((mx - tr.x) / tr.w).clamp(0.0, 1.0);
                            set_slider_value(&mut st.cfg, idx, norm);
                            st.active_preset = None;
                            st.status = "ИЗМЕНЕНО · НЕ СОХРАНЕНО".to_string();
                            LIVE_DIRTY.store(true, Ordering::Relaxed);
                            render(&mut st);
                        }
                    }
                    Hit::Fps(i) => {
                        st.cfg.fps = FPS_OPTIONS[i];
                        st.status = format!("ЧАСТОТА · {} FPS", FPS_OPTIONS[i]);
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Toggle(tidx) => {
                        flip_toggle(&mut st.cfg, tidx);
                        st.status = "ИЗМЕНЕНО · НЕ СОХРАНЕНО".to_string();
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Palette(i) => {
                        let p = &PALETTES[i];
                        st.cfg.top = p.top;
                        st.cfg.mid = p.mid;
                        st.cfg.shadow = p.shadow;
                        st.status = format!("ПАЛИТРА · {}", p.name.to_uppercase());
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                        render(&mut st);
                    }
                    Hit::Save => {
                        match st.cfg.save(&st.cfg_path) {
                            Ok(_) => st.status = "СОХРАНЕНО В WINSNOWFALL.CONF".to_string(),
                            Err(_) => st.status = "ОШИБКА СОХРАНЕНИЯ".to_string(),
                        }
                        render(&mut st);
                    }
                    Hit::Reset => {
                        st.cfg = Config::default();
                        st.active_preset = Some(1);
                        st.status = "СБРОШЕНО ПО УМОЛЧАНИЮ".to_string();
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
            let (chrome, blur, grain) = build_scene();
            st.chrome_outside = chrome;
            st.panel_blurred_rgb = blur;
            st.grain = grain;

            let cls = win32::wide("WinsnowfallSmokeChrome");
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
                st.font_display = win32::CreateFontW(-42, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_display_sub = win32::CreateFontW(-28, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_header = win32::CreateFontW(-12, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_nav = win32::CreateFontW(-11, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_reg = win32::CreateFontW(-13, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_semi = win32::CreateFontW(-12, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
                st.font_badge = win32::CreateFontW(-10, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::ANTIALIASED_QUALITY, 0, face.as_ptr());
            }
        }

        st.status = "LIVE · WINSNOWFALL.CONF".to_string();
        st.visible = true;
        render(&mut st);
        unsafe {
            win32::ShowWindow(st.hwnd, win32::SW_SHOW);
            win32::SetForegroundWindow(st.hwnd);
        }
    });
}
