use std::collections::{HashMap, HashSet};

use crate::config::Config;
use crate::win32;

pub const CELL: f32 = 2.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ParticleType {
    Flake,
    Clump,
    Dust,
    Shard,
}

#[derive(Clone, Copy)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub r: f32,
    pub m: f32,
    pub ph: f32,
    pub life: f32,
    pub ptype: ParticleType,
    pub layer: u8,
    pub ignore: f32,
    pub spin: f32,
    pub break_in: f32,
}

#[derive(Clone)]
pub struct MonitorState {
    pub handle: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub scale: f32,
    pub work_top: f32,
    pub work_bottom: f32,
    pub taskbar_h: f32,
    pub top_margin: f32,
    pub fullscreen: bool,
}

impl MonitorState {
    pub fn active(&self) -> bool {
        !self.fullscreen
    }
}

#[derive(Clone, Copy)]
pub struct Icicle {
    pub rel_x: f32,
    pub from_right: bool,
    pub len: f32,
    pub max_len: f32,
    pub width: f32,
    pub seed: f32,
}

pub struct WinState {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub rounding: f32,
    pub active: bool,
    pub was_active: bool,
    pub seen: bool,
    pub has_geom: bool,
    pub vx: f32,
    pub vy: f32,
    pub t_geom: f64,
    pub origin: f32,
    pub heights: Vec<f32>,
    pub base_profile: Vec<f32>,
    pub icicles: Vec<Icicle>,
    pub shed_l: f32,
    pub shed_r: f32,
    pub seed: f32,
    pub z_order: i32,
}

impl WinState {
    fn new(_handle: usize, seed: f32) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            rounding: 0.0,
            active: false,
            was_active: false,
            seen: false,
            has_geom: false,
            vx: 0.0,
            vy: 0.0,
            t_geom: 0.0,
            origin: 0.0,
            heights: Vec::new(),
            base_profile: Vec::new(),
            icicles: Vec::new(),
            shed_l: 0.0,
            shed_r: 0.0,
            seed,
            z_order: 0,
        }
    }
}

#[derive(Clone, Copy)]
struct Rng(u64);

impl Rng {
    fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x1234_5678_9abc_def0);
        Self(seed | 1)
    }
    #[inline]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 16) as u32
    }
    #[inline]
    fn frand(&mut self, a: f32, b: f32) -> f32 {
        let u = (self.next_u32() as f32) * (1.0 / 4294967296.0);
        a + u * (b - a)
    }
    #[inline]
    fn range(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u32() as usize) % n
        }
    }
}

const IGNORED_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
    "Windows.UI.Core.CoreWindow",
    "ForegroundStaging",
    "EdgeUiInputTopWndClass",
    "EdgeUiInputWndClass",
    "NativeHWNDHost",
    "MultitaskingViewFrame",
    "TopLevelWindowForOverflowXamlIsland",
    "NotifyIconOverflowWindow",
    "DV2ControlHost",
    "TaskListThumbnailWnd",
    "tooltips_class32",
    "SysShadow",
];

#[inline]
pub fn hash2(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374761393).wrapping_add((y as u32).wrapping_mul(668265263));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    (h ^ (h >> 16)) as f32 * (1.0 / 4294967295.0)
}

#[inline]
pub fn vnoise(x: f32, y: f32) -> f32 {
    let fx0 = x.floor();
    let fy0 = y.floor();
    let ix = fx0 as i32;
    let iy = fy0 as i32;
    let fx = x - fx0;
    let fy = y - fy0;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy);
    let b = hash2(ix + 1, iy);
    let c = hash2(ix, iy + 1);
    let d = hash2(ix + 1, iy + 1);
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}

#[inline]
fn curl_wind(x: f32, y: f32, t: f32) -> (f32, f32) {
    const S: f32 = 0.0035;
    const E: f32 = 1.0;
    let p = |a: f32, b: f32| {
        vnoise(a * S + t * 0.05, b * S - t * 0.031)
            + 0.5 * vnoise(a * S * 2.3 - t * 0.09, b * S * 2.3 + 11.0)
    };
    (
        (p(x, y + E) - p(x, y - E)) / (2.0 * E * S),
        -(p(x + E, y) - p(x - E, y)) / (2.0 * E * S),
    )
}

#[inline]
pub fn base_profile_at(w: &WinState, wx: f32) -> f32 {
    let r = w.rounding.min((w.w * 0.5).min(w.h * 0.5));
    if r <= 0.1 {
        return w.y;
    }
    let l = wx - w.x;
    let right = w.x + w.w - wx;
    let d = if l < r {
        r - l
    } else if right < r {
        r - right
    } else {
        0.0
    };
    if d <= 0.0 {
        w.y
    } else {
        w.y + r - (r * r - d * d).max(0.0).sqrt()
    }
}

#[inline]
pub fn icicle_world_x(w: &WinState, ic: &Icicle) -> f32 {
    if ic.from_right {
        w.x + w.w - ic.rel_x
    } else {
        w.x + ic.rel_x
    }
}

fn rebuild_base(w: &mut WinState) {
    w.base_profile.resize(w.heights.len(), 0.0);
    for i in 0..w.heights.len() {
        w.base_profile[i] = base_profile_at(w, w.origin + (i as f32 + 0.5) * CELL);
    }
}

pub struct Simulation {
    pub cfg: Config,
    pub mons: Vec<MonitorState>,
    pub wins: HashMap<usize, WinState>,
    pub taskbars: HashMap<usize, WinState>,
    pub ztop: Vec<(bool, usize)>, // (is_taskbar, handle) front-to-back
    pub particles: Vec<Particle>,
    pub generic_mode: bool,

    pub cur_wind: f32,
    pub world_min_x: f32,
    pub world_max_x: f32,
    pub world_max_y: f32,
    pub time: f64,

    pub cx: f32,
    pub cy: f32,
    pub mvx: f32,
    pub mvy: f32,
    pub t_cursor: f64,
    pub cursor_valid: bool,

    rng: Rng,
    relax_delta: Vec<f32>,
    my_pid: u32,
}

impl Simulation {
    pub fn new(cfg: Config, generic_mode: bool) -> Self {
        Self {
            cfg,
            mons: Vec::new(),
            wins: HashMap::new(),
            taskbars: HashMap::new(),
            ztop: Vec::new(),
            particles: Vec::with_capacity(8192),
            generic_mode,
            cur_wind: 14.0,
            world_min_x: -4000.0,
            world_max_x: 8000.0,
            world_max_y: 4000.0,
            time: 0.0,
            cx: -1e9,
            cy: -1e9,
            mvx: 0.0,
            mvy: 0.0,
            t_cursor: 0.0,
            cursor_valid: false,
            rng: Rng::new(),
            relax_delta: Vec::new(),
            my_pid: unsafe { win32::GetCurrentProcessId() },
        }
    }

    pub fn get_win(&self, key: (bool, usize)) -> Option<&WinState> {
        if key.0 {
            self.taskbars.get(&key.1)
        } else {
            self.wins.get(&key.1)
        }
    }

    fn get_win_mut(&mut self, key: (bool, usize)) -> Option<&mut WinState> {
        if key.0 {
            self.taskbars.get_mut(&key.1)
        } else {
            self.wins.get_mut(&key.1)
        }
    }

    pub fn sync_monitors(&mut self) {
        let mut prev_fs = HashMap::new();
        for m in &self.mons {
            prev_fs.insert(m.handle, m.fullscreen);
        }

        let mut list: Vec<MonitorState> = Vec::new();
        unsafe extern "system" fn mon_cb(
            hmon: win32::HMONITOR,
            _: win32::HDC,
            _: *mut win32::RECT,
            lparam: win32::LPARAM,
        ) -> win32::BOOL {
            let list = &mut *(lparam as *mut Vec<MonitorState>);
            let mut mi = win32::MONITORINFOEXW {
                cbSize: std::mem::size_of::<win32::MONITORINFOEXW>() as u32,
                rcMonitor: win32::RECT::default(),
                rcWork: win32::RECT::default(),
                dwFlags: 0,
                szDevice: [0; 32],
            };
            if win32::GetMonitorInfoW(hmon, &mut mi) != 0 {
                let mut dpi_x = 96u32;
                let mut dpi_y = 96u32;
                let scale = if win32::GetDpiForMonitor(hmon, 0, &mut dpi_x, &mut dpi_y) == 0 && dpi_x > 0 {
                    (dpi_x as f32 / 96.0).max(0.5)
                } else {
                    1.0
                };
                list.push(MonitorState {
                    handle: hmon as usize,
                    x: mi.rcMonitor.left as f32,
                    y: mi.rcMonitor.top as f32,
                    w: mi.rcMonitor.width() as f32,
                    h: mi.rcMonitor.height() as f32,
                    scale,
                    work_top: (mi.rcWork.top - mi.rcMonitor.top).max(0) as f32,
                    work_bottom: mi.rcWork.bottom as f32,
                    taskbar_h: (mi.rcMonitor.bottom - mi.rcWork.bottom).max(0) as f32,
                    top_margin: 0.0,
                    fullscreen: false,
                });
            }
            1
        }

        unsafe {
            win32::EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(mon_cb),
                &mut list as *mut _ as isize,
            );
        }

        if !list.is_empty() {
            for m in &mut list {
                m.fullscreen = prev_fs.get(&m.handle).copied().unwrap_or(false);
            }
            self.mons = list;
            self.recompute_world_bounds();
        }
    }

    pub fn recompute_world_bounds(&mut self) {
        if self.mons.is_empty() {
            return;
        }
        let mut min_x = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        let mut any_bar = false;
        for m in &self.mons {
            min_x = min_x.min(m.x);
            max_x = max_x.max(m.x + m.w);
            max_y = max_y.max(m.y + m.h);
            if m.work_top > 0.5 {
                any_bar = true;
            }
        }
        self.world_min_x = min_x;
        self.world_max_x = max_x;
        self.world_max_y = max_y;

        for m in &mut self.mons {
            m.top_margin = if self.cfg.top_margin < 0.0 {
                m.work_top
            } else if self.cfg.top_margin == 0.0 {
                0.0
            } else if m.work_top > 0.5 || !any_bar {
                self.cfg.top_margin
            } else {
                0.0
            };
        }
    }

    pub fn top_limit_at(&self, wx: f32) -> f32 {
        for m in &self.mons {
            if wx >= m.x && wx < m.x + m.w {
                return m.y + m.top_margin;
            }
        }
        if self.cfg.top_margin > 0.0 {
            self.cfg.top_margin
        } else {
            0.0
        }
    }

    fn get_scale_at(&self, wx: f32, wy: f32) -> f32 {
        for m in &self.mons {
            if wx >= m.x && wx < m.x + m.w && wy >= m.y && wy < m.y + m.h {
                return m.scale;
            }
        }
        self.mons.first().map(|m| m.scale).unwrap_or(1.0)
    }

    fn is_ignored_class(&self, cls: &str) -> bool {
        if cls.is_empty() {
            return true;
        }
        if IGNORED_CLASSES.iter().any(|ig| cls.eq_ignore_ascii_case(ig)) {
            return true;
        }
        for rule in &self.cfg.ignored_windows {
            if let Some(prefix) = rule.strip_suffix('*') {
                if cls.len() >= prefix.len() && cls[..prefix.len()].eq_ignore_ascii_case(prefix) {
                    return true;
                }
            } else if cls.eq_ignore_ascii_case(rule) {
                return true;
            }
        }
        false
    }

    pub fn sync_windows(&mut self, own_handles: &HashSet<usize>) {
        for m in &mut self.mons {
            m.fullscreen = false;
        }
        if self.generic_mode {
            self.ztop.clear();
            return;
        }

        // Persistent bottom taskbar snow surfaces
        let mons_snapshot = self.mons.clone();
        let mut active_tb_keys = HashSet::new();
        if self.cfg.taskbar_snow {
            for m in &mons_snapshot {
                if m.taskbar_h > 4.0 {
                    active_tb_keys.insert(m.handle);
                    let mut tb = self
                        .taskbars
                        .remove(&m.handle)
                        .unwrap_or_else(|| WinState::new(m.handle, self.rng.frand(0.0, 1000.0)));
                    tb.rounding = 0.0;
                    tb.z_order = -1000;
                    tb.active = true;
                    self.apply_geometry(&mut tb, m.x, m.work_bottom, m.w, m.taskbar_h, false);
                    tb.was_active = tb.active;
                    self.taskbars.insert(m.handle, tb);
                }
            }
        }
        self.taskbars.retain(|k, _| active_tb_keys.contains(k));

        let shell_wnd = unsafe { win32::GetShellWindow() } as usize;
        let fg_wnd = unsafe { win32::GetForegroundWindow() } as usize;

        for w in self.wins.values_mut() {
            w.seen = false;
        }

        let mut collected: Vec<(usize, String, win32::RECT)> = Vec::new();
        struct EnumCtx<'a> {
            own: &'a HashSet<usize>,
            shell: usize,
            my_pid: u32,
            out: &'a mut Vec<(usize, String, win32::RECT)>,
        }
        unsafe extern "system" fn enum_cb(hwnd: win32::HWND, lparam: win32::LPARAM) -> win32::BOOL {
            let ctx = &mut *(lparam as *mut EnumCtx);
            let h = hwnd as usize;
            if h == ctx.shell || ctx.own.contains(&h) {
                return 1;
            }
            if win32::IsWindowVisible(hwnd) == 0 || win32::IsIconic(hwnd) != 0 {
                return 1;
            }
            let mut pid = 0u32;
            win32::GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == ctx.my_pid {
                return 1;
            }
            let ex = win32::GetWindowLongW(hwnd, win32::GWL_EXSTYLE) as u32;
            if (ex & win32::WS_EX_TOOLWINDOW) != 0 || (ex & win32::WS_EX_NOACTIVATE) != 0 {
                return 1;
            }
            if win32::is_window_cloaked(hwnd) {
                return 1;
            }
            let cls = win32::get_window_class_name(hwnd);
            if let Some(r) = win32::try_get_extended_bounds(hwnd) {
                if r.width() >= 80 && r.height() >= 50 {
                    ctx.out.push((h, cls, r));
                }
            }
            1
        }

        let mut ctx = EnumCtx {
            own: own_handles,
            shell: shell_wnd,
            my_pid: self.my_pid,
            out: &mut collected,
        };
        unsafe {
            win32::EnumWindows(Some(enum_cb), &mut ctx as *mut _ as isize);
        }

        let mut z = 0i32;
        for (h, cls, r) in collected {
            if self.is_ignored_class(&cls) {
                continue;
            }
            let (nx, ny, nw, nh) = (r.left as f32, r.top as f32, r.width() as f32, r.height() as f32);
            let mut is_fs = false;
            for m in &mut self.mons {
                if (nx - m.x).abs() <= 2.0
                    && (ny - m.y).abs() <= 2.0
                    && (nw - m.w).abs() <= 2.0
                    && (nh - m.h).abs() <= 2.0
                    && h == fg_wnd
                {
                    m.fullscreen = true;
                    is_fs = true;
                }
            }

            let scale = self.get_scale_at(nx + nw * 0.5, ny + nh * 0.5);
            let rounding = win32::get_corner_radius(h as win32::HWND, scale);

            let mut w = self
                .wins
                .remove(&h)
                .unwrap_or_else(|| WinState::new(h, self.rng.frand(0.0, 1000.0)));
            w.seen = true;
            w.z_order = z;
            z += 1;
            w.rounding = rounding;
            w.active = !is_fs;
            let emit = w.active && w.was_active;
            self.apply_geometry(&mut w, nx, ny, nw, nh, emit);
            w.was_active = w.active;
            self.wins.insert(h, w);
        }

        let mut removed = Vec::new();
        for (&k, w) in &self.wins {
            if !w.seen {
                removed.push(k);
            }
        }
        for k in removed {
            if let Some(mut w) = self.wins.remove(&k) {
                if w.active || w.was_active {
                    self.drop_all(&mut w);
                }
            }
        }

        self.ztop.clear();
        for m in &self.mons {
            if m.active() && self.taskbars.contains_key(&m.handle) {
                if let Some(tb) = self.taskbars.get_mut(&m.handle) {
                    tb.active = true;
                }
                self.ztop.push((true, m.handle));
            }
        }
        let mut active_wins: Vec<(i32, usize)> = Vec::new();
        for (&h, w) in &self.wins {
            if !w.active {
                continue;
            }
            let cx = w.x + w.w * 0.5;
            let paused = self.mons.iter().any(|m| !m.active() && cx >= m.x && cx < m.x + m.w);
            if !paused {
                active_wins.push((w.z_order, h));
            }
        }
        active_wins.sort_by_key(|p| p.0);
        for (_, h) in active_wins {
            self.ztop.push((false, h));
        }
    }

    pub fn poll_cursor(&mut self) {
        if !self.cfg.mouse {
            self.cursor_valid = false;
            return;
        }
        let mut pt = win32::POINT::default();
        if unsafe { win32::GetCursorPos(&mut pt) } == 0 {
            self.cursor_valid = false;
            return;
        }
        let x = pt.x as f32;
        let y = pt.y as f32;
        if self.cursor_valid {
            let dt = (self.time - self.t_cursor).max(1e-3) as f32;
            let dx = x - self.cx;
            let dy = y - self.cy;
            let jump = (dx * dx + dy * dy).sqrt();
            if dt > 0.1 || jump > 450.0 {
                self.mvx = 0.0;
                self.mvy = 0.0;
            } else {
                let ivx = dx / dt;
                let ivy = dy / dt;
                const A: f32 = 0.45;
                self.mvx = self.mvx * (1.0 - A) + ivx * A;
                self.mvy = self.mvy * (1.0 - A) + ivy * A;
            }
        }
        self.cx = x;
        self.cy = y;
        self.t_cursor = self.time;
        self.cursor_valid = true;
    }

    fn init_icicle_slots(&mut self, w: &mut WinState) {
        w.icicles.clear();
        if w.w < 60.0 {
            return;
        }
        let r = w.rounding.min((w.w * 0.5).min(w.h * 0.5));
        let span = (w.w * 0.35).min((r + 22.0).max(18.0));
        let per_side = ((span / 12.0) as i32).clamp(2, 5);
        for from_right in [false, true] {
            for k in 0..per_side {
                let t = (k as f32 + 0.35 + self.rng.frand(-0.18, 0.18)) / per_side as f32;
                let rx = (4.0 + t * (span - 6.0)).clamp(3.0, w.w * 0.45);
                w.icicles.push(Icicle {
                    rel_x: rx,
                    from_right,
                    len: 0.0,
                    max_len: self.rng.frand(0.45, 1.0) * self.cfg.icicle_max_len,
                    width: self.rng.frand(1.5, 3.0),
                    seed: self.rng.frand(0.0, 100.0),
                });
            }
        }
    }

    fn push_particle(&mut self, p: Particle, priority: bool) {
        if self.particles.len() < self.cfg.max_particles {
            self.particles.push(p);
            return;
        }
        if !priority || self.particles.is_empty() {
            return;
        }
        for _ in 0..24 {
            let idx = self.rng.range(self.particles.len());
            if self.particles[idx].ptype == ParticleType::Flake && self.particles[idx].layer == 0 {
                self.particles[idx] = p;
                return;
            }
        }
        for _ in 0..24 {
            let idx = self.rng.range(self.particles.len());
            let pt = self.particles[idx].ptype;
            if pt == ParticleType::Flake || pt == ParticleType::Dust {
                self.particles[idx] = p;
                return;
            }
        }
        if self.particles.len() < self.cfg.max_particles + 1500 {
            self.particles.push(p);
        }
    }

    fn emit_dust_puff(&mut self, x: f32, y: f32, vx: f32, vy: f32, count: usize, spread: f32, ignore: f32) {
        for _ in 0..count {
            let p = Particle {
                x: x + self.rng.frand(-spread, spread),
                y: y + self.rng.frand(-spread * 0.6, 0.5),
                vx: vx + self.rng.frand(-65.0, 65.0),
                vy: vy - self.rng.frand(12.0, 68.0),
                r: self.rng.frand(0.7, 1.8) * self.cfg.flake_size,
                m: 0.08,
                ph: self.rng.frand(0.0, 6.283),
                life: self.rng.frand(0.35, 0.9),
                ptype: ParticleType::Dust,
                layer: 1,
                ignore,
                spin: self.rng.frand(-2.0, 2.0),
                break_in: 0.0,
            };
            self.push_particle(p, true);
        }
    }

    fn emit_mass(&mut self, x: f32, y: f32, mut mass: f32, vx: f32, vy: f32, spread: f32, ignore: f32, priority: bool) {
        let mut guard = 0;
        while mass > 0.35 && guard < 28 {
            guard += 1;
            let r = self.rng.frand(1.5, 3.8) * self.cfg.flake_size;
            let m = mass.min(std::f32::consts::PI * r * r * 0.55);
            mass -= m;
            let pr = (m / (std::f32::consts::PI * 0.55)).sqrt();
            let p = Particle {
                x: x + self.rng.frand(-spread, spread),
                y: y + self.rng.frand(-spread, 0.0),
                vx: vx + self.rng.frand(-35.0, 35.0),
                vy: vy + self.rng.frand(-40.0, 20.0),
                r: pr,
                m,
                ph: self.rng.frand(0.0, 6.283),
                life: 1.0,
                ptype: ParticleType::Clump,
                layer: 1,
                ignore,
                spin: self.rng.frand(-5.5, 5.5),
                break_in: 0.0,
            };
            self.push_particle(p, priority);
            if self.rng.frand(0.0, 1.0) < 0.55 {
                let d = Particle {
                    x: x + self.rng.frand(-spread, spread),
                    y: y - self.rng.frand(0.0, spread),
                    vx: vx * 0.6 + self.rng.frand(-60.0, 60.0),
                    vy: vy * 0.5 - self.rng.frand(10.0, 80.0),
                    r: self.rng.frand(0.6, 1.3) * self.cfg.flake_size,
                    m: 0.12,
                    ph: self.rng.frand(0.0, 6.283),
                    life: self.rng.frand(0.55, 1.25),
                    ptype: ParticleType::Dust,
                    layer: 1,
                    ignore,
                    spin: self.rng.frand(-2.0, 2.0),
                    break_in: 0.0,
                };
                self.push_particle(d, priority);
            }
        }
    }

    fn drop_icicles(&mut self, w: &mut WinState, base_vx: f32, base_vy: f32, fraction: f32) {
        for i in 0..w.icicles.len() {
            let ic = w.icicles[i];
            if ic.len < 2.8 {
                continue;
            }
            if fraction < 0.99 && self.rng.frand(0.0, 1.0) > fraction {
                continue;
            }
            let wx = icicle_world_x(w, &ic);
            let wy = base_profile_at(w, wx);
            let pieces = if ic.len > 13.0 { 2 } else { 1 };
            for p_idx in 0..pieces {
                let py = wy + (p_idx as f32 + 0.5) * (ic.len / pieces as f32);
                let p = Particle {
                    x: wx + self.rng.frand(-1.5, 1.5),
                    y: py,
                    vx: base_vx * 0.5 + self.rng.frand(-28.0, 28.0) + self.cur_wind * 0.15,
                    vy: base_vy * 0.35 + self.rng.frand(-15.0, 35.0),
                    r: (ic.len * if pieces == 2 { 0.28 } else { 0.42 }).clamp(2.2, 7.5),
                    m: 0.2,
                    ph: self.rng.frand(-0.4, 0.4),
                    life: self.rng.frand(1.2, 2.4),
                    ptype: ParticleType::Shard,
                    layer: 1,
                    ignore: 0.25,
                    spin: self.rng.frand(-7.0, 7.0),
                    break_in: 0.0,
                };
                self.push_particle(p, true);
            }
            self.emit_dust_puff(wx, wy + ic.len * 0.3, base_vx * 0.3, base_vy * 0.2, 2, 2.5, 0.2);
            w.icicles[i].len = 0.0;
        }
    }

    pub fn inside_any_window(&self, x: f32, y: f32) -> bool {
        for &key in &self.ztop {
            if key.0 {
                continue; // ignore taskbar
            }
            if let Some(w) = self.wins.get(&key.1) {
                if x >= w.x && x < w.x + w.w && y >= w.y && y < w.y + w.h {
                    return true;
                }
            }
        }
        false
    }

    pub fn occluded(&self, skip: (bool, usize), x: f32, y: f32) -> bool {
        for &key in &self.ztop {
            if key == skip {
                return false;
            }
            if let Some(o) = self.get_win(key) {
                if x >= o.x && x < o.x + o.w && y >= o.y - 0.5 && y < o.y + o.h {
                    return true;
                }
            }
        }
        false
    }

    fn apply_geometry(&mut self, w: &mut WinState, nx: f32, ny: f32, nw: f32, nh: f32, emit: bool) {
        let tnow = self.time;
        if !w.has_geom {
            w.x = nx;
            w.y = ny;
            w.w = nw;
            w.h = nh;
            w.origin = nx;
            w.has_geom = true;
            w.t_geom = tnow;
            w.heights = vec![0.0; ((nw / CELL).floor() as usize).max(1)];
            rebuild_base(w);
            self.init_icicle_slots(w);
            return;
        }

        let dx = nx - w.x;
        let dy = ny - w.y;
        let resized = (nw - w.w).abs() > 0.5;
        let dt = (tnow - w.t_geom).max(1e-3) as f32;
        let nvx = if resized { 0.0 } else { dx / dt };
        let nvy = if resized && dy.abs() < 1.0 { 0.0 } else { dy / dt };

        if dx.abs() < 0.01 && dy.abs() < 0.01 && !resized && (nh - w.h).abs() < 0.5 {
            w.vx *= 0.5;
            w.vy *= 0.5;
            w.t_geom = tnow;
            return;
        }

        let ax = (nvx - w.vx) / dt;
        let ay = (nvy - w.vy) / dt;
        let acc = (ax * ax + ay * ay).sqrt();
        let coh = 1.1 - self.cfg.cohesion * 0.5;
        let mut frac = 0.0f32;
        if acc > 1400.0 {
            frac = frac.max(((acc - 1400.0) / 10000.0).clamp(0.0, 0.7) * coh);
        }
        if nvy > 260.0 {
            frac = frac.max(((nvy - 260.0) * dt * 0.0022).clamp(0.0, 0.55));
        }
        if nvx.abs() > 420.0 {
            frac = frac.max(((nvx.abs() - 420.0) * dt * 0.0016).clamp(0.0, 0.35) * coh);
        }

        if emit && frac > 0.005 {
            let mut acc_m = 0.0f32;
            let mut acc_x = 0.0f32;
            let mut acc_y = 0.0f32;
            let mut i = 0;
            while i < w.heights.len() {
                let mut take = w.heights[i] * frac;
                if i + 1 < w.heights.len() {
                    let t2 = w.heights[i + 1] * frac;
                    w.heights[i + 1] -= t2;
                    take += t2;
                }
                w.heights[i] -= w.heights[i] * frac;
                if take > 0.01 {
                    let cm = take * CELL;
                    acc_m += cm;
                    acc_x += (w.origin + (i + 1) as f32 * CELL) * cm;
                    acc_y += (w.base_profile[i] - w.heights[i]) * cm;
                    if acc_m >= 1.0 {
                        let vx = nvx * 0.45;
                        let rvx = self.rng.frand(-45.0, 45.0);
                        let rvy = self.rng.frand(45.0, 130.0);
                        self.emit_mass(
                            acc_x / acc_m,
                            acc_y / acc_m,
                            acc_m,
                            vx.clamp(-450.0, 450.0) + rvx,
                            (nvy * 0.3).min(0.0) - rvy,
                            2.5,
                            0.35,
                            true,
                        );
                        acc_m = 0.0;
                        acc_x = 0.0;
                        acc_y = 0.0;
                    }
                }
                i += 2;
            }
            if acc_m > 0.2 {
                self.emit_mass(
                    acc_x / acc_m,
                    acc_y / acc_m,
                    acc_m.max(0.45),
                    (nvx * 0.45).clamp(-450.0, 450.0),
                    (nvy * 0.3).min(0.0) - 60.0,
                    2.5,
                    0.35,
                    true,
                );
            }
            if acc > 2200.0 || nvy > 360.0 || nvx.abs() > 580.0 {
                self.drop_icicles(w, nvx, nvy, (frac * 2.2).clamp(0.25, 1.0));
            }
        }

        w.vx = nvx;
        w.vy = nvy;
        w.t_geom = tnow;

        if !resized {
            w.origin += dx;
            w.x = nx;
            w.y = ny;
            w.h = nh;
            rebuild_base(w);
            return;
        }

        let nn = ((nw / CELL).floor() as usize).max(1);
        let mut nh_vec = vec![0.0f32; nn];
        let mut used = vec![false; w.heights.len()];
        for i in 0..nn {
            let cxw = nx + (i as f32 + 0.5) * CELL;
            let j = ((cxw - w.origin) / CELL).floor() as isize;
            if j >= 0 && (j as usize) < w.heights.len() && !used[j as usize] {
                nh_vec[i] = w.heights[j as usize];
                used[j as usize] = true;
            }
        }
        if emit {
            let mut acc2 = 0.0f32;
            let mut ax0 = 0.0f32;
            let mut ay0 = 0.0f32;
            let mut cnt = 0;
            for j in 0..w.heights.len() {
                if used[j] || w.heights[j] < 0.05 {
                    continue;
                }
                let cxw = w.origin + (j as f32 + 0.5) * CELL;
                acc2 += w.heights[j] * CELL;
                ax0 += cxw;
                ay0 += w.base_profile[j] - w.heights[j] * 0.5;
                cnt += 1;
                if cnt >= 3 {
                    let rvx = self.rng.frand(-25.0, 25.0);
                    let rvy = self.rng.frand(-35.0, 10.0);
                    self.emit_mass(ax0 / cnt as f32, ay0 / cnt as f32, acc2, rvx, rvy, 3.0, 0.25, true);
                    acc2 = 0.0;
                    ax0 = 0.0;
                    ay0 = 0.0;
                    cnt = 0;
                }
            }
            if cnt > 0 {
                self.emit_mass(ax0 / cnt as f32, ay0 / cnt as f32, acc2, 0.0, -10.0, 3.0, 0.25, true);
            }
            if nw < w.w - 16.0 {
                self.drop_icicles(w, 0.0, 0.0, 0.65);
            }
        }
        w.heights = nh_vec;
        w.x = nx;
        w.y = ny;
        w.w = nw;
        w.h = nh;
        w.origin = nx;
        rebuild_base(w);
        if w.icicles.is_empty() {
            self.init_icicle_slots(w);
        }
    }

    fn drop_all(&mut self, w: &mut WinState) {
        self.drop_icicles(w, w.vx, w.vy, 1.0);
        let n = w.heights.len();
        if n == 0 {
            return;
        }
        struct Slice {
            a: usize,
            b: usize,
            mass: f32,
            cx: f32,
            cy: f32,
            avg_h: f32,
        }
        let mut slices = Vec::with_capacity(n / 5 + 4);
        let min_span = if n > 600 { 6 } else { 4 };
        let max_span = if n > 600 { 18 } else { 13 };
        let mut i = 0;
        while i < n {
            let span = min_span + self.rng.range(max_span - min_span + 1);
            let j = (i + span).min(n);
            let mut m = 0.0f32;
            let mut sum_x = 0.0f32;
            let mut sum_y = 0.0f32;
            let mut max_h = 0.0f32;
            for k in i..j {
                if w.heights[k] <= 0.03 {
                    continue;
                }
                let cm = w.heights[k] * CELL;
                let cxw = w.origin + (k as f32 + 0.5) * CELL;
                m += cm;
                sum_x += cxw * cm;
                sum_y += (w.base_profile[k] - w.heights[k] * 0.5) * cm;
                if w.heights[k] > max_h {
                    max_h = w.heights[k];
                }
            }
            if m > 0.25 {
                slices.push(Slice {
                    a: i,
                    b: j,
                    mass: m,
                    cx: sum_x / m,
                    cy: sum_y / m,
                    avg_h: max_h,
                });
            }
            i = j;
        }
        for s in (1..slices.len()).rev() {
            let r = self.rng.range(s + 1);
            slices.swap(s, r);
        }

        let center_x = w.x + w.w * 0.5;
        let half_w = (w.w * 0.5).max(20.0);
        let wind_bias = (self.cur_wind * 0.35).clamp(-45.0, 45.0);

        for sl in slices {
            let rel = (sl.cx - center_x) / half_w;
            let dist_c = rel.abs();
            let cascade = dist_c * 0.16 + self.rng.frand(0.02, 0.10);
            let base_vx = rel * self.rng.frand(16.0, 52.0) + wind_bias + w.vx * 0.3 + self.rng.frand(-18.0, 18.0);
            let base_vy = self.rng.frand(-38.0, 22.0) + (1.0 - dist_c) * 42.0 + w.vy * 0.25;

            let mut rem = sl.mass;
            if rem > 5.5 {
                let slab_m = (rem * self.rng.frand(0.45, 0.72)).min(42.0);
                rem -= slab_m;
                let slab_r = (slab_m / (std::f32::consts::PI * 0.52)).sqrt().clamp(2.6, 6.2) * self.cfg.flake_size;
                let p = Particle {
                    x: sl.cx + self.rng.frand(-3.0, 3.0),
                    y: sl.cy + self.rng.frand(-2.0, 2.0),
                    vx: base_vx * self.rng.frand(0.75, 1.15),
                    vy: base_vy * self.rng.frand(0.7, 1.1),
                    r: slab_r,
                    m: slab_m,
                    ph: self.rng.frand(0.0, 6.283),
                    life: 1.0,
                    ptype: ParticleType::Clump,
                    layer: 1,
                    ignore: 0.22,
                    spin: if rel >= 0.0 { 1.0 } else { -1.0 } * self.rng.frand(1.8, 6.5),
                    break_in: cascade,
                };
                self.push_particle(p, true);
            }

            let span_px = (sl.b - sl.a) as f32 * CELL * 0.45;
            let mut sub = 0;
            while rem > 0.4 && sub < 6 {
                sub += 1;
                let r = self.rng.frand(1.3, 3.4) * self.cfg.flake_size;
                let m = rem.min(std::f32::consts::PI * r * r * 0.55);
                rem -= m;
                let pr = (m / (std::f32::consts::PI * 0.55)).sqrt();
                let p = Particle {
                    x: sl.cx + self.rng.frand(-span_px, span_px),
                    y: sl.cy + self.rng.frand(-sl.avg_h * 0.4, 2.0),
                    vx: base_vx + self.rng.frand(-38.0, 38.0),
                    vy: base_vy + self.rng.frand(-32.0, 38.0),
                    r: pr,
                    m,
                    ph: self.rng.frand(0.0, 6.283),
                    life: 1.0,
                    ptype: ParticleType::Clump,
                    layer: 1,
                    ignore: 0.22,
                    spin: self.rng.frand(-7.0, 7.0),
                    break_in: 0.0,
                };
                self.push_particle(p, true);
            }
            if sl.avg_h > 1.5 {
                let dust_n = if sl.avg_h > 8.0 { 2 } else { 1 };
                self.emit_dust_puff(sl.cx, sl.cy - sl.avg_h * 0.25, base_vx * 0.55, base_vy * 0.35, dust_n, span_px * 0.6, 0.2);
            }
        }
        w.heights.fill(0.0);
    }

    fn collide(&mut self, p: Particle, oy: f32) -> bool {
        let mut hit_key: Option<((bool, usize), usize, f32)> = None;
        for &key in &self.ztop {
            if let Some(w) = self.get_win(key) {
                if p.x < w.x || p.x >= w.x + w.w {
                    continue;
                }
                let i = ((p.x - w.origin) / CELL) as isize;
                if i < 0 || (i as usize) >= w.heights.len() {
                    continue;
                }
                let i = i as usize;
                let s = w.base_profile[i] - w.heights[i];
                if oy <= s + 1.0 && p.y >= s - p.r * 0.3 {
                    if self.occluded(key, p.x, s) {
                        continue;
                    }
                    hit_key = Some((key, i, s));
                    break;
                }
            }
        }
        let Some((key, i, s)) = hit_key else {
            return false;
        };
        let sp = (p.vx * p.vx + p.vy * p.vy).sqrt();
        let max_cap = self.cfg.max_cap;
        let top_lim = {
            let w = self.get_win(key).unwrap();
            let cxw = w.origin + (i as f32 + 0.5) * CELL;
            self.top_limit_at(cxw)
        };
        match p.ptype {
            ParticleType::Clump => {
                if sp > 200.0 {
                    if let Some(w) = self.get_win_mut(key) {
                        Self::deposit_static(w, i, p.m * 0.55, p.r, max_cap, top_lim);
                    }
                    let n = (3 + (p.m / 2.2) as i32).clamp(3, 10);
                    for _ in 0..n {
                        let d = Particle {
                            x: p.x + self.rng.frand(-2.0, 2.0),
                            y: s - 1.0,
                            vx: p.vx * 0.35 + self.rng.frand(-115.0, 115.0),
                            vy: -self.rng.frand(0.15, 0.45) * sp,
                            r: self.rng.frand(0.65, 1.5) * self.cfg.flake_size,
                            m: p.m * 0.45 / n as f32,
                            ph: self.rng.frand(0.0, 6.283),
                            life: self.rng.frand(0.45, 1.15),
                            ptype: ParticleType::Dust,
                            layer: 1,
                            ignore: 0.1,
                            spin: self.rng.frand(-2.0, 2.0),
                            break_in: 0.0,
                        };
                        self.push_particle(d, false);
                    }
                } else {
                    if let Some(w) = self.get_win_mut(key) {
                        Self::deposit_static(w, i, p.m * 0.85, p.r, max_cap, top_lim);
                    }
                    if sp > 55.0 || p.m > 1.8 {
                        let n = (2 + (p.m / 3.5) as usize).clamp(2, 5);
                        self.emit_dust_puff(p.x, s - 1.0, p.vx * 0.25, -(sp * 0.18).min(40.0), n, p.r * 0.9, 0.1);
                    }
                }
            }
            ParticleType::Shard => {
                self.emit_dust_puff(p.x, s - 1.0, p.vx * 0.2, -25.0, 3, 2.5, 0.1);
            }
            _ => {
                if let Some(w) = self.get_win_mut(key) {
                    Self::deposit_static(w, i, p.m, p.r, max_cap, top_lim);
                }
            }
        }
        true
    }

    fn deposit_static(w: &mut WinState, i: usize, mass: f32, r: f32, max_cap: f32, top_lim: f32) {
        let k = ((r / CELL).ceil() as isize).max(1);
        let mut wsum = 0.0f32;
        for d in -k..=k {
            wsum += 1.0 - (d.abs() as f32) / (k + 1) as f32;
        }
        for d in -k..=k {
            let j = i as isize + d;
            if j < 0 || (j as usize) >= w.heights.len() {
                continue;
            }
            let j = j as usize;
            let cap_lim = max_cap.min((w.base_profile[j] - top_lim).max(0.0));
            let add = mass * (1.0 - (d.abs() as f32) / (k + 1) as f32) / wsum / CELL;
            w.heights[j] = cap_lim.min(w.heights[j] + add);
        }
    }

    fn mon_bottom_at(&self, x: f32) -> (f32, bool) {
        let mut inside = false;
        let mut bottom = f32::MIN;
        for m in &self.mons {
            if x >= m.x && x < m.x + m.w && m.active() {
                inside = true;
                let b = m.y + m.h;
                if b > bottom {
                    bottom = b;
                }
            }
        }
        (bottom, inside)
    }

    fn spawn_flakes(&mut self, dt: f32) {
        if self.mons.is_empty() {
            return;
        }
        let mut total_area = 0.0f64;
        for m in &self.mons {
            if m.active() {
                total_area += m.w as f64 * m.h as f64;
            }
        }
        if total_area <= 0.0 {
            return;
        }
        let flake_budget = ((self.cfg.max_particles as f32 * 0.85) as usize).max(100);
        let mut live = vec![0usize; self.mons.len()];
        for p in &self.particles {
            if p.ptype != ParticleType::Flake {
                continue;
            }
            for (mi, m) in self.mons.iter().enumerate() {
                if m.active() && p.x >= m.x && p.x < m.x + m.w {
                    live[mi] += 1;
                    break;
                }
            }
        }
        let mons = self.mons.clone();
        for (i, m) in mons.iter().enumerate() {
            if !m.active() {
                continue;
            }
            let quota = ((flake_budget as f64 * (m.w as f64 * m.h as f64 / total_area)).round() as usize).max(50);
            if live[i] >= quota {
                continue;
            }
            let mut x0 = m.x - 60.0;
            let mut x1 = m.x + m.w + 60.0;
            for (j, mj) in mons.iter().enumerate() {
                if i == j || !mj.active() {
                    continue;
                }
                if ((mj.x + mj.w) - m.x).abs() < 2.0 {
                    x0 = m.x;
                }
                if (mj.x - (m.x + m.w)).abs() < 2.0 {
                    x1 = m.x + m.w;
                }
            }
            let expect = self.cfg.rate * (m.w * m.h / 1e6) * dt * 2.2;
            let mut n = expect as usize + if self.rng.frand(0.0, 1.0) < expect.fract() { 1 } else { 0 };
            n = n.min(quota - live[i]);
            for _ in 0..n {
                let u = self.rng.frand(0.0, 1.0);
                let layer = if u < 0.35 {
                    0
                } else if u < 0.88 {
                    1
                } else {
                    2
                };
                let r = self.cfg.flake_size
                    * match layer {
                        0 => self.rng.frand(0.55, 1.05),
                        1 => self.rng.frand(1.0, 1.85),
                        _ => self.rng.frand(1.6, 2.4),
                    };
                let p = Particle {
                    x: self.rng.frand(x0, x1),
                    y: m.y - self.rng.frand(5.0, 40.0),
                    vx: 0.0,
                    vy: 30.0,
                    r,
                    m: std::f32::consts::PI * r * r * 0.4,
                    ph: self.rng.frand(0.0, 6.283),
                    life: 1.0,
                    ptype: ParticleType::Flake,
                    layer,
                    ignore: 0.0,
                    spin: 0.0,
                    break_in: 0.0,
                };
                self.push_particle(p, false);
            }
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.time += dt as f64;
        let t = self.time as f32;
        self.spawn_flakes(dt);

        let gx = self.cfg.wind + self.cfg.gust * (0.6 * (t * 0.21).sin() + 0.4 * (t * 0.073 + 1.3).sin());
        self.cur_wind = gx;
        let mspeed = (self.mvx * self.mvx + self.mvy * self.mvy).sqrt();
        let mouse_on = self.cfg.mouse && self.cursor_valid;

        let mut count = self.particles.len();
        let mut idx = 0;
        while idx < count {
            let mut p = self.particles[idx];
            let oy = p.y;
            let (ax, ay) = curl_wind(p.x, p.y, t);
            let depth = match p.layer {
                0 => 0.55,
                1 => 1.0,
                _ => 1.5,
            };
            let mut airx = (gx + ax * 28.0 * self.cfg.turbulence) * depth;
            let mut airy = ay * 20.0 * self.cfg.turbulence * depth;

            if mouse_on && mspeed > 30.0 {
                let dx = p.x - self.cx;
                let dy = p.y - self.cy;
                let d2 = dx * dx + dy * dy;
                const R: f32 = 95.0;
                if d2 < R * R {
                    let d = d2.sqrt() + 1e-3;
                    let f = (1.0 - d / R) * (1.0 - d / R);
                    let sgn = if self.mvx * dy - self.mvy * dx > 0.0 { -1.0 } else { 1.0 };
                    let tx = -dy / d * sgn;
                    let ty = dx / d * sgn;
                    airx += (self.mvx * 0.55 + tx * mspeed * 0.4) * f;
                    airy += (self.mvy * 0.55 + ty * mspeed * 0.4) * f;
                    p.vx += self.mvx * 0.3 * f * dt * 6.0;
                    p.vy += self.mvy * 0.3 * f * dt * 6.0;
                }
            }

            let mut broke = false;
            match p.ptype {
                ParticleType::Flake => {
                    let vt = match p.layer {
                        0 => 28.0,
                        1 => 48.0,
                        _ => 95.0,
                    } + p.r * 6.0;
                    let k = (2.2 * dt).min(1.0);
                    p.vx += (airx - p.vx) * k;
                    p.vy += (vt + airy - p.vy) * k;
                    p.x += (p.vx + (p.ph + t * 1.6).sin() * 9.0 * depth) * dt;
                    p.y += p.vy * dt;
                }
                ParticleType::Clump => {
                    p.vy += 980.0 * dt;
                    p.vx += (airx - p.vx) * (0.5 * dt).min(1.0);
                    p.vy -= p.vy * (0.25 * dt).min(1.0);
                    p.x += p.vx * dt;
                    p.y += p.vy * dt;
                    p.ph += p.spin * dt;
                    if p.break_in > 0.0 {
                        p.break_in -= dt;
                        if p.break_in <= 0.0 {
                            let pieces = if p.m > 14.0 { 4 } else if p.m > 7.0 { 3 } else { 2 };
                            let mut rem = p.m;
                            for k in 0..pieces {
                                if rem <= 0.3 {
                                    break;
                                }
                                let share = if k == pieces - 1 { rem } else { rem * self.rng.frand(0.28, 0.52) };
                                rem -= share;
                                let pr = (share / (std::f32::consts::PI * 0.55))
                                    .sqrt()
                                    .clamp(1.1, 3.6 * self.cfg.flake_size);
                                let sub = Particle {
                                    x: p.x + self.rng.frand(-p.r, p.r),
                                    y: p.y + self.rng.frand(-p.r * 0.6, p.r * 0.6),
                                    vx: p.vx + self.rng.frand(-48.0, 48.0),
                                    vy: p.vy + self.rng.frand(-28.0, 24.0),
                                    r: pr,
                                    m: share,
                                    ph: self.rng.frand(0.0, 6.283),
                                    life: 1.0,
                                    ptype: ParticleType::Clump,
                                    layer: 1,
                                    ignore: p.ignore.max(0.0),
                                    spin: self.rng.frand(-7.5, 7.5),
                                    break_in: 0.0,
                                };
                                self.push_particle(sub, true);
                            }
                            self.emit_dust_puff(p.x, p.y, p.vx * 0.45, p.vy * 0.25, 2, p.r, 0.1);
                            broke = true;
                        }
                    }
                }
                ParticleType::Shard => {
                    p.vy += 1150.0 * dt;
                    p.vx += (airx - p.vx) * (0.2 * dt).min(1.0);
                    p.x += p.vx * dt;
                    p.y += p.vy * dt;
                    p.ph += p.spin * dt;
                    p.life -= dt * 0.6;
                }
                ParticleType::Dust => {
                    p.vy += 240.0 * dt;
                    p.vx += (airx - p.vx) * (2.8 * dt).min(1.0);
                    p.vy += (airy + 32.0 - p.vy) * (1.6 * dt).min(1.0);
                    p.x += p.vx * dt;
                    p.y += p.vy * dt;
                    p.ph += p.spin * dt;
                    p.life -= dt * 0.75;
                }
            }

            if broke {
                count -= 1;
                if idx < count {
                    self.particles[idx] = self.particles[count];
                }
                if count < self.particles.len() - 1 {
                    let last = self.particles.pop().unwrap();
                    self.particles[count] = last;
                } else {
                    self.particles.pop();
                }
                continue;
            }

            if p.ignore > 0.0 {
                p.ignore -= dt;
            }
            self.particles[idx] = p;

            let mut dead = p.life <= 0.0;
            if !dead && p.layer == 1 && p.ignore <= 0.0 && p.vy > -5.0 && self.collide(p, oy) {
                dead = true;
            }
            if !dead {
                let (bottom, inside) = self.mon_bottom_at(p.x);
                if !inside {
                    if p.x < self.world_min_x - 200.0 || p.x > self.world_max_x + 200.0 || p.y > self.world_max_y + 60.0 {
                        dead = true;
                    }
                } else if p.y >= bottom - 1.5 {
                    if p.ptype == ParticleType::Clump {
                        let n = (2 + (p.m / 3.2) as usize).clamp(2, 6);
                        self.emit_dust_puff(p.x, bottom - 2.0, p.vx * 0.25, -(p.vy.abs() * 0.14).min(45.0), n, p.r * 1.1, 0.1);
                    } else if p.ptype == ParticleType::Shard {
                        self.emit_dust_puff(p.x, bottom - 2.0, p.vx * 0.2, -25.0, 3, 2.5, 0.1);
                    }
                    dead = matches!(p.ptype, ParticleType::Clump | ParticleType::Shard) || p.y > bottom + 20.0;
                }
            }

            if dead {
                count -= 1;
                if idx < count {
                    self.particles[idx] = self.particles[count];
                }
                if count < self.particles.len() - 1 {
                    let last = self.particles.pop().unwrap();
                    self.particles[count] = last;
                } else {
                    self.particles.pop();
                }
            } else {
                idx += 1;
            }
        }

        // Update snowdrifts & icicles
        let ztop = self.ztop.clone();
        let tan_repose = (self.cfg.repose_deg * std::f32::consts::PI / 180.0).tan();
        let cfg = self.cfg.clone();
        let cx = self.cx;
        let cy = self.cy;
        let mvx = self.mvx;
        let mvy = self.mvy;

        for key in ztop {
            let mut emits: Vec<(f32, f32, f32, f32, f32, f32, f32)> = Vec::new();
            let mut dusts: Vec<(f32, f32, f32, f32, usize, f32, f32)> = Vec::new();
            let mut shards: Vec<Particle> = Vec::new();

            let (wx, wy, ww, wh, w_origin, w_rounding, n) = match self.get_win(key) {
                Some(w) => (w.x, w.y, w.w, w.h, w.origin, w.rounding, w.heights.len()),
                None => continue,
            };
            if n == 0 {
                continue;
            }
            let max_corner = w_rounding.min(wh * 0.5);

            // Mouse plowing
            if mouse_on
                && mspeed > 25.0
                && cx > wx - 30.0
                && cx < wx + ww + 30.0
                && cy > wy - cfg.max_cap - 30.0
                && cy < wy + max_corner + 12.0
            {
                const R: f32 = 26.0;
                let i0 = ((cx - R - w_origin) / CELL).max(0.0) as usize;
                let i1 = (((cx + R - w_origin) / CELL) as isize).clamp(0, n as isize - 1) as usize;
                let dir: isize = if mvx >= 0.0 { 1 } else { -1 };
                let (mut spray_m, mut spray_x, mut spray_y) = (0.0f32, 0.0f32, 0.0f32);
                let (mut spill_m, mut spill_x, mut spill_y) = (0.0f32, 0.0f32, 0.0f32);
                let mut plow_m = 0.0f32;

                for step_i in i0..=i1 {
                    let i = if dir > 0 { i1 - (step_i - i0) } else { step_i };
                    let cxw = w_origin + (i as f32 + 0.5) * CELL;
                    let (h_i, s) = {
                        let w = self.get_win(key).unwrap();
                        (w.heights[i], w.base_profile[i] - w.heights[i])
                    };
                    if h_i < 0.05 || cy < s - 12.0 || self.occluded(key, cxw, s) {
                        continue;
                    }
                    let f = 1.0 - (cxw - cx).abs() / R;
                    let resist = 0.45 + cfg.cohesion * 0.8;
                    let top_lim_j = self.top_limit_at(cxw);
                    if let Some(w) = self.get_win_mut(key) {
                        if mspeed > 850.0 {
                            let take = h_i.min(f * mspeed.min(2400.0) * dt * 0.024 / resist);
                            w.heights[i] -= take;
                            let cm = take * CELL;
                            spray_m += cm;
                            spray_x += cxw * cm;
                            spray_y += s * cm;
                        } else {
                            let depth_in = (cy - s + 6.0).max(0.0);
                            let take = h_i.min(depth_in * f * (mvx.abs() * dt * 0.07).min(1.0) / resist);
                            let j = i as isize + dir * (2 + (mvx.abs() / 320.0) as isize);
                            w.heights[i] -= take;
                            plow_m += take * CELL;
                            if j >= 0 && (j as usize) < n {
                                let j = j as usize;
                                let cap_lim = cfg.max_cap.min((w.base_profile[j] - top_lim_j).max(0.0));
                                let add = take.min((cap_lim - w.heights[j]).max(0.0));
                                w.heights[j] += add;
                                let over = (take - add) * CELL;
                                if over > 0.0 {
                                    let jxw = w_origin + (j as f32 + 0.5) * CELL;
                                    spill_m += over;
                                    spill_x += jxw * over;
                                    spill_y += (w.base_profile[j] - w.heights[j]) * over;
                                }
                            } else if dir < 0 {
                                w.shed_l += take * CELL;
                            } else {
                                w.shed_r += take * CELL;
                            }
                        }
                    }
                }
                if spray_m > 0.05 {
                    let sx = spray_x / spray_m;
                    let sy = spray_y / spray_m;
                    let lvx = (mvx * 0.40).clamp(-440.0, 440.0);
                    let lvy = (mvy * 0.22).clamp(-160.0, 30.0) - self.rng.frand(65.0, 195.0);
                    emits.push((sx, sy, spray_m.max(0.45), lvx, lvy, 5.0, 0.25));
                    dusts.push((sx, sy - 1.0, lvx * 0.55, lvy * 0.45, (2 + (spray_m * 0.4) as usize).clamp(2, 7), 8.0, 0.2));
                }
                if spill_m > 0.15 {
                    let sx = spill_x / spill_m;
                    let sy = spill_y / spill_m;
                    let lvx = (mvx * 0.35).clamp(-260.0, 260.0) + dir as f32 * 25.0;
                    emits.push((sx, sy, spill_m.max(0.45), lvx, -self.rng.frand(35.0, 105.0), 4.0, 0.22));
                } else if plow_m > 0.15 && self.rng.frand(0.0, 1.0) < (plow_m * 0.35).min(0.85) {
                    dusts.push((cx, cy - 2.0, (mvx * 0.35).clamp(-220.0, 220.0), -self.rng.frand(18.0, 65.0), 2, 6.0, 0.15));
                }
            }

            // Knock off icicles with fast swipe
            if mouse_on
                && cfg.icicles
                && mspeed > 420.0
                && cx > wx - 16.0
                && cx < wx + ww + 16.0
                && cy > wy - 8.0
                && cy < wy + max_corner + cfg.icicle_max_len + 10.0
            {
                let mut rng = self.rng;
                if let Some(w) = self.get_win_mut(key) {
                    for i in 0..w.icicles.len() {
                        let ic = w.icicles[i];
                        if ic.len < 2.8 {
                            continue;
                        }
                        let icx = icicle_world_x(w, &ic);
                        let icy = base_profile_at(w, icx);
                        if (cx - icx).abs() < 16.0 && cy >= icy - 6.0 && cy <= icy + ic.len + 8.0 {
                            shards.push(Particle {
                                x: icx,
                                y: icy + ic.len * 0.5,
                                vx: (mvx * 0.35).clamp(-320.0, 320.0),
                                vy: (mvy * 0.2).clamp(-80.0, 80.0),
                                r: (ic.len * 0.4).clamp(2.2, 7.0),
                                m: 0.2,
                                ph: rng.frand(-0.4, 0.4),
                                life: rng.frand(1.2, 2.4),
                                ptype: ParticleType::Shard,
                                layer: 1,
                                ignore: 0.25,
                                spin: rng.frand(-8.0, 8.0),
                                break_in: 0.0,
                            });
                            dusts.push((icx, icy + ic.len * 0.4, (mvx * 0.25).clamp(-200.0, 200.0), -25.0, 3, 4.0, 0.15));
                            w.icicles[i].len = 0.0;
                        }
                    }
                }
                self.rng = rng;
            }

            // Surface drift
            if cfg.drift > 0.01 && n >= 4 {
                let wind_mag = gx.abs();
                let thresh = 15.0 + cfg.cohesion * 18.0;
                if wind_mag > thresh {
                    let excess = (wind_mag - thresh) * cfg.drift;
                    let dir: isize = if gx >= 0.0 { 1 } else { -1 };
                    let move_frac = (excess * (0.0085 + 0.012 * (1.0 - cfg.cohesion)) * dt).clamp(0.0, 0.22);
                    let mut occ_flags = vec![false; n];
                    for i in 0..n {
                        let (cxw, s) = {
                            let w = self.get_win(key).unwrap();
                            (w.origin + (i as f32 + 0.5) * CELL, w.base_profile[i] - w.heights[i])
                        };
                        if s > 0.0 {
                            occ_flags[i] = self.occluded(key, cxw, s);
                        }
                    }
                    let top_lim_w = self.top_limit_at(wx + ww * 0.5);
                    if let Some(w) = self.get_win_mut(key) {
                        for step_i in 0..n {
                            let i = if dir > 0 { n - 1 - step_i } else { step_i };
                            let h = w.heights[i];
                            if h <= 1.2 || occ_flags[i] {
                                continue;
                            }
                            let loose = h - 1.0;
                            let take = (loose * 0.35).min(loose * move_frac);
                            if take <= 1e-4 {
                                continue;
                            }
                            w.heights[i] -= take;
                            let j = i as isize + dir;
                            if j >= 0 && (j as usize) < n {
                                let j = j as usize;
                                let cap_lim = cfg.max_cap.min((w.base_profile[j] - top_lim_w).max(0.0));
                                let added = take.min((cap_lim - w.heights[j]).max(0.0));
                                w.heights[j] += added;
                                let overflow = take - added;
                                if overflow > 0.0 {
                                    if dir > 0 {
                                        w.shed_r += overflow * CELL;
                                    } else {
                                        w.shed_l += overflow * CELL;
                                    }
                                }
                            } else if dir > 0 {
                                w.shed_r += take * CELL * 1.15;
                            } else {
                                w.shed_l += take * CELL * 1.15;
                            }
                        }
                    }
                }
            }

            // Relax repose angle
            if n >= 2 {
                let tan_r = tan_repose * CELL;
                if self.relax_delta.len() < n {
                    self.relax_delta.resize(n, 0.0);
                }
                let iters = if dt > 1.0 / 80.0 { 2 } else { 1 };
                let factor = (0.25 * (dt * 240.0 / iters as f32)).clamp(0.08, 0.42);
                let mut big = 0.0f32;
                let (mut l_emit, mut r_emit) = (None, None);
                let mut delta = std::mem::take(&mut self.relax_delta);
                if let Some(w) = self.get_win_mut(key) {
                    for _ in 0..iters {
                        delta[..n].fill(0.0);
                        for i in 0..(n - 1) {
                            let si = w.base_profile[i] - w.heights[i];
                            let sj = w.base_profile[i + 1] - w.heights[i + 1];
                            let diff = sj - si;
                            if diff > tan_r && w.heights[i] > 0.0 {
                                let m = (w.heights[i] * 0.5).min((diff - tan_r) * factor);
                                delta[i] -= m;
                                delta[i + 1] += m;
                                if m > big {
                                    big = m;
                                }
                            } else if -diff > tan_r && w.heights[i + 1] > 0.0 {
                                let m = (w.heights[i + 1] * 0.5).min((-diff - tan_r) * factor);
                                delta[i + 1] -= m;
                                delta[i] += m;
                                if m > big {
                                    big = m;
                                }
                            }
                        }
                        for i in 0..n {
                            w.heights[i] = (w.heights[i] + delta[i]).max(0.0);
                        }
                    }

                    let lip = 0.6 + cfg.cohesion * 1.6;
                    let thr = 3.0 * cfg.flake_size;
                    if w.heights[0] > lip {
                        w.shed_l += (w.heights[0] - lip) * CELL;
                        w.heights[0] = lip;
                    }
                    if w.shed_l > thr {
                        l_emit = Some((w.origin + 0.5 * CELL, w.base_profile[0], w.shed_l, w.vx));
                        w.shed_l = 0.0;
                    }
                    if w.heights[n - 1] > lip {
                        w.shed_r += (w.heights[n - 1] - lip) * CELL;
                        w.heights[n - 1] = lip;
                    }
                    if w.shed_r > thr {
                        r_emit = Some((w.origin + (n as f32 - 0.5) * CELL, w.base_profile[n - 1], w.shed_r, w.vx));
                        w.shed_r = 0.0;
                    }
                }
                self.relax_delta = delta;
                if let Some((ex, ey, acc, wvx)) = l_emit {
                    if !self.occluded(key, ex, ey) {
                        let evx = -self.rng.frand(10.0, 35.0) + wvx * 0.3 + gx * 0.25;
                        let evy = self.rng.frand(-5.0, 15.0);
                        emits.push((ex - 2.0, ey - 1.0, acc, evx, evy, 1.5, 0.15));
                    }
                }
                if let Some((ex, ey, acc, wvx)) = r_emit {
                    if !self.occluded(key, ex, ey) {
                        let evx = self.rng.frand(10.0, 35.0) + wvx * 0.3 + gx * 0.25;
                        let evy = self.rng.frand(-5.0, 15.0);
                        emits.push((ex + 2.0, ey - 1.0, acc, evx, evy, 1.5, 0.15));
                    }
                }
                if big > 0.6 && self.rng.frand(0.0, 1.0) < 0.3 {
                    let idx = self.rng.range(n);
                    if let Some(w) = self.get_win(key) {
                        dusts.push((
                            w.origin + idx as f32 * CELL,
                            w.base_profile[idx] - w.heights[idx] - 1.0,
                            self.rng.frand(-40.0, 40.0),
                            -self.rng.frand(10.0, 50.0),
                            1,
                            0.5,
                            0.0,
                        ));
                    }
                }
            }

            // Update icicles
            if cfg.icicles {
                let ic_count = self.get_win(key).map(|w| w.icicles.len()).unwrap_or(0);
                for i in 0..ic_count {
                    let (wx_ic, wy_ic, local_h, cur_len, max_len) = {
                        let w = self.get_win(key).unwrap();
                        let ic = w.icicles[i];
                        let wx_ic = icicle_world_x(w, &ic);
                        let col = ((wx_ic - w.origin) / CELL) as isize;
                        if col < 0 || (col as usize) >= w.heights.len() {
                            continue;
                        }
                        let col = col as usize;
                        let c0 = col.saturating_sub(3);
                        let c1 = (col + 3).min(w.heights.len() - 1);
                        let mut lh = 0.0f32;
                        for c in c0..=c1 {
                            if w.heights[c] > lh {
                                lh = w.heights[c];
                            }
                        }
                        (wx_ic, w.base_profile[col], lh, ic.len, ic.max_len)
                    };
                    if local_h > 5.2 && !self.occluded(key, wx_ic, wy_ic + 2.0) {
                        let target = max_len.min(cfg.icicle_max_len * ((local_h - 4.0) / 14.0).clamp(0.2, 1.0));
                        if cur_len < target {
                            if let Some(w) = self.get_win_mut(key) {
                                w.icicles[i].len = target.min(
                                    cur_len + (0.28 + 0.22 * (local_h / cfg.max_cap.max(1.0))) * dt,
                                );
                            }
                        }
                    } else if local_h < 1.5 && cur_len > 0.0 {
                        if let Some(w) = self.get_win_mut(key) {
                            w.icicles[i].len = (cur_len - 0.55 * dt).max(0.0);
                        }
                    }
                }
            }

            for (x, y, m, vx, vy, spread, ign) in emits {
                self.emit_mass(x, y, m, vx, vy, spread, ign, true);
            }
            for (x, y, vx, vy, cnt, spread, ign) in dusts {
                self.emit_dust_puff(x, y, vx, vy, cnt, spread, ign);
            }
            for sh in shards {
                self.push_particle(sh, true);
            }
        }
    }
}
