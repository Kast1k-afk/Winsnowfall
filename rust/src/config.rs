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

fn parse_hex(s: &str) -> Option<[f32; 3]> {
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
}
