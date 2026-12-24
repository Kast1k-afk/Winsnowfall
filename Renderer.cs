using System.Runtime.CompilerServices;

namespace Winsnowfall;

/// <summary>
/// High-speed unsafe premultiplied-BGRA software rasterizer rendering
/// snow particles, clumps, dust, shards, snowdrift caps with microrelief/glint/sparkles,
/// and Fresnel glassy icicles.
/// </summary>
public sealed unsafe class Renderer
{
    private float[] _top = Array.Empty<float>();
    private float[] _hs = Array.Empty<float>();
    private bool[] _occ = Array.Empty<bool>();
    private int[] _distOcc = Array.Empty<int>();

    private static readonly float[] NoiseLut = BuildNoiseLut();

    private static float[] BuildNoiseLut()
    {
        var lut = new float[256 * 256];
        for (int y = 0; y < 256; y++)
            for (int x = 0; x < 256; x++)
                lut[(y << 8) | x] = Hash21(x, y);
        return lut;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static float Smoothstep(float e0, float e1, float x)
    {
        float t = Math.Clamp((x - e0) / (e1 - e0), 0f, 1f);
        return t * t * (3f - 2f * t);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static float Fract(float x) => x - MathF.Floor(x);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static float Hash21(float px, float py)
    {
        float x = Fract(px * 123.34f);
        float y = Fract(py * 456.21f);
        float d = x * (x + 45.32f) + y * (y + 45.32f);
        x += d;
        y += d;
        return Fract(x * y);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static float VNoise(float px, float py)
    {
        float flx = MathF.Floor(px), fly = MathF.Floor(py);
        int ix = (int)flx & 255, iy = (int)fly & 255;
        int ix1 = (ix + 1) & 255, iy1 = (iy + 1) & 255;
        float fx = px - flx, fy = py - fly;
        float ux = fx * fx * (3f - 2f * fx);
        float uy = fy * fy * (3f - 2f * fy);
        int r0 = iy << 8, r1 = iy1 << 8;
        float a = NoiseLut[r0 | ix];
        float b = NoiseLut[r0 | ix1];
        float c = NoiseLut[r1 | ix];
        float d = NoiseLut[r1 | ix1];
        float ab = a + (b - a) * ux;
        return ab + ((c + (d - c) * ux) - ab) * uy;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void BlendPremul(uint* dst, float r, float g, float b, float a)
    {
        // SrcOver with premultiplied alpha: out = src + dst * (1 - srcA)
        uint existing = *dst;
        float invA = 1f - a;

        float srcB = Math.Clamp(b * a, 0f, 1f) * 255f;
        float srcG = Math.Clamp(g * a, 0f, 1f) * 255f;
        float srcR = Math.Clamp(r * a, 0f, 1f) * 255f;
        float srcA = Math.Clamp(a, 0f, 1f) * 255f;

        if (existing == 0)
        {
            uint ib = (uint)(srcB + 0.5f);
            uint ig = (uint)(srcG + 0.5f);
            uint ir = (uint)(srcR + 0.5f);
            uint ia = (uint)(srcA + 0.5f);
            *dst = (ia << 24) | (ir << 16) | (ig << 8) | ib;
            return;
        }

        float db = existing & 0xFFu;
        float dg = (existing >> 8) & 0xFFu;
        float dr = (existing >> 16) & 0xFFu;
        float da = (existing >> 24) & 0xFFu;

        uint ob = (uint)Math.Clamp(srcB + db * invA + 0.5f, 0f, 255f);
        uint og = (uint)Math.Clamp(srcG + dg * invA + 0.5f, 0f, 255f);
        uint or_ = (uint)Math.Clamp(srcR + dr * invA + 0.5f, 0f, 255f);
        uint oa = (uint)Math.Clamp(srcA + da * invA + 0.5f, 0f, 255f);

        *dst = (oa << 24) | (or_ << 16) | (og << 8) | ob;
    }

    public void RenderMonitor(uint* pixels, int width, int height, Simulation sim, MonitorState mon)
    {
        int total = width * height;
        new Span<uint>(pixels, total).Clear();
        if (!mon.Active) return;

        var cfg = sim.Cfg;
        float ox = mon.X, oy = mon.Y;
        float time = (float)sim.Time;
        float warmth = cfg.TintWarmth;
        float glint = cfg.CrestGlint;

        float warmR, warmG, warmB;
        if (warmth >= 0f)
        {
            float k = warmth * 0.45f;
            warmR = 1f; warmG = 1f - 0.05f * k; warmB = 1f - 0.13f * k;
        }
        else
        {
            float k = -warmth * 0.45f;
            warmR = 1f - 0.13f * k; warmG = 1f - 0.04f * k; warmB = 1f;
        }

        // Layer 0 (distant flakes)
        DrawParticleLayer(pixels, width, height, sim, ox, oy, 0, time, warmR, warmG, warmB);

        // Snowdrift caps & icicles (bottom-to-top z-order)
        for (int wi = sim.ZTop.Count - 1; wi >= 0; wi--)
        {
            var w = sim.ZTop[wi];
            if (w.X > ox + width || w.X + w.W < ox || w.Y - cfg.MaxCap > oy + height || w.Y + cfg.IcicleMaxLen < oy - 2f)
                continue;
            DrawIcicles(pixels, width, height, sim, w, ox, oy, time, warmth, glint);
            DrawSnowCap(pixels, width, height, sim, w, ox, oy, time, warmth, glint);
        }

        // Layer 1 (mid flakes, clumps, dust, shards) & Layer 2 (foreground bokeh)
        DrawParticleLayer(pixels, width, height, sim, ox, oy, 1, time, warmR, warmG, warmB);
        DrawParticleLayer(pixels, width, height, sim, ox, oy, 2, time, warmR, warmG, warmB);
    }

    private static void DrawParticleLayer(
        uint* pixels, int width, int height, Simulation sim,
        float ox, float oy, byte targetLayer, float time,
        float warmR, float warmG, float warmB)
    {
        var cfg = sim.Cfg;
        var ps = sim.Particles;
        int count = ps.Count;

        float topR = cfg.TopR, topG = cfg.TopG, topB = cfg.TopB;
        float midR = cfg.MidR, midG = cfg.MidG, midB = cfg.MidB;
        float shR = cfg.ShadowR, shG = cfg.ShadowG, shB = cfg.ShadowB;
        float wind = sim.CurWind;

        for (int i = 0; i < count; i++)
        {
            var p = ps[i];
            if (p.Layer != targetLayer) continue;

            float sx = p.X - ox;
            float sy = p.Y - oy;

            float soft, alpha, size, tint;
            if (p.Type == ParticleType.Clump)
            {
                soft = 0.35f; alpha = 0.96f; size = p.R * 2.6f; tint = 0.35f;
            }
            else if (p.Type == ParticleType.Dust)
            {
                soft = 0.8f; alpha = 0.62f * Math.Clamp(p.Life, 0f, 1f); size = p.R * 3.1f; tint = 0.55f;
            }
            else if (p.Type == ParticleType.Shard)
            {
                soft = 0.25f; alpha = 0.85f * Math.Clamp(p.Life, 0f, 1f); size = p.R * 2.5f; tint = 0.5f;
            }
            else if (p.Layer == 0)
            {
                soft = 0.6f; alpha = 0.48f; size = p.R * 2.2f; tint = 0.25f;
            }
            else if (p.Layer == 2)
            {
                soft = 0.55f; alpha = 0.82f; size = p.R * 2.3f; tint = 0.7f;
            }
            else
            {
                soft = 0.5f; alpha = 0.9f; size = p.R * 2.2f; tint = 0.6f + 0.25f * MathF.Sin(p.Ph);
            }

            float half = size * 0.5f;
            if (half < 0.5f) half = 0.5f;

            int x0 = Math.Max(0, (int)MathF.Floor(sx - half));
            int x1 = Math.Min(width - 1, (int)MathF.Ceiling(sx + half));
            int y0 = Math.Max(0, (int)MathF.Floor(sy - half));
            int y1 = Math.Min(height - 1, (int)MathF.Ceiling(sy + half));
            if (x0 > x1 || y0 > y1) continue;

            float tAmt = MathF.Abs(tint - 0.5f) * 2f;
            float tr = tint < 0.5f ? shR : topR;
            float tg = tint < 0.5f ? shG : topG;
            float tb = tint < 0.5f ? shB : topB;
            float baseR = (midR + (tr - midR) * tAmt) * warmR;
            float baseG = (midG + (tg - midG) * tAmt) * warmG;
            float baseB = (midB + (tb - midB) * tAmt) * warmB;

            float invHalf = 1f / half;
            float ph = p.Ph;

            if (p.Type == ParticleType.Flake)
            {
                // Minimalistic soft circular snow particle (no star/bokeh snowflakes)
                float e0 = 1f - soft;
                for (int py = y0; py <= y1; py++)
                {
                    float qy = (py + 0.5f - sy) * invHalf;
                    float qy2 = qy * qy;
                    uint* row = pixels + py * width;
                    for (int px = x0; px <= x1; px++)
                    {
                        float qx = (px + 0.5f - sx) * invHalf;
                        float d2 = qx * qx + qy2;
                        if (d2 >= 1f) continue;
                        float d = MathF.Sqrt(d2);
                        float a = (1f - Smoothstep(e0, 1f, d)) * alpha;
                        if (a <= 0.004f) continue;
                        float shade = 1f - 0.1f * qy - 0.06f * d;
                        BlendPremul(row + px, baseR * shade, baseG * shade, baseB * shade, a);
                    }
                }
            }
            else if (p.Type == ParticleType.Clump)
            {
                // Ragged snow clump with procedural noise & micro-shadow
                float cosP = MathF.Cos(ph), sinP = MathF.Sin(ph);
                float seedX = Fract(ph * 1.73f) * 19f;
                float seedY = Fract(ph * 3.11f) * 19f;
                float sdr = shR * 0.86f, sdg = shG * 0.86f, sdb = shB * 0.86f;

                for (int py = y0; py <= y1; py++)
                {
                    float qy = (py + 0.5f - sy) * invHalf;
                    float qy2 = qy * qy;
                    uint* row = pixels + py * width;
                    for (int px = x0; px <= x1; px++)
                    {
                        float qx = (px + 0.5f - sx) * invHalf;
                        float d2 = qx * qx + qy2;
                        if (d2 > 1.05f) continue;
                        float d = MathF.Sqrt(d2);
                        float rqx = cosP * qx - sinP * qy;
                        float rqy = sinP * qx + cosP * qy;
                        float n1 = VNoise(rqx * 2.4f + seedX, rqy * 2.4f + seedY);
                        float n2 = VNoise(rqx * 5.2f - seedX * 0.7f, rqy * 5.2f - seedY * 0.7f);
                        float edge = 0.74f + 0.28f * (n1 - 0.5f) + 0.16f * (n2 - 0.5f);
                        float a = (1f - Smoothstep(edge - 0.18f, edge + 0.05f, d)) * alpha;
                        if (a <= 0.004f) continue;
                        float lit = Math.Clamp(0.62f - 0.44f * qy - 0.14f * qx + 0.28f * (n1 - 0.5f), 0f, 1f);
                        float f2 = 0.94f + 0.12f * n2;
                        float cr = sdr + (baseR * f2 - sdr) * lit;
                        float cg = sdg + (baseG * f2 - sdg) * lit;
                        float cb = sdb + (baseB * f2 - sdb) * lit;
                        BlendPremul(row + px, cr, cg, cb, a);
                    }
                }
            }
            else if (p.Type == ParticleType.Dust)
            {
                // Airy snow dust puff
                float dr = (midR + (topR - midR) * 0.35f) * warmR;
                float dg = (midG + (topG - midG) * 0.35f) * warmG;
                float db = (midB + (topB - midB) * 0.35f) * warmB;
                for (int py = y0; py <= y1; py++)
                {
                    float qy = (py + 0.5f - sy) * invHalf;
                    float qy2 = qy * qy;
                    uint* row = pixels + py * width;
                    for (int px = x0; px <= x1; px++)
                    {
                        float qx = (px + 0.5f - sx) * invHalf;
                        float d2 = qx * qx + qy2;
                        if (d2 >= 1f) continue;
                        float d = MathF.Sqrt(d2);
                        float n = VNoise(qx * 2.2f + ph * 3.1f, qy * 2.2f + ph * 1.7f);
                        float inv = 1f - d;
                        float a = inv * inv * (0.72f + 0.28f * n) * alpha;
                        if (a <= 0.004f) continue;
                        BlendPremul(row + px, dr, dg, db, a);
                    }
                }
            }
            else
            {
                // Icicle shard: translucent glassy wedge
                float cosP = MathF.Cos(ph), sinP = MathF.Sin(ph);
                for (int py = y0; py <= y1; py++)
                {
                    float qy = (py + 0.5f - sy) * invHalf;
                    uint* row = pixels + py * width;
                    for (int px = x0; px <= x1; px++)
                    {
                        float qx = (px + 0.5f - sx) * invHalf;
                        float rqx = cosP * qx - sinP * qy;
                        float rqy = sinP * qx + cosP * qy;
                        float sh = 1f - Smoothstep(0.65f, 1.0f, MathF.Abs(rqx) * 3.4f + MathF.Abs(rqy) * 1.05f * 0.45f);
                        float a = sh * 0.78f * alpha;
                        if (a <= 0.004f) continue;
                        float spec = Smoothstep(0f, 0.35f, rqx) * (1f - Smoothstep(0.15f, 0.6f, MathF.Abs(rqx - 0.1f)));
                        float tSpec = 0.35f + spec * 0.65f;
                        float cr = (0.76f + 0.24f * tSpec) * warmR;
                        float cg = (0.92f + 0.08f * tSpec) * warmG;
                        float cb = 1.0f * warmB;
                        BlendPremul(row + px, cr, cg, cb, a);
                    }
                }
            }
        }
    }

    private void DrawSnowCap(
        uint* pixels, int width, int height, Simulation sim, WinState w,
        float ox, float oy, float time, float warmth, float glint)
    {
        int n = w.Heights.Length;
        if (n < 2) return;

        if (_top.Length < n)
        {
            _top = new float[n];
            _hs = new float[n];
            _occ = new bool[n];
            _distOcc = new int[n];
        }

        var cfg = sim.Cfg;
        for (int i = 0; i < n; i++)
        {
            float a = w.Heights[i > 0 ? i - 1 : i];
            float b = w.Heights[i];
            float c = w.Heights[i + 1 < n ? i + 1 : i];
            float h = (a + 2f * b + c) * 0.25f;
            float cxw = w.Origin + (i + 0.5f) * Simulation.Cell;
            float relief = (Simulation.VNoise(cxw * 0.09f, w.Seed) - 0.5f) * MathF.Min(h, 4f) * 0.7f
                         + (Simulation.VNoise(cxw * 0.33f, w.Seed + 9f) - 0.5f) * MathF.Min(h, 2f) * 0.4f;
            float capLim = MathF.Max(0f, w.BaseProfile[i] - sim.TopLimitAt(cxw));
            _hs[i] = MathF.Min(capLim, MathF.Max(0f, h + relief));
            float tY = w.BaseProfile[i] - _hs[i];
            _occ[i] = sim.Occluded(w, cxw, tY + 0.5f);
        }

        const int taper = 7;
        int d = taper + 2;
        for (int i = 0; i < n; i++)
        {
            d = _occ[i] ? 0 : Math.Min(taper + 2, d + 1);
            _distOcc[i] = d;
        }
        d = taper + 2;
        for (int i = n - 1; i >= 0; i--)
        {
            d = _occ[i] ? 0 : Math.Min(taper + 2, d + 1);
            if (d < _distOcc[i]) _distOcc[i] = d;
        }

        for (int i = 0; i < n; i++)
        {
            if (_occ[i]) _hs[i] = 0f;
            else if (_distOcc[i] <= taper)
            {
                float u = _distOcc[i] / (float)(taper + 1);
                _hs[i] *= u * u * (3f - 2f * u);
            }
            _top[i] = w.BaseProfile[i] - _hs[i];
        }

        float topR = warmth >= 0f ? cfg.TopR + (1f - cfg.TopR) * warmth * 0.55f : cfg.TopR + (0.84f - cfg.TopR) * (-warmth) * 0.55f;
        float topG = warmth >= 0f ? cfg.TopG + (0.94f - cfg.TopG) * warmth * 0.55f : cfg.TopG + (0.95f - cfg.TopG) * (-warmth) * 0.55f;
        float topB = warmth >= 0f ? cfg.TopB + (0.84f - cfg.TopB) * warmth * 0.55f : cfg.TopB + (1f - cfg.TopB) * (-warmth) * 0.55f;

        float shR = warmth >= 0f ? cfg.ShadowR + (0.84f - cfg.ShadowR) * warmth * 0.25f : cfg.ShadowR + (0.75f - cfg.ShadowR) * (-warmth) * 0.35f;
        float shG = warmth >= 0f ? cfg.ShadowG + (0.89f - cfg.ShadowG) * warmth * 0.25f : cfg.ShadowG + (0.88f - cfg.ShadowG) * (-warmth) * 0.35f;
        float shB = warmth >= 0f ? cfg.ShadowB + (0.98f - cfg.ShadowB) * warmth * 0.25f : cfg.ShadowB + (1f - cfg.ShadowB) * (-warmth) * 0.35f;

        float glR = warmth >= 0f ? 1f : 1f + (0.86f - 1f) * (-warmth) * 0.65f;
        float glG = warmth >= 0f ? 0.98f + (0.94f - 0.98f) * warmth * 0.65f : 0.98f + (0.97f - 0.98f) * (-warmth) * 0.65f;
        float glB = warmth >= 0f ? 0.99f + (0.82f - 0.99f) * warmth * 0.65f : 0.99f + (1f - 0.99f) * (-warmth) * 0.65f;

        int sxStart = Math.Max(0, (int)MathF.Floor(w.X - ox));
        int sxEnd = Math.Min(width - 1, (int)MathF.Ceiling(w.X + w.W - ox));

        for (int sx = sxStart; sx <= sxEnd; sx++)
        {
            float wx = sx + ox + 0.5f;
            float fcol = (wx - w.Origin) / Simulation.Cell - 0.5f;
            int i0 = (int)MathF.Floor(fcol);
            if (i0 < 0 || i0 >= n - 1) continue;
            if (_occ[i0] && _occ[i0 + 1]) continue;

            float frac = fcol - i0;
            float h = _hs[i0] + (_hs[i0 + 1] - _hs[i0]) * frac;
            if (h <= 0.15f) continue;

            float topY = _top[i0] + (_top[i0 + 1] - _top[i0]) * frac;
            float baseY = w.BaseProfile[i0] + (w.BaseProfile[i0 + 1] - w.BaseProfile[i0]) * frac;

            int y0 = Math.Max(0, (int)MathF.Floor(topY - 1.4f - oy));
            int y1 = Math.Min(height - 1, (int)MathF.Ceiling(baseY - oy));
            if (y0 > y1) continue;

            float invH = 1f / MathF.Max(h, 1f);
            float hFade = Smoothstep(0.15f, 1.2f, h);

            for (int sy = y0; sy <= y1; sy++)
            {
                float wy = sy + oy + 0.5f;
                float vD = wy - topY;
                float t = Math.Clamp(vD * invH, 0f, 1f);
                float micro = VNoise(wx * 0.16f, wy * 0.16f) * 0.55f
                            + VNoise(wx * 0.5f, wy * 0.5f) * 0.30f
                            + VNoise(wx * 1.3f, wy * 1.3f) * 0.15f;

                float s1 = Smoothstep(0f, 0.32f, t);
                float cr = topR + (cfg.MidR - topR) * s1;
                float cg = topG + (cfg.MidG - topG) * s1;
                float cb = topB + (cfg.MidB - topB) * s1;

                float s2 = Smoothstep(0.3f, 1.0f, t) * 0.9f;
                cr += (shR * 0.93f - cr) * s2;
                cg += (shG * 0.93f - cg) * s2;
                cb += (shB * 0.93f - cb) * s2;

                float nm = 0.92f + 0.11f * micro;
                cr *= nm; cg *= nm; cb *= nm;

                float rim = MathF.Exp(-MathF.Max(vD, 0f) * 0.78f);
                float wave = 0.5f + 0.5f * MathF.Sin(wx * 0.035f - time * 1.15f + micro * 2.5f);
                float gl = rim * (0.20f + 0.26f * wave * wave * wave * glint) * Smoothstep(1.2f, 4.0f, h);
                cr += gl * glR; cg += gl * glG; cb += gl * glB;

                // Subtle crystal sparkles
                float cellX = MathF.Floor(wx * 0.5f);
                float cellY = MathF.Floor(wy * 0.5f);
                if (Hash21(cellX, cellY) >= 0.987f)
                {
                    float sp = (0.5f + 0.5f * MathF.Sin(time * 3f + Hash21(cellX + 7f, cellY + 7f) * 40f)) * (1f - t);
                    float spAdd = sp * (0.35f + 0.22f * glint);
                    cr += spAdd * glR; cg += spAdd * glG; cb += spAdd * glB;
                }

                float a = Smoothstep(-1.4f, 0.5f, vD) * hFade * (0.98f - 0.1f * t);
                if (a <= 0.004f) continue;
                BlendPremul(pixels + sy * width + sx, cr, cg, cb, a);
            }
        }
    }

    private static void DrawIcicles(
        uint* pixels, int width, int height, Simulation sim, WinState w,
        float ox, float oy, float time, float warmth, float glint)
    {
        var cfg = sim.Cfg;
        if (!cfg.Icicles || w.Icicles.Count == 0) return;

        float coreR = 0.76f + (cfg.ShadowR - 0.76f) * 0.35f;
        float coreG = 0.91f + (cfg.ShadowG - 0.91f) * 0.35f;
        float coreB = 1.0f;

        float rimAmt = Math.Clamp(0.25f + warmth * 0.35f, 0f, 0.7f);
        float rimR = 0.96f + (cfg.TopR - 0.96f) * rimAmt;
        float rimG = 0.99f + (cfg.TopG - 0.99f) * rimAmt;
        float rimB = 1.0f;

        for (int i = 0; i < w.Icicles.Count; i++)
        {
            var ic = w.Icicles[i];
            if (ic.Len < 2.0f) continue;

            float wx = Simulation.IcicleWorldX(w, ic);
            float wy = Simulation.BaseProfileAt(w, wx) - 0.5f;
            if (sim.Occluded(w, wx, wy + ic.Len * 0.4f)) continue;

            float sxCenter = wx - ox;
            float syTop = wy - oy;
            int y0 = Math.Max(0, (int)MathF.Floor(syTop));
            int y1 = Math.Min(height - 1, (int)MathF.Ceiling(syTop + ic.Len));
            if (y0 > y1) continue;

            float tipOff = MathF.Sin(ic.Seed * 3.7f) * 0.9f;
            for (int sy = y0; sy <= y1; sy++)
            {
                float v = (sy + 0.5f - syTop) / ic.Len;
                if (v < 0f || v > 1f) continue;

                float hw = v < 0.52f
                    ? ic.Width * (1f - (1f - 0.48f) * (v / 0.52f))
                    : ic.Width * 0.48f * (1f - (v - 0.52f) / 0.48f);
                if (hw < 0.3f) hw = 0.3f;

                float cx = sxCenter + tipOff * MathF.Max(0f, (v - 0.52f) / 0.48f);
                int x0 = Math.Max(0, (int)MathF.Floor(cx - hw - 1f));
                int x1 = Math.Min(width - 1, (int)MathF.Ceiling(cx + hw + 1f));

                float ripple = 1f + 0.11f * MathF.Sin(v * 15f + ic.Seed * 6.28f);
                float rootFade = Smoothstep(0f, 0.14f, v);
                float tipFade = 1f - Smoothstep(0.84f, 1.0f, v);
                float shimmer = 0.65f + 0.35f * MathF.Sin(time * 1.9f + ic.Seed * 12f + v * 5f);
                float fade = rootFade * (0.65f + 0.35f * tipFade);

                uint* row = pixels + sy * width;
                for (int sx = x0; sx <= x1; sx++)
                {
                    float u = (sx + 0.5f - cx) / hw;
                    float edge = Math.Clamp(MathF.Abs(u) * ripple, 0f, 1.5f);
                    float shape = 1f - Smoothstep(0.72f, 1.02f, edge);
                    if (shape <= 0.004f) continue;

                    float fresnel = Smoothstep(0.25f, 0.92f, MathF.Abs(u));
                    float sd = (u + 0.34f) * 4.8f;
                    float spec = MathF.Exp(-sd * sd) * (1f - v * 0.45f);
                    float tMix = Math.Clamp(fresnel * 0.72f + spec * 0.85f, 0f, 1f);
                    float spAdd = spec * 0.32f * shimmer * (0.4f + 0.6f * glint);
                    float cr = coreR + (rimR - coreR) * tMix + spAdd;
                    float cg = coreG + (rimG - coreG) * tMix + spAdd;
                    float cb = coreB + (rimB - coreB) * tMix + spAdd;
                    float a = shape * (0.36f + 0.36f * fresnel + 0.24f * spec) * fade;
                    if (a <= 0.004f) continue;
                    BlendPremul(row + sx, cr, cg, cb, a);
                }
            }
        }
    }
}
