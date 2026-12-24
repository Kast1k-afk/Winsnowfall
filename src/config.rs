use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone)]
pub struct Config {
    pub ignored_windows: Vec<String>,
    pub rate: f32,
    pub wind: f32,
    pub gust: f32,
    pub turbulence: f32,
    pub repose_deg: f32,
    pub cohesion: f32,
    pub flake_size: f32,
    pub max_cap: f32,
    pub top_margin: f32, // < 0 => auto per monitor
    pub max_particles: usize,
    pub fps: u32,
    pub mouse: bool,
    pub snow_in_windows: bool,
    pub taskbar_snow: bool,
    pub dark_theme: bool,

    pub icicles: bool,
    pub icicle_max_len: f32,
    pub drift: f32,
    pub tint_warmth: f32,
    pub crest_glint: f32,

    pub top: [f32; 3],
    pub mid: [f32; 3],
    pub shadow: [f32; 3],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ignored_windows: Vec::new(),
            rate: 190.0,
            wind: 14.0,
            gust: 30.0,
            turbulence: 1.0,
            repose_deg: 33.0,
            cohesion: 0.55,
            flake_size: 1.0,
            max_cap: 24.0,
            top_margin: -1.0,
            max_particles: 6000,
            fps: 120,
            mouse: true,
            snow_in_windows: true,
            taskbar_snow: true,
            dark_theme: true,

            icicles: true,
            icicle_max_len: 22.0,
            drift: 1.0,
            tint_warmth: 0.15,
            crest_glint: 0.65,

            top: [1.0, 0.914, 0.953],
            mid: [1.0, 1.0, 1.0],
            shadow: [0.863, 0.933, 1.0],
        }
    }
}

pub fn config_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        let p = PathBuf::from(appdata).join("winsnowfall").join("winsnowfall.conf");
        if p.exists() {
            return p;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("winsnowfall.conf");
            if p.exists() {
                return p;
            }
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("winsnowfall").join("winsnowfall.conf");
    }
    PathBuf::from("winsnowfall.conf")
}

pub fn file_mtime(path: &PathBuf) -> Option<SystemTime> {
    fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

fn parse_bool(v: &str) -> bool {
    matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on")
}

pub fn parse_hex(s: &str) -> Option<[f32; 3]> {
    let h = s.strip_prefix('#').unwrap_or(s);
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([
        ((v >> 16) & 255) as f32 / 255.0,
        ((v >> 8) & 255) as f32 / 255.0,
        (v & 255) as f32 / 255.0,
    ])
}

pub fn format_hex(c: [f32; 3]) -> String {
    let r = (c[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let g = (c[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let b = (c[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    format!("#{:02X}{:02X}{:02X}", r, g, b)
}

impl Config {
    pub fn load(path: &PathBuf) -> Self {
        let mut c = Self::default();
        let Ok(content) = fs::read_to_string(path) else {
            return c;
        };
        for raw in content.lines() {
            let line = match raw.find(';') {
                Some(i) => &raw[..i],
                None => raw,
            };
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            if k.is_empty() || v.is_empty() {
                continue;
            }
            if k == "ignore_windows" || k == "ignore_layers" {
                for part in v.split(',') {
                    let rule = part.trim();
                    if rule.is_empty() || rule == "*" {
                        continue;
                    }
                    if let Some(star) = rule.find('*') {
                        if star != rule.len() - 1 {
                            continue;
                        }
                    }
                    c.ignored_windows.push(rule.to_string());
                }
                continue;
            }
            let fv = v.parse::<f32>().unwrap_or(0.0);
            let iv = v.parse::<i32>().unwrap_or(0);
            match k.as_str() {
                "rate" => c.rate = fv.clamp(0.0, 2000.0),
                "wind" => c.wind = fv.clamp(-300.0, 300.0),
                "gust" => c.gust = fv.clamp(0.0, 300.0),
                "turbulence" => c.turbulence = fv.clamp(0.0, 4.0),
                "repose_deg" => c.repose_deg = fv.clamp(10.0, 60.0),
                "cohesion" => c.cohesion = fv.clamp(0.0, 1.0),
                "flake_size" => c.flake_size = fv.clamp(0.3, 4.0),
                "max_cap" => c.max_cap = fv.clamp(4.0, 300.0),
                "top_margin" => {
                    c.top_margin = if v.eq_ignore_ascii_case("auto") || fv < 0.0 {
                        -1.0
                    } else {
                        fv.clamp(0.0, 300.0)
                    }
                }
                "max_particles" => c.max_particles = iv.clamp(200, 50000) as usize,
                "fps" => c.fps = iv.clamp(15, 240) as u32,
                "mouse" => c.mouse = parse_bool(v),
                "snow_in_windows" => c.snow_in_windows = parse_bool(v),
                "taskbar_snow" => c.taskbar_snow = parse_bool(v),
                "dark_theme" => c.dark_theme = parse_bool(v),
                "ui_theme" => c.dark_theme = !v.eq_ignore_ascii_case("light"),
                "icicles" => c.icicles = parse_bool(v),
                "icicle_max_len" => c.icicle_max_len = fv.clamp(6.0, 60.0),
                "drift" => c.drift = fv.clamp(0.0, 2.5),
                "tint_warmth" => c.tint_warmth = fv.clamp(-1.0, 1.0),
                "crest_glint" => c.crest_glint = fv.clamp(0.0, 2.0),
                "color_top" => {
                    if let Some(col) = parse_hex(v) {
                        c.top = col;
                    }
                }
                "color_mid" => {
                    if let Some(col) = parse_hex(v) {
                        c.mid = col;
                    }
                }
                "color_shadow" => {
                    if let Some(col) = parse_hex(v) {
                        c.shadow = col;
                    }
                }
                _ => {}
            }
        }
        c
    }

    pub fn save(&self, path: &PathBuf) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let top_margin_str = if self.top_margin < 0.0 {
            "auto".to_string()
        } else {
            format!("{:.0}", self.top_margin)
        };
        let ignore_line = if self.ignored_windows.is_empty() {
            "; ignore_windows = MyOverlay*, SomeClass".to_string()
        } else {
            format!("ignore_windows = {}", self.ignored_windows.join(", "))
        };
        let body = format!(
            "; winsnowfall.conf — настройки применяются на лету\n\
rate            = {:.0}      ; снежинок/с на мегапиксель\n\
max_particles   = {}       ; лимит частиц (200..50000)\n\
flake_size      = {:.2}     ; масштаб частиц и комков\n\
fps             = {}        ; целевая частота кадров (15..240)\n\
snow_in_windows = {}     ; true = поверх окон, false = только за окнами (на рабочем столе)\n\
taskbar_snow    = {}     ; накопление снега на нижней панели задач\n\
mouse           = {}     ; взаимодействие с курсором\n\
ui_theme        = {}     ; тема меню настроек (dark / light)\n\
\n\
; --- Ветер и сугробы ---\n\
wind            = {:.0}       ; базовый ветер px/s (минус = влево)\n\
gust            = {:.0}       ; амплитуда порывов ветра\n\
turbulence      = {:.2}     ; curl-шум воздуха\n\
drift           = {:.2}     ; сила позёмки (0..2.5)\n\
repose_deg      = {:.0}       ; угол естественного откоса сугроба\n\
cohesion        = {:.2}     ; сцепление снега 0..1\n\
max_cap         = {:.0}       ; макс. высота сугроба, px\n\
top_margin      = {}     ; auto = авто по панели задач сверху, либо число px\n\
\n\
; --- Сосульки и свет ---\n\
icicles         = {}     ; полупрозрачные сосульки вдоль краёв окон\n\
icicle_max_len  = {:.0}       ; макс. длина сосулек, px (6..60)\n\
tint_warmth     = {:.2}     ; оттенок света (-1 холод .. +1 тепло)\n\
crest_glint     = {:.2}     ; блик на гребнях сугробов (0..2.0)\n\
\n\
; --- Палитра ---\n\
color_top       = {}  ; тёплый верх\n\
color_mid       = {}  ; основной цвет снега\n\
color_shadow    = {}  ; холодная полутень\n\
\n\
; Игнорируемые классы окон Win32 (поддерживается префикс с *)\n\
{}\n",
            self.rate,
            self.max_particles,
            self.flake_size,
            self.fps,
            self.snow_in_windows,
            self.taskbar_snow,
            self.mouse,
            if self.dark_theme { "dark" } else { "light" },
            self.wind,
            self.gust,
            self.turbulence,
            self.drift,
            self.repose_deg,
            self.cohesion,
            self.max_cap,
            top_margin_str,
            self.icicles,
            self.icicle_max_len,
            self.tint_warmth,
            self.crest_glint,
            format_hex(self.top),
            format_hex(self.mid),
            format_hex(self.shadow),
            ignore_line
        );
        fs::write(path, body)
    }

    pub fn apply_preset(&mut self, name: &str) {
        match name {
            "light" => {
                self.rate = 80.0;
                self.max_particles = 2500;
                self.flake_size = 0.85;
                self.wind = 8.0;
                self.gust = 15.0;
                self.drift = 0.5;
                self.max_cap = 16.0;
                self.fps = 60;
                self.mouse = false;
            }
            "medium" => {
                let d = Self::default();
                self.rate = d.rate;
                self.max_particles = d.max_particles;
                self.flake_size = d.flake_size;
                self.wind = d.wind;
                self.gust = d.gust;
                self.drift = d.drift;
                self.max_cap = d.max_cap;
                self.fps = d.fps;
                self.mouse = true;
            }
            "blizzard" => {
                self.rate = 520.0;
                self.max_particles = 14000;
                self.flake_size = 1.15;
                self.wind = 48.0;
                self.gust = 85.0;
                self.drift = 2.0;
                self.max_cap = 36.0;
                self.fps = 120;
                self.mouse = true;
            }
            _ => {}
        }
    }
}
