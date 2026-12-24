use crate::sim::{base_profile_at, icicle_world_x, MonitorState, ParticleType, Simulation, WinState, CELL};

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn hash21(px: f32, py: f32) -> f32 {
    let mut x = (px * 123.34).fract();
    let mut y = (py * 456.21).fract();
    if x < 0.0 { x += 1.0; }
    if y < 0.0 { y += 1.0; }
    let d = x * (x + 45.32) + y * (y + 45.32);
    x += d;
    y += d;
    let r = (x * y).fract();
    if r < 0.0 { r + 1.0 } else { r }
}

pub struct Renderer {
    noise_lut: Box<[f32; 256 * 256]>,
    top: Vec<f32>,
    hs: Vec<f32>,
    occ: Vec<bool>,
    dist_occ: Vec<i32>,
}

impl Renderer {
    pub fn new() -> Self {
        let mut lut = Box::new([0.0f32; 256 * 256]);
        for y in 0..256 {
            for x in 0..256 {
                lut[(y << 8) | x] = hash21(x as f32, y as f32);
            }
        }
        Self {
            noise_lut: lut,
            top: Vec::new(),
            hs: Vec::new(),
            occ: Vec::new(),
            dist_occ: Vec::new(),
        }
    }

    #[inline]
    fn vnoise(&self, px: f32, py: f32) -> f32 {
        let flx = px.floor();
        let fly = py.floor();
        let ix = (flx as i32) & 255;
        let iy = (fly as i32) & 255;
        let ix1 = (ix + 1) & 255;
        let iy1 = (iy + 1) & 255;
        let fx = px - flx;
        let fy = py - fly;
        let ux = fx * fx * (3.0 - 2.0 * fx);
        let uy = fy * fy * (3.0 - 2.0 * fy);
        let r0 = (iy << 8) as usize;
        let r1 = (iy1 << 8) as usize;
        let a = self.noise_lut[r0 | ix as usize];
        let b = self.noise_lut[r0 | ix1 as usize];
        let c = self.noise_lut[r1 | ix as usize];
        let d = self.noise_lut[r1 | ix1 as usize];
        let ab = a + (b - a) * ux;
        ab + ((c + (d - c) * ux) - ab) * uy
    }

    #[inline]
    fn blend_premul(dst: &mut u32, r: f32, g: f32, b: f32, a: f32) {
        let existing = *dst;
        let inv_a = 1.0 - a;

        let src_b = (b * a).clamp(0.0, 1.0) * 255.0;
        let src_g = (g * a).clamp(0.0, 1.0) * 255.0;
        let src_r = (r * a).clamp(0.0, 1.0) * 255.0;
        let src_a = a.clamp(0.0, 1.0) * 255.0;

        if existing == 0 {
            let ib = (src_b + 0.5) as u32;
            let ig = (src_g + 0.5) as u32;
            let ir = (src_r + 0.5) as u32;
            let ia = (src_a + 0.5) as u32;
            *dst = (ia << 24) | (ir << 16) | (ig << 8) | ib;
            return;
        }

        let db = (existing & 0xFF) as f32;
        let dg = ((existing >> 8) & 0xFF) as f32;
        let dr = ((existing >> 16) & 0xFF) as f32;
        let da = ((existing >> 24) & 0xFF) as f32;

        let ob = (src_b + db * inv_a + 0.5).clamp(0.0, 255.0) as u32;
        let og = (src_g + dg * inv_a + 0.5).clamp(0.0, 255.0) as u32;
        let or_ = (src_r + dr * inv_a + 0.5).clamp(0.0, 255.0) as u32;
        let oa = (src_a + da * inv_a + 0.5).clamp(0.0, 255.0) as u32;
        *dst = (oa << 24) | (or_ << 16) | (og << 8) | ob;
    }

    pub fn render_monitor(&mut self, pixels: &mut [u32], width: usize, height: usize, sim: &Simulation, mon: &MonitorState) {
        pixels.fill(0);
        if !mon.active() {
            return;
        }
        let cfg = &sim.cfg;
        let ox = mon.x;
        let oy = mon.y;
        let time = sim.time as f32;
        let warmth = cfg.tint_warmth;
        let glint = cfg.crest_glint;

        let (warm_r, warm_g, warm_b) = if warmth >= 0.0 {
            let k = warmth * 0.45;
            (1.0, 1.0 - 0.05 * k, 1.0 - 0.13 * k)
        } else {
            let k = -warmth * 0.45;
            (1.0 - 0.13 * k, 1.0 - 0.04 * k, 1.0)
        };

        // Layer 0 (distant flakes)
        self.draw_particle_layer(pixels, width, height, sim, ox, oy, 0, warm_r, warm_g, warm_b);

        // Snowdrift caps & icicles (bottom-to-top z-order)
        for &key in sim.ztop.iter().rev() {
            let Some(w) = sim.get_win(key) else { continue };
            if w.x > ox + width as f32
                || w.x + w.w < ox
                || w.y - cfg.max_cap > oy + height as f32
                || w.y + cfg.icicle_max_len < oy - 2.0
            {
                continue;
            }
            self.draw_icicles(pixels, width, height, sim, key, w, ox, oy, time, warmth, glint);
            self.draw_snow_cap(pixels, width, height, sim, key, w, ox, oy, time, warmth, glint);
        }

        // Layer 1 & 2
        self.draw_particle_layer(pixels, width, height, sim, ox, oy, 1, warm_r, warm_g, warm_b);
        self.draw_particle_layer(pixels, width, height, sim, ox, oy, 2, warm_r, warm_g, warm_b);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_particle_layer(
        &self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        sim: &Simulation,
        ox: f32,
        oy: f32,
        target_layer: u8,
        warm_r: f32,
        warm_g: f32,
        warm_b: f32,
    ) {
        let cfg = &sim.cfg;
        let [top_r, top_g, top_b] = cfg.top;
        let [mid_r, mid_g, mid_b] = cfg.mid;
        let [sh_r, sh_g, sh_b] = cfg.shadow;

        for p in &sim.particles {
            if p.layer != target_layer {
                continue;
            }
            if !cfg.snow_in_windows && p.ptype == ParticleType::Flake && sim.inside_any_window(p.x, p.y) {
                continue;
            }
            let sx = p.x - ox;
            let sy = p.y - oy;

            let (soft, alpha, size, tint) = match p.ptype {
                ParticleType::Clump => (0.35, 0.96, p.r * 2.6, 0.35),
                ParticleType::Dust => (0.8, 0.62 * p.life.clamp(0.0, 1.0), p.r * 3.1, 0.55),
                ParticleType::Shard => (0.25, 0.85 * p.life.clamp(0.0, 1.0), p.r * 2.5, 0.5),
                ParticleType::Flake => match p.layer {
                    0 => (0.6, 0.48, p.r * 2.2, 0.25),
                    2 => (0.55, 0.82, p.r * 2.3, 0.7),
                    _ => (0.5, 0.9, p.r * 2.2, 0.6 + 0.25 * p.ph.sin()),
                },
            };

            let half = (size * 0.5).max(0.5);
            let x0 = (sx - half).floor().max(0.0) as isize;
            let x1 = (sx + half).ceil().min(width as f32 - 1.0) as isize;
            let y0 = (sy - half).floor().max(0.0) as isize;
            let y1 = (sy + half).ceil().min(height as f32 - 1.0) as isize;
            if x0 > x1 || y0 > y1 {
                continue;
            }

            let t_amt = (tint - 0.5).abs() * 2.0;
            let (tr, tg, tb) = if tint < 0.5 {
                (sh_r, sh_g, sh_b)
            } else {
                (top_r, top_g, top_b)
            };
            let base_r = (mid_r + (tr - mid_r) * t_amt) * warm_r;
            let base_g = (mid_g + (tg - mid_g) * t_amt) * warm_g;
            let base_b = (mid_b + (tb - mid_b) * t_amt) * warm_b;
            let inv_half = 1.0 / half;
            let ph = p.ph;

            match p.ptype {
                ParticleType::Flake => {
                    let e0 = 1.0 - soft;
                    for py in y0..=y1 {
                        let qy = (py as f32 + 0.5 - sy) * inv_half;
                        let qy2 = qy * qy;
                        let row = py as usize * width;
                        for px in x0..=x1 {
                            let qx = (px as f32 + 0.5 - sx) * inv_half;
                            let d2 = qx * qx + qy2;
                            if d2 >= 1.0 {
                                continue;
                            }
                            let d = d2.sqrt();
                            let a = (1.0 - smoothstep(e0, 1.0, d)) * alpha;
                            if a <= 0.004 {
                                continue;
                            }
                            let shade = 1.0 - 0.1 * qy - 0.06 * d;
                            Self::blend_premul(&mut pixels[row + px as usize], base_r * shade, base_g * shade, base_b * shade, a);
                        }
                    }
                }
                ParticleType::Clump => {
                    let cos_p = ph.cos();
                    let sin_p = ph.sin();
                    let sx_seed = (ph * 1.73).fract().abs() * 19.0;
                    let sy_seed = (ph * 3.11).fract().abs() * 19.0;
                    let (sdr, sdg, sdb) = (sh_r * 0.86, sh_g * 0.86, sh_b * 0.86);
                    for py in y0..=y1 {
                        let qy = (py as f32 + 0.5 - sy) * inv_half;
                        let qy2 = qy * qy;
                        let row = py as usize * width;
                        for px in x0..=x1 {
                            let qx = (px as f32 + 0.5 - sx) * inv_half;
                            let d2 = qx * qx + qy2;
                            if d2 > 1.05 {
                                continue;
                            }
                            let d = d2.sqrt();
                            let rqx = cos_p * qx - sin_p * qy;
                            let rqy = sin_p * qx + cos_p * qy;
                            let n1 = self.vnoise(rqx * 2.4 + sx_seed, rqy * 2.4 + sy_seed);
                            let n2 = self.vnoise(rqx * 5.2 - sx_seed * 0.7, rqy * 5.2 - sy_seed * 0.7);
                            let edge = 0.74 + 0.28 * (n1 - 0.5) + 0.16 * (n2 - 0.5);
                            let a = (1.0 - smoothstep(edge - 0.18, edge + 0.05, d)) * alpha;
                            if a <= 0.004 {
                                continue;
                            }
                            let lit = (0.62 - 0.44 * qy - 0.14 * qx + 0.28 * (n1 - 0.5)).clamp(0.0, 1.0);
                            let f2 = 0.94 + 0.12 * n2;
                            Self::blend_premul(
                                &mut pixels[row + px as usize],
                                sdr + (base_r * f2 - sdr) * lit,
                                sdg + (base_g * f2 - sdg) * lit,
                                sdb + (base_b * f2 - sdb) * lit,
                                a,
                            );
                        }
                    }
                }
                ParticleType::Dust => {
                    let dr = (mid_r + (top_r - mid_r) * 0.35) * warm_r;
                    let dg = (mid_g + (top_g - mid_g) * 0.35) * warm_g;
                    let db = (mid_b + (top_b - mid_b) * 0.35) * warm_b;
                    for py in y0..=y1 {
                        let qy = (py as f32 + 0.5 - sy) * inv_half;
                        let qy2 = qy * qy;
                        let row = py as usize * width;
                        for px in x0..=x1 {
                            let qx = (px as f32 + 0.5 - sx) * inv_half;
                            let d2 = qx * qx + qy2;
                            if d2 >= 1.0 {
                                continue;
                            }
                            let d = d2.sqrt();
                            let n = self.vnoise(qx * 2.2 + ph * 3.1, qy * 2.2 + ph * 1.7);
                            let inv = 1.0 - d;
                            let a = inv * inv * (0.72 + 0.28 * n) * alpha;
                            if a <= 0.004 {
                                continue;
                            }
                            Self::blend_premul(&mut pixels[row + px as usize], dr, dg, db, a);
                        }
                    }
                }
                ParticleType::Shard => {
                    let cos_p = ph.cos();
                    let sin_p = ph.sin();
                    for py in y0..=y1 {
                        let qy = (py as f32 + 0.5 - sy) * inv_half;
                        let row = py as usize * width;
                        for px in x0..=x1 {
                            let qx = (px as f32 + 0.5 - sx) * inv_half;
                            let rqx = cos_p * qx - sin_p * qy;
                            let rqy = sin_p * qx + cos_p * qy;
                            let sh = 1.0 - smoothstep(0.65, 1.0, rqx.abs() * 3.4 + rqy.abs() * 1.05 * 0.45);
                            let a = sh * 0.78 * alpha;
                            if a <= 0.004 {
                                continue;
                            }
                            let spec = smoothstep(0.0, 0.35, rqx) * (1.0 - smoothstep(0.15, 0.6, (rqx - 0.1).abs()));
                            let t_spec = 0.35 + spec * 0.65;
                            Self::blend_premul(
                                &mut pixels[row + px as usize],
                                (0.76 + 0.24 * t_spec) * warm_r,
                                (0.92 + 0.08 * t_spec) * warm_g,
                                warm_b,
                                a,
                            );
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_snow_cap(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        sim: &Simulation,
        key: (bool, usize),
        w: &WinState,
        ox: f32,
        oy: f32,
        time: f32,
        warmth: f32,
        glint: f32,
    ) {
        let n = w.heights.len();
        if n < 2 {
            return;
        }
        if self.top.len() < n {
            self.top.resize(n, 0.0);
            self.hs.resize(n, 0.0);
            self.occ.resize(n, false);
            self.dist_occ.resize(n, 0);
        }

        let cfg = &sim.cfg;
        for i in 0..n {
            let a = w.heights[i.saturating_sub(1)];
            let b = w.heights[i];
            let c = w.heights[(i + 1).min(n - 1)];
            let h = (a + 2.0 * b + c) * 0.25;
            let cxw = w.origin + (i as f32 + 0.5) * CELL;
            let relief = (self.vnoise(cxw * 0.09, w.seed) - 0.5) * h.min(4.0) * 0.7
                + (self.vnoise(cxw * 0.33, w.seed + 9.0) - 0.5) * h.min(2.0) * 0.4;
            let cap_lim = (w.base_profile[i] - sim.top_limit_at(cxw)).max(0.0);
            self.hs[i] = cap_lim.min((h + relief).max(0.0));
            let t_y = w.base_profile[i] - self.hs[i];
            self.occ[i] = sim.occluded(key, cxw, t_y + 0.5);
        }

        const TAPER: i32 = 7;
        let mut d = TAPER + 2;
        for i in 0..n {
            d = if self.occ[i] { 0 } else { (d + 1).min(TAPER + 2) };
            self.dist_occ[i] = d;
        }
        d = TAPER + 2;
        for i in (0..n).rev() {
            d = if self.occ[i] { 0 } else { (d + 1).min(TAPER + 2) };
            if d < self.dist_occ[i] {
                self.dist_occ[i] = d;
            }
        }
        for i in 0..n {
            if self.occ[i] {
                self.hs[i] = 0.0;
            } else if self.dist_occ[i] <= TAPER {
                let u = self.dist_occ[i] as f32 / (TAPER + 1) as f32;
                self.hs[i] *= u * u * (3.0 - 2.0 * u);
            }
            self.top[i] = w.base_profile[i] - self.hs[i];
        }

        let top_r = if warmth >= 0.0 { cfg.top[0] + (1.0 - cfg.top[0]) * warmth * 0.55 } else { cfg.top[0] + (0.84 - cfg.top[0]) * (-warmth) * 0.55 };
        let top_g = if warmth >= 0.0 { cfg.top[1] + (0.94 - cfg.top[1]) * warmth * 0.55 } else { cfg.top[1] + (0.95 - cfg.top[1]) * (-warmth) * 0.55 };
        let top_b = if warmth >= 0.0 { cfg.top[2] + (0.84 - cfg.top[2]) * warmth * 0.55 } else { cfg.top[2] + (1.0 - cfg.top[2]) * (-warmth) * 0.55 };

        let sh_r = if warmth >= 0.0 { cfg.shadow[0] + (0.84 - cfg.shadow[0]) * warmth * 0.25 } else { cfg.shadow[0] + (0.75 - cfg.shadow[0]) * (-warmth) * 0.35 };
        let sh_g = if warmth >= 0.0 { cfg.shadow[1] + (0.89 - cfg.shadow[1]) * warmth * 0.25 } else { cfg.shadow[1] + (0.88 - cfg.shadow[1]) * (-warmth) * 0.35 };
        let sh_b = if warmth >= 0.0 { cfg.shadow[2] + (0.98 - cfg.shadow[2]) * warmth * 0.25 } else { cfg.shadow[2] + (1.0 - cfg.shadow[2]) * (-warmth) * 0.35 };

        let gl_r = if warmth >= 0.0 { 1.0 } else { 1.0 + (0.86 - 1.0) * (-warmth) * 0.65 };
        let gl_g = if warmth >= 0.0 { 0.98 + (0.94 - 0.98) * warmth * 0.65 } else { 0.98 + (0.97 - 0.98) * (-warmth) * 0.65 };
        let gl_b = if warmth >= 0.0 { 0.99 + (0.82 - 0.99) * warmth * 0.65 } else { 0.99 + (1.0 - 0.99) * (-warmth) * 0.65 };

        let sx_start = (w.x - ox).floor().max(0.0) as isize;
        let sx_end = (w.x + w.w - ox).ceil().min(width as f32 - 1.0) as isize;

        for sx in sx_start..=sx_end {
            let wx = sx as f32 + ox + 0.5;
            let fcol = (wx - w.origin) / CELL - 0.5;
            let i0 = fcol.floor() as isize;
            if i0 < 0 || (i0 as usize) >= n - 1 {
                continue;
            }
            let i0 = i0 as usize;
            if self.occ[i0] && self.occ[i0 + 1] {
                continue;
            }
            let frac = fcol - i0 as f32;
            let h = self.hs[i0] + (self.hs[i0 + 1] - self.hs[i0]) * frac;
            if h <= 0.15 {
                continue;
            }
            let top_y = self.top[i0] + (self.top[i0 + 1] - self.top[i0]) * frac;
            let base_y = w.base_profile[i0] + (w.base_profile[i0 + 1] - w.base_profile[i0]) * frac;

            let y0 = (top_y - 1.4 - oy).floor().max(0.0) as isize;
            let y1 = (base_y - oy).ceil().min(height as f32 - 1.0) as isize;
            if y0 > y1 {
                continue;
            }
            let inv_h = 1.0 / h.max(1.0);
            let h_fade = smoothstep(0.15, 1.2, h);

            for sy in y0..=y1 {
                let wy = sy as f32 + oy + 0.5;
                let v_d = wy - top_y;
                let t = (v_d * inv_h).clamp(0.0, 1.0);
                let micro = self.vnoise(wx * 0.16, wy * 0.16) * 0.55
                    + self.vnoise(wx * 0.5, wy * 0.5) * 0.30
                    + self.vnoise(wx * 1.3, wy * 1.3) * 0.15;

                let s1 = smoothstep(0.0, 0.32, t);
                let mut cr = top_r + (cfg.mid[0] - top_r) * s1;
                let mut cg = top_g + (cfg.mid[1] - top_g) * s1;
                let mut cb = top_b + (cfg.mid[2] - top_b) * s1;

                let s2 = smoothstep(0.3, 1.0, t) * 0.9;
                cr += (sh_r * 0.93 - cr) * s2;
                cg += (sh_g * 0.93 - cg) * s2;
                cb += (sh_b * 0.93 - cb) * s2;

                let nm = 0.92 + 0.11 * micro;
                cr *= nm;
                cg *= nm;
                cb *= nm;

                let rim = (-v_d.max(0.0) * 0.78).exp();
                let wave = 0.5 + 0.5 * (wx * 0.035 - time * 1.15 + micro * 2.5).sin();
                let gl = rim * (0.20 + 0.26 * wave * wave * wave * glint) * smoothstep(1.2, 4.0, h);
                cr += gl * gl_r;
                cg += gl * gl_g;
                cb += gl * gl_b;

                let cell_x = (wx * 0.5).floor();
                let cell_y = (wy * 0.5).floor();
                if hash21(cell_x, cell_y) >= 0.987 {
                    let sp = (0.5 + 0.5 * (time * 3.0 + hash21(cell_x + 7.0, cell_y + 7.0) * 40.0).sin()) * (1.0 - t);
                    let sp_add = sp * (0.35 + 0.22 * glint);
                    cr += sp_add * gl_r;
                    cg += sp_add * gl_g;
                    cb += sp_add * gl_b;
                }

                let a = smoothstep(-1.4, 0.5, v_d) * h_fade * (0.98 - 0.1 * t);
                if a <= 0.004 {
                    continue;
                }
                Self::blend_premul(&mut pixels[sy as usize * width + sx as usize], cr, cg, cb, a);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_icicles(
        &self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        sim: &Simulation,
        key: (bool, usize),
        w: &WinState,
        ox: f32,
        oy: f32,
        time: f32,
        warmth: f32,
        glint: f32,
    ) {
        let cfg = &sim.cfg;
        if !cfg.icicles || w.icicles.is_empty() {
            return;
        }
        let core_r = 0.76 + (cfg.shadow[0] - 0.76) * 0.35;
        let core_g = 0.91 + (cfg.shadow[1] - 0.91) * 0.35;
        let core_b = 1.0;

        let rim_amt = (0.25 + warmth * 0.35).clamp(0.0, 0.7);
        let rim_r = 0.96 + (cfg.top[0] - 0.96) * rim_amt;
        let rim_g = 0.99 + (cfg.top[1] - 0.99) * rim_amt;
        let rim_b = 1.0;

        for ic in &w.icicles {
            if ic.len < 2.0 {
                continue;
            }
            let wx = icicle_world_x(w, ic);
            let wy = base_profile_at(w, wx) - 0.5;
            if sim.occluded(key, wx, wy + ic.len * 0.4) {
                continue;
            }
            let sx_center = wx - ox;
            let sy_top = wy - oy;
            let y0 = sy_top.floor().max(0.0) as isize;
            let y1 = (sy_top + ic.len).ceil().min(height as f32 - 1.0) as isize;
            if y0 > y1 {
                continue;
            }
            let tip_off = (ic.seed * 3.7).sin() * 0.9;
            for sy in y0..=y1 {
                let v = (sy as f32 + 0.5 - sy_top) / ic.len;
                if !(0.0..=1.0).contains(&v) {
                    continue;
                }
                let hw = if v < 0.52 {
                    ic.width * (1.0 - (1.0 - 0.48) * (v / 0.52))
                } else {
                    ic.width * 0.48 * (1.0 - (v - 0.52) / 0.48)
                }
                .max(0.3);

                let cx = sx_center + tip_off * ((v - 0.52) / 0.48).max(0.0);
                let x0 = (cx - hw - 1.0).floor().max(0.0) as isize;
                let x1 = (cx + hw + 1.0).ceil().min(width as f32 - 1.0) as isize;

                let ripple = 1.0 + 0.11 * (v * 15.0 + ic.seed * 6.28).sin();
                let root_fade = smoothstep(0.0, 0.14, v);
                let tip_fade = 1.0 - smoothstep(0.84, 1.0, v);
                let shimmer = 0.65 + 0.35 * (time * 1.9 + ic.seed * 12.0 + v * 5.0).sin();
                let fade = root_fade * (0.65 + 0.35 * tip_fade);
                let row = sy as usize * width;

                for sx in x0..=x1 {
                    let u = (sx as f32 + 0.5 - cx) / hw;
                    let edge = (u.abs() * ripple).clamp(0.0, 1.5);
                    let shape = 1.0 - smoothstep(0.72, 1.02, edge);
                    if shape <= 0.004 {
                        continue;
                    }
                    let fresnel = smoothstep(0.25, 0.92, u.abs());
                    let sd = (u + 0.34) * 4.8;
                    let spec = (-sd * sd).exp() * (1.0 - v * 0.45);
                    let t_mix = (fresnel * 0.72 + spec * 0.85).clamp(0.0, 1.0);
                    let sp_add = spec * 0.32 * shimmer * (0.4 + 0.6 * glint);
                    let cr = core_r + (rim_r - core_r) * t_mix + sp_add;
                    let cg = core_g + (rim_g - core_g) * t_mix + sp_add;
                    let cb = core_b + (rim_b - core_b) * t_mix + sp_add;
                    let a = shape * (0.36 + 0.36 * fresnel + 0.24 * spec) * fade;
                    if a <= 0.004 {
                        continue;
                    }
                    Self::blend_premul(&mut pixels[row + sx as usize], cr, cg, cb, a);
                }
            }
        }
    }
}
