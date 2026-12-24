using System.Runtime.CompilerServices;

namespace Winsnowfall;

public enum ParticleType : byte
{
    Flake = 0,
    Clump = 1,
    Dust = 2,
    Shard = 3
}

public struct Particle
{
    public float X, Y, Vx, Vy, R, M, Ph, Life;
    public ParticleType Type;
    public byte Layer;
    public float Ignore;
    public float Spin;
    public float BreakIn;
}

public sealed class MonitorState
{
    public IntPtr Handle;
    public string Name = "";
    public float X, Y, W, H;
    public float Scale = 1f;
    public float WorkTop;
    public float WorkBottom; // bottom edge of work area (top of bottom taskbar)
    public float TaskbarH;   // height of bottom taskbar (> 0 if taskbar is at bottom)
    public float TopMargin;
    public bool Fullscreen;
    public bool Active => !Fullscreen;
}

public struct Icicle
{
    public float RelX;
    public bool FromRight;
    public float Len;
    public float MaxLen;
    public float Width;
    public float Seed;
}

public sealed class WinState
{
    public IntPtr Handle;
    public float X, Y, W, H;
    public float Rounding;
    public bool Active, WasActive, Seen, HasGeom;
    public float Vx, Vy;
    public double TGeom;
    public float Origin;
    public float[] Heights = Array.Empty<float>();
    public float[] BaseProfile = Array.Empty<float>();
    public List<Icicle> Icicles = new();
    public float ShedL, ShedR;
    public float Seed;
    public int ZOrder; // 0 = topmost
}

public sealed class Simulation
{
    public const float Cell = 2.0f;

    public Config Cfg = new();
    public List<MonitorState> Mons = new();
    public Dictionary<IntPtr, WinState> Wins = new();
    public List<WinState> ZTop = new(); // front-to-back active windows
    public List<Particle> Particles = new(8192);
    public bool GenericMode;

    public float CurWind = 14f;
    public float WorldMinX = -4000f, WorldMaxX = 8000f, WorldMaxY = 4000f;
    public double Time;

    public float Cx = -1e9f, Cy = -1e9f, Mvx, Mvy;
    public double TCursor;
    public bool CursorValid;

    private readonly Random _rng = new();
    private float[] _relaxDelta = Array.Empty<float>();
    private readonly uint _myPid = (uint)Environment.ProcessId;
    private IntPtr _shellWnd;
    private readonly Dictionary<IntPtr, WinState> _taskbars = new();

    private static readonly string[] IgnoredClasses =
    {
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
        "SysShadow"
    };

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private float Frand(float a, float b) => a + (float)_rng.NextDouble() * (b - a);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static float Clampf(float v, float a, float b) => v < a ? a : (v > b ? b : v);

    private float TanRepose => MathF.Tan(Cfg.ReposeDeg * MathF.PI / 180f);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static float Hash2(int x, int y)
    {
        uint h = (uint)x * 374761393u + (uint)y * 668265263u;
        h = (h ^ (h >> 13)) * 1274126177u;
        return (h ^ (h >> 16)) * (1f / 4294967295f);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static float VNoise(float x, float y)
    {
        float fx0 = MathF.Floor(x), fy0 = MathF.Floor(y);
        int ix = (int)fx0, iy = (int)fy0;
        float fx = x - fx0, fy = y - fy0;
        float ux = fx * fx * (3f - 2f * fx), uy = fy * fy * (3f - 2f * fy);
        float a = Hash2(ix, iy), b = Hash2(ix + 1, iy);
        float c = Hash2(ix, iy + 1), d = Hash2(ix + 1, iy + 1);
        return (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy;
    }

    private static void CurlWind(float x, float y, float t, out float vx, out float vy)
    {
        const float s = 0.0035f, e = 1.0f;
        float P(float a, float b) =>
            VNoise(a * s + t * 0.05f, b * s - t * 0.031f)
            + 0.5f * VNoise(a * s * 2.3f - t * 0.09f, b * s * 2.3f + 11f);
        vx = (P(x, y + e) - P(x, y - e)) / (2f * e * s);
        vy = -(P(x + e, y) - P(x - e, y)) / (2f * e * s);
    }

    public void SyncMonitors()
    {
        var prevFs = new Dictionary<IntPtr, bool>();
        foreach (var m in Mons) prevFs[m.Handle] = m.Fullscreen;

        var list = new List<MonitorState>();
        Native.EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, (IntPtr hMon, IntPtr _, ref Native.RECT _, IntPtr _) =>
        {
            var mi = new Native.MONITORINFOEX { cbSize = (uint)System.Runtime.InteropServices.Marshal.SizeOf<Native.MONITORINFOEX>() };
            if (Native.GetMonitorInfo(hMon, ref mi))
            {
                float scale = 1f;
                if (Native.GetDpiForMonitor(hMon, 0, out uint dpiX, out _) == 0 && dpiX > 0)
                    scale = dpiX / 96f;

                var ms = new MonitorState
                {
                    Handle = hMon,
                    Name = mi.szDevice,
                    X = mi.rcMonitor.Left,
                    Y = mi.rcMonitor.Top,
                    W = mi.rcMonitor.Width,
                    H = mi.rcMonitor.Height,
                    Scale = Math.Max(0.5f, scale),
                    WorkTop = Math.Max(0f, mi.rcWork.Top - mi.rcMonitor.Top),
                    WorkBottom = mi.rcWork.Bottom,
                    TaskbarH = Math.Max(0f, mi.rcMonitor.Bottom - mi.rcWork.Bottom),
                    Fullscreen = prevFs.TryGetValue(hMon, out bool fs) && fs
                };
                list.Add(ms);
            }
            return true;
        }, IntPtr.Zero);

        if (list.Count > 0)
        {
            Mons = list;
            RecomputeWorldBounds();
        }
    }

    public void RecomputeWorldBounds()
    {
        if (Mons.Count == 0) return;
        float minX = 1e9f, maxX = -1e9f, maxY = -1e9f;
        bool anyBar = false;
        foreach (var m in Mons)
        {
            minX = Math.Min(minX, m.X);
            maxX = Math.Max(maxX, m.X + m.W);
            maxY = Math.Max(maxY, m.Y + m.H);
            if (m.WorkTop > 0.5f) anyBar = true;
        }
        WorldMinX = minX;
        WorldMaxX = maxX;
        WorldMaxY = maxY;

        foreach (var m in Mons)
        {
            if (Cfg.TopMargin < 0f) m.TopMargin = m.WorkTop;
            else if (Cfg.TopMargin == 0f) m.TopMargin = 0f;
            else m.TopMargin = (m.WorkTop > 0.5f || !anyBar) ? Cfg.TopMargin : 0f;
        }
    }

    public float TopLimitAt(float wx)
    {
        for (int i = 0; i < Mons.Count; i++)
        {
            var m = Mons[i];
            if (wx >= m.X && wx < m.X + m.W) return m.Y + m.TopMargin;
        }
        return Cfg.TopMargin > 0f ? Cfg.TopMargin : 0f;
    }

    private float GetScaleAt(float wx, float wy)
    {
        foreach (var m in Mons)
        {
            if (wx >= m.X && wx < m.X + m.W && wy >= m.Y && wy < m.Y + m.H)
                return m.Scale;
        }
        return Mons.Count > 0 ? Mons[0].Scale : 1f;
    }

    private bool IsIgnoredClass(string cls)
    {
        if (string.IsNullOrEmpty(cls)) return true;
        foreach (var ig in IgnoredClasses)
            if (string.Equals(cls, ig, StringComparison.OrdinalIgnoreCase)) return true;

        foreach (var rule in Cfg.IgnoredWindows)
        {
            if (rule.EndsWith('*'))
            {
                string prefix = rule[..^1];
                if (cls.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) return true;
            }
            else if (string.Equals(cls, rule, StringComparison.OrdinalIgnoreCase))
            {
                return true;
            }
        }
        return false;
    }

    public void SyncWindows(HashSet<IntPtr> ownWindows)
    {
        foreach (var m in Mons) m.Fullscreen = false;

        if (GenericMode)
        {
            ZTop.Clear();
            return;
        }

        // Update persistent bottom taskbar snow surfaces (one per monitor with bottom taskbar).
        foreach (var m in Mons)
        {
            if (m.TaskbarH > 4f)
            {
                if (!_taskbars.TryGetValue(m.Handle, out var tb))
                {
                    tb = new WinState
                    {
                        Handle = m.Handle,
                        Seed = Frand(0f, 1000f),
                        Rounding = 0f,
                        ZOrder = -1000
                    };
                    _taskbars[m.Handle] = tb;
                }
                tb.Active = m.Active;
                tb.Rounding = 0f;
                tb.ZOrder = -1000;
                ApplyGeometry(tb, m.X, m.WorkBottom, m.W, m.TaskbarH, false, Time);
                tb.WasActive = tb.Active;
            }
            else
            {
                _taskbars.Remove(m.Handle);
            }
        }

        _shellWnd = Native.GetShellWindow();
        IntPtr fgWnd = Native.GetForegroundWindow();

        foreach (var w in Wins.Values) w.Seen = false;

        int z = 0;
        Native.EnumWindows((IntPtr hWnd, IntPtr _) =>
        {
            if (hWnd == _shellWnd || ownWindows.Contains(hWnd)) return true;
            if (!Native.IsWindowVisible(hWnd) || Native.IsIconic(hWnd)) return true;

            Native.GetWindowThreadProcessId(hWnd, out uint pid);
            if (pid == _myPid) return true;

            int exStyle = Native.GetWindowLong(hWnd, Native.GWL_EXSTYLE);
            if ((exStyle & Native.WS_EX_TOOLWINDOW) != 0) return true;
            if ((exStyle & Native.WS_EX_NOACTIVATE) != 0) return true;

            if (Native.IsWindowCloaked(hWnd)) return true;

            string cls = Native.GetWindowClassName(hWnd);
            if (IsIgnoredClass(cls)) return true;

            if (!Native.TryGetExtendedBounds(hWnd, out Native.RECT r)) return true;
            float nx = r.Left, ny = r.Top, nw = r.Width, nh = r.Height;
            if (nw < 80f || nh < 50f) return true;

            // Detect true fullscreen window covering a monitor.
            bool isFullscreen = false;
            foreach (var m in Mons)
            {
                if (MathF.Abs(nx - m.X) <= 2f && MathF.Abs(ny - m.Y) <= 2f
                    && MathF.Abs(nw - m.W) <= 2f && MathF.Abs(nh - m.H) <= 2f)
                {
                    if (hWnd == fgWnd)
                    {
                        m.Fullscreen = true;
                        isFullscreen = true;
                    }
                }
            }

            if (!Wins.TryGetValue(hWnd, out var w))
            {
                w = new WinState { Handle = hWnd, Seed = Frand(0f, 1000f) };
                Wins[hWnd] = w;
            }

            w.Seen = true;
            w.ZOrder = z++;
            w.Rounding = Native.GetCornerRadius(hWnd, GetScaleAt(nx + nw * 0.5f, ny + nh * 0.5f));
            w.Active = !isFullscreen;

            ApplyGeometry(w, nx, ny, nw, nh, w.Active && w.WasActive, Time);
            w.WasActive = w.Active;
            return true;
        }, IntPtr.Zero);

        // Remove closed / minimized / hidden windows and shed their snow!
        List<IntPtr>? toRemove = null;
        foreach (var kv in Wins)
        {
            if (!kv.Value.Seen)
            {
                if (kv.Value.Active || kv.Value.WasActive) DropAll(kv.Value);
                toRemove ??= new List<IntPtr>();
                toRemove.Add(kv.Key);
            }
        }
        if (toRemove != null)
            foreach (var k in toRemove) Wins.Remove(k);

        ZTop.Clear();
        foreach (var m in Mons)
        {
            if (m.Active && _taskbars.TryGetValue(m.Handle, out var tb))
            {
                tb.Active = true;
                ZTop.Add(tb);
            }
        }
        foreach (var w in Wins.Values)
        {
            if (!w.Active) continue;
            float cx = w.X + w.W * 0.5f;
            bool onPaused = false;
            foreach (var m in Mons)
            {
                if (!m.Active && cx >= m.X && cx < m.X + m.W) { onPaused = true; break; }
            }
            if (!onPaused) ZTop.Add(w);
        }
        ZTop.Sort((a, b) => a.ZOrder.CompareTo(b.ZOrder));
    }

    public void PollCursor()
    {
        if (!Cfg.Mouse || !Native.GetCursorPos(out var pt))
        {
            CursorValid = false;
            return;
        }
        float x = pt.X, y = pt.Y;
        if (CursorValid)
        {
            float dt = (float)Math.Max(1e-3, Time - TCursor);
            float dxj = x - Cx, dyj = y - Cy;
            float jump = MathF.Sqrt(dxj * dxj + dyj * dyj);
            if (dt > 0.1f || jump > 450f)
            {
                Mvx = 0f;
                Mvy = 0f;
            }
            else
            {
                float ivx = (x - Cx) / dt, ivy = (y - Cy) / dt;
                const float a = 0.45f;
                Mvx = Mvx * (1f - a) + ivx * a;
                Mvy = Mvy * (1f - a) + ivy * a;
            }
        }
        Cx = x;
        Cy = y;
        TCursor = Time;
        CursorValid = true;
    }

    public static float BaseProfileAt(WinState w, float wx)
    {
        float R = MathF.Min(w.Rounding, MathF.Min(w.W * 0.5f, w.H * 0.5f));
        if (R <= 0.1f) return w.Y;
        float l = wx - w.X, r = w.X + w.W - wx;
        float d = l < R ? R - l : (r < R ? R - r : 0f);
        if (d <= 0f) return w.Y;
        return w.Y + R - MathF.Sqrt(MathF.Max(0f, R * R - d * d));
    }

    private static void RebuildBase(WinState w)
    {
        if (w.BaseProfile.Length != w.Heights.Length)
            w.BaseProfile = new float[w.Heights.Length];
        for (int i = 0; i < w.Heights.Length; i++)
            w.BaseProfile[i] = BaseProfileAt(w, w.Origin + (i + 0.5f) * Cell);
    }

    private void InitIcicleSlots(WinState w)
    {
        w.Icicles.Clear();
        if (w.W < 60f) return;
        float R = MathF.Min(w.Rounding, MathF.Min(w.W * 0.5f, w.H * 0.5f));
        float span = MathF.Min(w.W * 0.35f, MathF.Max(18f, R + 22f));
        int perSide = Math.Clamp((int)(span / 12f), 2, 5);

        void AddSide(bool fromRight)
        {
            for (int k = 0; k < perSide; k++)
            {
                float t = (k + 0.35f + Frand(-0.18f, 0.18f)) / perSide;
                float rx = Clampf(4f + t * (span - 6f), 3f, w.W * 0.45f);
                w.Icicles.Add(new Icicle
                {
                    RelX = rx,
                    FromRight = fromRight,
                    Len = 0f,
                    MaxLen = Frand(0.45f, 1.0f) * Cfg.IcicleMaxLen,
                    Width = Frand(1.5f, 3.0f),
                    Seed = Frand(0f, 100f)
                });
            }
        }
        AddSide(false);
        AddSide(true);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static float IcicleWorldX(WinState w, in Icicle ic) =>
        ic.FromRight ? (w.X + w.W - ic.RelX) : (w.X + ic.RelX);

    private void PushParticle(in Particle p, bool priority = false)
    {
        if (Particles.Count < Cfg.MaxParticles)
        {
            Particles.Add(p);
            return;
        }
        if (!priority || Particles.Count == 0) return;

        for (int tries = 0; tries < 24; tries++)
        {
            int idx = _rng.Next(Particles.Count);
            if (Particles[idx].Type == ParticleType.Flake && Particles[idx].Layer == 0)
            { Particles[idx] = p; return; }
        }
        for (int tries = 0; tries < 24; tries++)
        {
            int idx = _rng.Next(Particles.Count);
            var pt = Particles[idx].Type;
            if (pt == ParticleType.Flake || pt == ParticleType.Dust)
            { Particles[idx] = p; return; }
        }
        if (Particles.Count < Cfg.MaxParticles + 1500) Particles.Add(p);
    }

    private void EmitDustPuff(float x, float y, float vx, float vy, int count, float spread, float ignore = 0f)
    {
        for (int k = 0; k < count; k++)
        {
            PushParticle(new Particle
            {
                X = x + Frand(-spread, spread),
                Y = y + Frand(-spread * 0.6f, 0.5f),
                Vx = vx + Frand(-65f, 65f),
                Vy = vy - Frand(12f, 68f),
                R = Frand(0.7f, 1.8f) * Cfg.FlakeSize,
                M = 0.08f,
                Ph = Frand(0f, 6.283f),
                Life = Frand(0.35f, 0.9f),
                Type = ParticleType.Dust,
                Layer = 1,
                Ignore = ignore,
                Spin = Frand(-2f, 2f)
            }, true);
        }
    }

    private void EmitMass(float x, float y, float mass, float vx, float vy, float spread, float ignore = 0f, bool priority = true)
    {
        int guard = 0;
        while (mass > 0.35f && guard++ < 28)
        {
            float r = Frand(1.5f, 3.8f) * Cfg.FlakeSize;
            float m = MathF.Min(mass, MathF.PI * r * r * 0.55f);
            mass -= m;
            float pr = MathF.Sqrt(m / (MathF.PI * 0.55f));
            PushParticle(new Particle
            {
                X = x + Frand(-spread, spread),
                Y = y + Frand(-spread, 0f),
                Vx = vx + Frand(-35f, 35f),
                Vy = vy + Frand(-40f, 20f),
                R = pr,
                M = m,
                Ph = Frand(0f, 6.283f),
                Life = 1f,
                Type = ParticleType.Clump,
                Layer = 1,
                Ignore = ignore,
                Spin = Frand(-5.5f, 5.5f)
            }, priority);

            if (Frand(0f, 1f) < 0.55f)
            {
                PushParticle(new Particle
                {
                    X = x + Frand(-spread, spread),
                    Y = y - Frand(0f, spread),
                    Vx = vx * 0.6f + Frand(-60f, 60f),
                    Vy = vy * 0.5f - Frand(10f, 80f),
                    R = Frand(0.6f, 1.3f) * Cfg.FlakeSize,
                    M = 0.12f,
                    Ph = Frand(0f, 6.283f),
                    Life = Frand(0.55f, 1.25f),
                    Type = ParticleType.Dust,
                    Layer = 1,
                    Ignore = ignore,
                    Spin = Frand(-2f, 2f)
                }, priority);
            }
        }
    }

    private void DropIcicles(WinState w, float baseVx, float baseVy, float fraction = 1f)
    {
        for (int i = 0; i < w.Icicles.Count; i++)
        {
            var ic = w.Icicles[i];
            if (ic.Len < 2.8f) continue;
            if (fraction < 0.99f && Frand(0f, 1f) > fraction) continue;

            float wx = IcicleWorldX(w, ic);
            float wy = BaseProfileAt(w, wx);
            int pieces = ic.Len > 13f ? 2 : 1;
            for (int p = 0; p < pieces; p++)
            {
                float py = wy + (p + 0.5f) * (ic.Len / pieces);
                PushParticle(new Particle
                {
                    X = wx + Frand(-1.5f, 1.5f),
                    Y = py,
                    Vx = baseVx * 0.5f + Frand(-28f, 28f) + CurWind * 0.15f,
                    Vy = baseVy * 0.35f + Frand(-15f, 35f),
                    R = Clampf(ic.Len * (pieces == 2 ? 0.28f : 0.42f), 2.2f, 7.5f),
                    M = 0.2f,
                    Ph = Frand(-0.4f, 0.4f),
                    Life = Frand(1.2f, 2.4f),
                    Type = ParticleType.Shard,
                    Layer = 1,
                    Ignore = 0.25f,
                    Spin = Frand(-7f, 7f)
                }, true);
            }
            EmitDustPuff(wx, wy + ic.Len * 0.3f, baseVx * 0.3f, baseVy * 0.2f, 2, 2.5f, 0.2f);
            ic.Len = 0f;
            w.Icicles[i] = ic;
        }
    }

    public bool Occluded(WinState? w, float x, float y)
    {
        for (int i = 0; i < ZTop.Count; i++)
        {
            var o = ZTop[i];
            if (o == w) return false;
            if (x >= o.X && x < o.X + o.W && y >= o.Y - 0.5f && y < o.Y + o.H)
                return true;
        }
        return false;
    }

    private void ApplyGeometry(WinState w, float nx, float ny, float nw, float nh, bool emit, double tnow)
    {
        if (!w.HasGeom)
        {
            w.X = nx; w.Y = ny; w.W = nw; w.H = nh;
            w.Origin = nx; w.HasGeom = true; w.TGeom = tnow;
            w.Heights = new float[Math.Max(1, (int)MathF.Floor(nw / Cell))];
            RebuildBase(w);
            InitIcicleSlots(w);
            return;
        }

        float dx = nx - w.X, dy = ny - w.Y;
        bool resized = MathF.Abs(nw - w.W) > 0.5f;
        double dt = Math.Max(1e-3, tnow - w.TGeom);
        float nvx = resized ? 0f : dx / (float)dt;
        float nvy = (resized && MathF.Abs(dy) < 1f) ? 0f : dy / (float)dt;

        if (MathF.Abs(dx) < 0.01f && MathF.Abs(dy) < 0.01f && !resized && MathF.Abs(nh - w.H) < 0.5f)
        {
            w.Vx *= 0.5f; w.Vy *= 0.5f; w.TGeom = tnow;
            return;
        }

        float ax = (nvx - w.Vx) / (float)dt, ay = (nvy - w.Vy) / (float)dt;
        float acc = MathF.Sqrt(ax * ax + ay * ay);
        float coh = 1.1f - Cfg.Cohesion * 0.5f;
        float frac = 0f;
        if (acc > 1400f) frac = MathF.Max(frac, Clampf((acc - 1400f) / 10000f, 0f, 0.7f) * coh);
        if (nvy > 260f) frac = MathF.Max(frac, Clampf((nvy - 260f) * (float)dt * 0.0022f, 0f, 0.55f));
        if (MathF.Abs(nvx) > 420f) frac = MathF.Max(frac, Clampf((MathF.Abs(nvx) - 420f) * (float)dt * 0.0016f, 0f, 0.35f) * coh);

        if (emit && frac > 0.005f)
        {
            float accM = 0f, accX = 0f, accY = 0f;
            for (int i = 0; i < w.Heights.Length; i += 2)
            {
                float take = w.Heights[i] * frac;
                if (i + 1 < w.Heights.Length) { float t2 = w.Heights[i + 1] * frac; w.Heights[i + 1] -= t2; take += t2; }
                w.Heights[i] -= w.Heights[i] * frac;
                if (take <= 0.01f) continue;
                float cm = take * Cell;
                accM += cm;
                accX += (w.Origin + (i + 1) * Cell) * cm;
                accY += (w.BaseProfile[i] - w.Heights[i]) * cm;
                if (accM >= 1.0f)
                {
                    EmitMass(accX / accM, accY / accM, accM,
                        Clampf(nvx * 0.45f, -450f, 450f) + Frand(-45f, 45f),
                        MathF.Min(nvy * 0.3f, 0f) - Frand(45f, 130f), 2.5f, 0.35f);
                    accM = accX = accY = 0f;
                }
            }
            if (accM > 0.2f)
            {
                EmitMass(accX / accM, accY / accM, MathF.Max(0.45f, accM),
                    Clampf(nvx * 0.45f, -450f, 450f), MathF.Min(nvy * 0.3f, 0f) - 60f, 2.5f, 0.35f);
            }
            if (acc > 2200f || nvy > 360f || MathF.Abs(nvx) > 580f)
                DropIcicles(w, nvx, nvy, Clampf(frac * 2.2f, 0.25f, 1f));
        }

        w.Vx = nvx; w.Vy = nvy; w.TGeom = tnow;

        if (!resized)
        {
            w.Origin += dx;
            w.X = nx; w.Y = ny; w.H = nh;
            RebuildBase(w);
            return;
        }

        int nn = Math.Max(1, (int)MathF.Floor(nw / Cell));
        var nhArr = new float[nn];
        var used = new bool[w.Heights.Length];
        for (int i = 0; i < nn; i++)
        {
            float cxw = nx + (i + 0.5f) * Cell;
            int j = (int)MathF.Floor((cxw - w.Origin) / Cell);
            if (j >= 0 && j < w.Heights.Length && !used[j])
            { nhArr[i] = w.Heights[j]; used[j] = true; }
        }
        if (emit)
        {
            float acc2 = 0f, ax0 = 0f, ay0 = 0f;
            int cnt = 0;
            for (int j = 0; j < w.Heights.Length; j++)
            {
                if (used[j] || w.Heights[j] < 0.05f) continue;
                float cxw = w.Origin + (j + 0.5f) * Cell;
                acc2 += w.Heights[j] * Cell;
                ax0 += cxw;
                ay0 += w.BaseProfile[j] - w.Heights[j] * 0.5f;
                cnt++;
                if (cnt >= 3)
                {
                    EmitMass(ax0 / cnt, ay0 / cnt, acc2, Frand(-25f, 25f), Frand(-35f, 10f), 3f, 0.25f);
                    acc2 = ax0 = ay0 = 0f; cnt = 0;
                }
            }
            if (cnt > 0) EmitMass(ax0 / cnt, ay0 / cnt, acc2, 0f, -10f, 3f, 0.25f);
            if (nw < w.W - 16f) DropIcicles(w, 0f, 0f, 0.65f);
        }

        w.Heights = nhArr;
        w.X = nx; w.Y = ny; w.W = nw; w.H = nh; w.Origin = nx;
        RebuildBase(w);
        if (w.Icicles.Count == 0) InitIcicleSlots(w);
    }

    private struct Slice { public int A, B; public float Mass, Cx, Cy, AvgH; }

    private void DropAll(WinState w)
    {
        DropIcicles(w, w.Vx, w.Vy, 1f);
        int n = w.Heights.Length;
        if (n == 0) return;

        var slices = new List<Slice>(n / 5 + 4);
        int minSpan = n > 600 ? 6 : 4;
        int maxSpan = n > 600 ? 18 : 13;
        int i = 0;
        while (i < n)
        {
            int span = minSpan + _rng.Next(maxSpan - minSpan + 1);
            int j = Math.Min(n, i + span);
            float m = 0f, sumX = 0f, sumY = 0f, maxH = 0f;
            for (int k = i; k < j; k++)
            {
                if (w.Heights[k] <= 0.03f) continue;
                float cm = w.Heights[k] * Cell;
                float cxw = w.Origin + (k + 0.5f) * Cell;
                m += cm;
                sumX += cxw * cm;
                sumY += (w.BaseProfile[k] - w.Heights[k] * 0.5f) * cm;
                if (w.Heights[k] > maxH) maxH = w.Heights[k];
            }
            if (m > 0.25f) slices.Add(new Slice { A = i, B = j, Mass = m, Cx = sumX / m, Cy = sumY / m, AvgH = maxH });
            i = j;
        }

        // Fisher-Yates shuffle
        for (int s = slices.Count - 1; s > 0; s--)
        {
            int r = _rng.Next(s + 1);
            (slices[s], slices[r]) = (slices[r], slices[s]);
        }

        float centerX = w.X + w.W * 0.5f;
        float halfW = MathF.Max(20f, w.W * 0.5f);
        float windBias = Clampf(CurWind * 0.35f, -45f, 45f);

        foreach (var sl in slices)
        {
            float rel = (sl.Cx - centerX) / halfW;
            float distC = MathF.Abs(rel);
            float cascade = distC * 0.16f + Frand(0.02f, 0.10f);
            float baseVx = rel * Frand(16f, 52f) + windBias + w.Vx * 0.3f + Frand(-18f, 18f);
            float baseVy = Frand(-38f, 22f) + (1f - distC) * 42f + w.Vy * 0.25f;

            float rem = sl.Mass;
            if (rem > 5.5f)
            {
                float slabM = MathF.Min(rem * Frand(0.45f, 0.72f), 42f);
                rem -= slabM;
                float slabR = Clampf(MathF.Sqrt(slabM / (MathF.PI * 0.52f)), 2.6f, 6.2f) * Cfg.FlakeSize;
                PushParticle(new Particle
                {
                    X = sl.Cx + Frand(-3f, 3f),
                    Y = sl.Cy + Frand(-2f, 2f),
                    Vx = baseVx * Frand(0.75f, 1.15f),
                    Vy = baseVy * Frand(0.7f, 1.1f),
                    R = slabR,
                    M = slabM,
                    Ph = Frand(0f, 6.283f),
                    Life = 1f,
                    Type = ParticleType.Clump,
                    Layer = 1,
                    Ignore = 0.22f,
                    Spin = (rel >= 0f ? 1f : -1f) * Frand(1.8f, 6.5f),
                    BreakIn = cascade
                }, true);
            }

            float spanPx = (sl.B - sl.A) * Cell * 0.45f;
            int subGuard = 0;
            while (rem > 0.4f && subGuard++ < 6)
            {
                float r = Frand(1.3f, 3.4f) * Cfg.FlakeSize;
                float m = MathF.Min(rem, MathF.PI * r * r * 0.55f);
                rem -= m;
                float pr = MathF.Sqrt(m / (MathF.PI * 0.55f));
                PushParticle(new Particle
                {
                    X = sl.Cx + Frand(-spanPx, spanPx),
                    Y = sl.Cy + Frand(-sl.AvgH * 0.4f, 2f),
                    Vx = baseVx + Frand(-38f, 38f),
                    Vy = baseVy + Frand(-32f, 38f),
                    R = pr,
                    M = m,
                    Ph = Frand(0f, 6.283f),
                    Life = 1f,
                    Type = ParticleType.Clump,
                    Layer = 1,
                    Ignore = 0.22f,
                    Spin = Frand(-7f, 7f)
                }, true);
            }

            if (sl.AvgH > 1.5f)
            {
                int dustN = sl.AvgH > 8f ? 2 : 1;
                EmitDustPuff(sl.Cx, sl.Cy - sl.AvgH * 0.25f, baseVx * 0.55f, baseVy * 0.35f, dustN, spanPx * 0.6f, 0.2f);
            }
        }
        Array.Clear(w.Heights, 0, n);
    }

    private void Deposit(WinState w, int i, float mass, float r)
    {
        int k = Math.Max(1, (int)MathF.Ceiling(r / Cell));
        float wsum = 0f;
        for (int d = -k; d <= k; d++) wsum += 1f - MathF.Abs(d) / (k + 1f);
        for (int d = -k; d <= k; d++)
        {
            int j = i + d;
            if (j < 0 || j >= w.Heights.Length) continue;
            float cxw = w.Origin + (j + 0.5f) * Cell;
            float capLimit = MathF.Min(Cfg.MaxCap, MathF.Max(0f, w.BaseProfile[j] - TopLimitAt(cxw)));
            float add = mass * (1f - MathF.Abs(d) / (k + 1f)) / wsum / Cell;
            w.Heights[j] = MathF.Min(capLimit, w.Heights[j] + add);
        }
    }

    private bool Collide(in Particle p, float oy)
    {
        for (int wi = 0; wi < ZTop.Count; wi++)
        {
            var w = ZTop[wi];
            if (p.X < w.X || p.X >= w.X + w.W) continue;
            int i = (int)((p.X - w.Origin) / Cell);
            if (i < 0 || i >= w.Heights.Length) continue;
            float s = w.BaseProfile[i] - w.Heights[i];
            if (oy <= s + 1f && p.Y >= s - p.R * 0.3f)
            {
                if (Occluded(w, p.X, s)) continue;
                float sp = MathF.Sqrt(p.Vx * p.Vx + p.Vy * p.Vy);
                if (p.Type == ParticleType.Clump)
                {
                    if (sp > 200f)
                    {
                        Deposit(w, i, p.M * 0.55f, p.R);
                        int n = Math.Clamp(3 + (int)(p.M / 2.2f), 3, 10);
                        for (int k = 0; k < n; k++)
                        {
                            PushParticle(new Particle
                            {
                                X = p.X + Frand(-2f, 2f),
                                Y = s - 1f,
                                Vx = p.Vx * 0.35f + Frand(-115f, 115f),
                                Vy = -Frand(0.15f, 0.45f) * sp,
                                R = Frand(0.65f, 1.5f) * Cfg.FlakeSize,
                                M = p.M * 0.45f / n,
                                Ph = Frand(0f, 6.283f),
                                Life = Frand(0.45f, 1.15f),
                                Type = ParticleType.Dust,
                                Layer = 1,
                                Ignore = 0.1f,
                                Spin = Frand(-2f, 2f)
                            });
                        }
                    }
                    else
                    {
                        Deposit(w, i, p.M * 0.85f, p.R);
                        if (sp > 55f || p.M > 1.8f)
                        {
                            int n = Math.Clamp(2 + (int)(p.M / 3.5f), 2, 5);
                            EmitDustPuff(p.X, s - 1f, p.Vx * 0.25f, -MathF.Min(sp * 0.18f, 40f), n, p.R * 0.9f, 0.1f);
                        }
                    }
                }
                else if (p.Type == ParticleType.Shard)
                {
                    EmitDustPuff(p.X, s - 1f, p.Vx * 0.2f, -25f, 3, 2.5f, 0.1f);
                }
                else
                {
                    Deposit(w, i, p.M, p.R);
                }
                return true;
            }
        }
        return false;
    }

    private void Relax(WinState w, float dt)
    {
        int n = w.Heights.Length;
        if (n < 2) return;
        float tanR = TanRepose * Cell;
        if (_relaxDelta.Length < n) _relaxDelta = new float[n];

        int iters = (dt > 1f / 80f) ? 2 : 1;
        float factor = Clampf(0.25f * (dt * 240f / iters), 0.08f, 0.42f);
        float big = 0f;

        for (int it = 0; it < iters; it++)
        {
            Array.Clear(_relaxDelta, 0, n);
            for (int i = 0; i + 1 < n; i++)
            {
                float si = w.BaseProfile[i] - w.Heights[i];
                float sj = w.BaseProfile[i + 1] - w.Heights[i + 1];
                float diff = sj - si;
                if (diff > tanR && w.Heights[i] > 0f)
                {
                    float m = MathF.Min(w.Heights[i] * 0.5f, (diff - tanR) * factor);
                    _relaxDelta[i] -= m;
                    _relaxDelta[i + 1] += m;
                    if (m > big) big = m;
                }
                else if (-diff > tanR && w.Heights[i + 1] > 0f)
                {
                    float m = MathF.Min(w.Heights[i + 1] * 0.5f, (-diff - tanR) * factor);
                    _relaxDelta[i + 1] -= m;
                    _relaxDelta[i] += m;
                    if (m > big) big = m;
                }
            }
            for (int i = 0; i < n; i++)
                w.Heights[i] = MathF.Max(0f, w.Heights[i] + _relaxDelta[i]);
        }

        float lip = 0.6f + Cfg.Cohesion * 1.6f;
        void Edge(int idx, ref float acc, float dir)
        {
            if (w.Heights[idx] > lip) { acc += (w.Heights[idx] - lip) * Cell; w.Heights[idx] = lip; }
            float thr = 3f * Cfg.FlakeSize;
            if (acc > thr)
            {
                float ex = w.Origin + (idx + 0.5f) * Cell;
                if (!Occluded(w, ex, w.BaseProfile[idx]))
                    EmitMass(ex + dir * 2f, w.BaseProfile[idx] - 1f, acc,
                        dir * Frand(10f, 35f) + w.Vx * 0.3f + CurWind * 0.25f, Frand(-5f, 15f), 1.5f, 0.15f);
                acc = 0f;
            }
        }
        Edge(0, ref w.ShedL, -1f);
        Edge(n - 1, ref w.ShedR, 1f);

        if (big > 0.6f && Frand(0f, 1f) < 0.3f)
        {
            int idx = _rng.Next(n);
            PushParticle(new Particle
            {
                X = w.Origin + idx * Cell,
                Y = w.BaseProfile[idx] - w.Heights[idx] - 1f,
                Vx = Frand(-40f, 40f),
                Vy = -Frand(10f, 50f),
                R = Frand(0.5f, 1.1f),
                M = 0.05f,
                Ph = Frand(0f, 6.283f),
                Life = 0.8f,
                Type = ParticleType.Dust,
                Layer = 1
            });
        }
    }

    private void ApplySurfaceDrift(WinState w, float gx, float dt)
    {
        if (Cfg.Drift <= 0.01f || w.Heights.Length < 4) return;
        float windMag = MathF.Abs(gx);
        float thresh = 15f + Cfg.Cohesion * 18f;
        if (windMag <= thresh) return;

        float excess = (windMag - thresh) * Cfg.Drift;
        int dir = gx >= 0f ? 1 : -1;
        int n = w.Heights.Length;
        float moveFrac = Clampf(excess * (0.0085f + 0.012f * (1f - Cfg.Cohesion)) * dt, 0f, 0.22f);

        void StepCol(int i)
        {
            float h = w.Heights[i];
            if (h <= 1.2f) return;
            float cxw = w.Origin + (i + 0.5f) * Cell;
            float s = w.BaseProfile[i] - h;
            if (Occluded(w, cxw, s)) return;

            float loose = h - 1.0f;
            float take = MathF.Min(loose * 0.35f, loose * moveFrac);
            if (take <= 1e-4f) return;
            w.Heights[i] -= take;

            int j = i + dir;
            if (j >= 0 && j < n)
            {
                float nxw = w.Origin + (j + 0.5f) * Cell;
                float capLim = MathF.Min(Cfg.MaxCap, MathF.Max(0f, w.BaseProfile[j] - TopLimitAt(nxw)));
                float added = MathF.Min(take, MathF.Max(0f, capLim - w.Heights[j]));
                w.Heights[j] += added;
                float overflow = take - added;
                if (overflow > 0f)
                {
                    if (dir > 0) w.ShedR += overflow * Cell;
                    else w.ShedL += overflow * Cell;
                }
            }
            else
            {
                if (dir > 0) w.ShedR += take * Cell * 1.15f;
                else w.ShedL += take * Cell * 1.15f;
            }
        }

        if (dir > 0) { for (int k = n - 1; k >= 0; k--) StepCol(k); }
        else { for (int k = 0; k < n; k++) StepCol(k); }

        float wispProb = Clampf(excess * dt * (w.W / 170f) * 0.14f, 0f, 1.5f);
        int wisps = (int)wispProb + (Frand(0f, 1f) < (wispProb - (int)wispProb) ? 1 : 0);
        for (int k = 0; k < wisps; k++)
        {
            bool atEdge = Frand(0f, 1f) < 0.45f;
            int idx;
            if (atEdge)
            {
                int edgeSpan = Math.Min(n - 1, 10);
                idx = dir > 0 ? (n - 1 - _rng.Next(edgeSpan + 1)) : _rng.Next(edgeSpan + 1);
            }
            else idx = _rng.Next(n);

            if (w.Heights[idx] < 1.3f) continue;
            float cxw = w.Origin + (idx + 0.5f) * Cell;
            float s = w.BaseProfile[idx] - w.Heights[idx];
            if (Occluded(w, cxw, s)) continue;

            w.Heights[idx] = MathF.Max(0f, w.Heights[idx] - 0.08f);
            PushParticle(new Particle
            {
                X = cxw + dir * (atEdge ? 2.5f : 0f),
                Y = s - Frand(0.5f, 2.2f),
                Vx = gx * Frand(1.15f, 1.95f),
                Vy = Frand(-18f, 8f),
                R = Frand(0.65f, 1.55f) * Cfg.FlakeSize,
                M = 0.09f,
                Ph = Frand(0f, 6.283f),
                Life = Frand(0.32f, 0.85f),
                Type = ParticleType.Dust,
                Layer = 1,
                Ignore = 0.12f,
                Spin = Frand(-2f, 2f)
            });

            if (atEdge && Frand(0f, 1f) < 0.35f)
            {
                float r = Frand(0.9f, 1.8f) * Cfg.FlakeSize;
                PushParticle(new Particle
                {
                    X = cxw + dir * 3f,
                    Y = s - 1f,
                    Vx = gx * Frand(0.9f, 1.5f),
                    Vy = Frand(-12f, 14f),
                    R = r,
                    M = MathF.PI * r * r * 0.35f,
                    Ph = Frand(0f, 6.283f),
                    Life = 1f,
                    Type = ParticleType.Clump,
                    Layer = 1,
                    Ignore = 0.18f,
                    Spin = Frand(-5f, 5f)
                });
            }
        }
    }

    private void UpdateIcicles(WinState w, float dt)
    {
        if (!Cfg.Icicles) return;
        if (w.Icicles.Count == 0) InitIcicleSlots(w);
        if (w.Heights.Length == 0) return;

        for (int i = 0; i < w.Icicles.Count; i++)
        {
            var ic = w.Icicles[i];
            float wx = IcicleWorldX(w, ic);
            int col = (int)((wx - w.Origin) / Cell);
            if (col < 0 || col >= w.Heights.Length) continue;

            float localH = 0f;
            int c0 = Math.Max(0, col - 3), c1 = Math.Min(w.Heights.Length - 1, col + 3);
            for (int c = c0; c <= c1; c++) if (w.Heights[c] > localH) localH = w.Heights[c];

            float wy = w.BaseProfile[col];
            if (localH > 5.2f && !Occluded(w, wx, wy + 2f))
            {
                float target = MathF.Min(ic.MaxLen, Cfg.IcicleMaxLen * Clampf((localH - 4f) / 14f, 0.2f, 1f));
                if (ic.Len < target)
                    ic.Len = MathF.Min(target, ic.Len + (0.28f + 0.22f * (localH / MathF.Max(Cfg.MaxCap, 1f))) * dt);
            }
            else if (localH < 1.5f && ic.Len > 0f)
            {
                ic.Len = MathF.Max(0f, ic.Len - 0.55f * dt);
            }
            w.Icicles[i] = ic;
        }
    }

    private void MonBottomAt(float x, out float bottom, out bool inside)
    {
        inside = false;
        bottom = -1e9f;
        for (int i = 0; i < Mons.Count; i++)
        {
            var m = Mons[i];
            if (x >= m.X && x < m.X + m.W && m.Active)
            {
                inside = true;
                float b = m.Y + m.H;
                if (b > bottom) bottom = b;
            }
        }
    }

    private void SpawnFlakes(float dt)
    {
        if (Mons.Count == 0) return;
        double totalArea = 0;
        foreach (var m in Mons) if (m.Active) totalArea += (double)m.W * m.H;
        if (totalArea <= 0) return;

        int flakeBudget = Math.Max(100, (int)(Cfg.MaxParticles * 0.85f));
        var live = new int[Mons.Count];
        for (int i = 0; i < Particles.Count; i++)
        {
            if (Particles[i].Type != ParticleType.Flake) continue;
            float px = Particles[i].X;
            for (int mi = 0; mi < Mons.Count; mi++)
            {
                var m = Mons[mi];
                if (m.Active && px >= m.X && px < m.X + m.W) { live[mi]++; break; }
            }
        }

        for (int i = 0; i < Mons.Count; i++)
        {
            var m = Mons[i];
            if (!m.Active) continue;
            int quota = Math.Max(50, (int)Math.Round(flakeBudget * ((double)m.W * m.H / totalArea)));
            if (live[i] >= quota) continue;

            float x0 = m.X - 60f, x1 = m.X + m.W + 60f;
            for (int j = 0; j < Mons.Count; j++)
            {
                if (i == j || !Mons[j].Active) continue;
                if (MathF.Abs((Mons[j].X + Mons[j].W) - m.X) < 2f) x0 = m.X;
                if (MathF.Abs(Mons[j].X - (m.X + m.W)) < 2f) x1 = m.X + m.W;
            }

            float expect = Cfg.Rate * (m.W * m.H / 1e6f) * dt * 2.2f;
            int n = (int)expect + (Frand(0f, 1f) < (expect - (int)expect) ? 1 : 0);
            n = Math.Min(n, quota - live[i]);
            for (int k = 0; k < n; k++)
            {
                float u = Frand(0f, 1f);
                byte layer = u < 0.35f ? (byte)0 : (u < 0.88f ? (byte)1 : (byte)2);
                float r = Cfg.FlakeSize * (layer == 0 ? Frand(0.55f, 1.05f) : layer == 1 ? Frand(1.0f, 1.85f) : Frand(1.6f, 2.4f));
                PushParticle(new Particle
                {
                    X = Frand(x0, x1),
                    Y = m.Y - Frand(5f, 40f),
                    Vx = 0f,
                    Vy = 30f,
                    R = r,
                    M = MathF.PI * r * r * 0.4f,
                    Ph = Frand(0f, 6.283f),
                    Life = 1f,
                    Type = ParticleType.Flake,
                    Layer = layer,
                    Spin = 0f
                });
            }
        }
    }

    public void Step(float dt)
    {
        Time += dt;
        float t = (float)Time;
        SpawnFlakes(dt);

        float gx = Cfg.Wind + Cfg.Gust * (0.6f * MathF.Sin(t * 0.21f) + 0.4f * MathF.Sin(t * 0.073f + 1.3f));
        CurWind = gx;
        float mspeed = MathF.Sqrt(Mvx * Mvx + Mvy * Mvy);
        bool mouseOn = Cfg.Mouse && CursorValid;

        int count = Particles.Count;
        var span = System.Runtime.InteropServices.CollectionsMarshal.AsSpan(Particles);

        for (int idx = 0; idx < count;)
        {
            ref Particle p = ref span[idx];
            float oy = p.Y;
            CurlWind(p.X, p.Y, t, out float ax, out float ay);
            float depth = p.Layer == 0 ? 0.55f : (p.Layer == 1 ? 1.0f : 1.5f);
            float airx = (gx + ax * 28f * Cfg.Turbulence) * depth;
            float airy = ay * 20f * Cfg.Turbulence * depth;

            if (mouseOn && mspeed > 30f)
            {
                float dx = p.X - Cx, dy = p.Y - Cy, d2 = dx * dx + dy * dy;
                const float R = 95f;
                if (d2 < R * R)
                {
                    float d = MathF.Sqrt(d2) + 1e-3f;
                    float f = (1f - d / R) * (1f - d / R);
                    float sgn = (Mvx * dy - Mvy * dx) > 0f ? -1f : 1f;
                    float tx = -dy / d * sgn, ty = dx / d * sgn;
                    airx += (Mvx * 0.55f + tx * mspeed * 0.4f) * f;
                    airy += (Mvy * 0.55f + ty * mspeed * 0.4f) * f;
                    p.Vx += Mvx * 0.3f * f * dt * 6f;
                    p.Vy += Mvy * 0.3f * f * dt * 6f;
                }
            }

            bool broke = false;
            if (p.Type == ParticleType.Flake)
            {
                float vt = (p.Layer == 0 ? 28f : p.Layer == 1 ? 48f : 95f) + p.R * 6f;
                float k = MathF.Min(1f, 2.2f * dt);
                p.Vx += (airx - p.Vx) * k;
                p.Vy += (vt + airy - p.Vy) * k;
                p.X += (p.Vx + MathF.Sin(p.Ph + t * 1.6f) * 9f * depth) * dt;
                p.Y += p.Vy * dt;
                if (p.Layer == 2) p.Ph += (p.Spin + gx * 0.008f) * dt;
            }
            else if (p.Type == ParticleType.Clump)
            {
                p.Vy += 980f * dt;
                p.Vx += (airx - p.Vx) * MathF.Min(1f, 0.5f * dt);
                p.Vy -= p.Vy * MathF.Min(1f, 0.25f * dt);
                p.X += p.Vx * dt;
                p.Y += p.Vy * dt;
                p.Ph += p.Spin * dt;
                if (p.BreakIn > 0f)
                {
                    p.BreakIn -= dt;
                    if (p.BreakIn <= 0f)
                    {
                        Particle orig = p;
                        int pieces = orig.M > 14f ? 4 : (orig.M > 7f ? 3 : 2);
                        float rem = orig.M;
                        for (int k = 0; k < pieces && rem > 0.3f; k++)
                        {
                            float share = k == pieces - 1 ? rem : rem * Frand(0.28f, 0.52f);
                            rem -= share;
                            float pr = Clampf(MathF.Sqrt(share / (MathF.PI * 0.55f)), 1.1f, 3.6f * Cfg.FlakeSize);
                            PushParticle(new Particle
                            {
                                X = orig.X + Frand(-orig.R, orig.R),
                                Y = orig.Y + Frand(-orig.R * 0.6f, orig.R * 0.6f),
                                Vx = orig.Vx + Frand(-48f, 48f),
                                Vy = orig.Vy + Frand(-28f, 24f),
                                R = pr,
                                M = share,
                                Ph = Frand(0f, 6.283f),
                                Life = 1f,
                                Type = ParticleType.Clump,
                                Layer = 1,
                                Ignore = MathF.Max(0f, orig.Ignore),
                                Spin = Frand(-7.5f, 7.5f)
                            }, true);
                        }
                        EmitDustPuff(orig.X, orig.Y, orig.Vx * 0.45f, orig.Vy * 0.25f, 2, orig.R, 0.1f);
                        span = System.Runtime.InteropServices.CollectionsMarshal.AsSpan(Particles);
                        broke = true;
                    }
                }
            }
            else if (p.Type == ParticleType.Shard)
            {
                p.Vy += 1150f * dt;
                p.Vx += (airx - p.Vx) * MathF.Min(1f, 0.2f * dt);
                p.X += p.Vx * dt;
                p.Y += p.Vy * dt;
                p.Ph += p.Spin * dt;
                p.Life -= dt * 0.6f;
            }
            else
            {
                p.Vy += 240f * dt;
                p.Vx += (airx - p.Vx) * MathF.Min(1f, 2.8f * dt);
                p.Vy += (airy + 32f - p.Vy) * MathF.Min(1f, 1.6f * dt);
                p.X += p.Vx * dt;
                p.Y += p.Vy * dt;
                p.Ph += p.Spin * dt;
                p.Life -= dt * 0.75f;
            }

            if (broke)
            {
                count--;
                if (idx < count) Particles[idx] = Particles[count];
                if (count < Particles.Count - 1) Particles[count] = Particles[^1];
                Particles.RemoveAt(Particles.Count - 1);
                span = System.Runtime.InteropServices.CollectionsMarshal.AsSpan(Particles);
                continue;
            }

            if (p.Ignore > 0f) p.Ignore -= dt;
            bool dead = p.Life <= 0f;
            if (!dead && p.Layer == 1 && p.Ignore <= 0f && p.Vy > -5f && Collide(p, oy))
            {
                dead = true;
                span = System.Runtime.InteropServices.CollectionsMarshal.AsSpan(Particles);
            }

            if (!dead)
            {
                float px = span[idx].X, py = span[idx].Y;
                var ptype = span[idx].Type;
                MonBottomAt(px, out float bottom, out bool inside);
                if (!inside)
                {
                    if (px < WorldMinX - 200f || px > WorldMaxX + 200f || py > WorldMaxY + 60f) dead = true;
                }
                else if (py >= bottom - 1.5f)
                {
                    if (ptype == ParticleType.Clump)
                    {
                        var hit = span[idx];
                        int n = Math.Clamp(2 + (int)(hit.M / 3.2f), 2, 6);
                        EmitDustPuff(hit.X, bottom - 2f, hit.Vx * 0.25f, -MathF.Min(MathF.Abs(hit.Vy) * 0.14f, 45f), n, hit.R * 1.1f, 0.1f);
                    }
                    else if (ptype == ParticleType.Shard)
                    {
                        var hit = span[idx];
                        EmitDustPuff(hit.X, bottom - 2f, hit.Vx * 0.2f, -25f, 3, 2.5f, 0.1f);
                    }
                    dead = (ptype == ParticleType.Clump || ptype == ParticleType.Shard) ? true : (py > bottom + 20f);
                }
            }

            if (dead)
            {
                count--;
                if (idx < count) Particles[idx] = Particles[count];
                if (count < Particles.Count - 1) Particles[count] = Particles[^1];
                Particles.RemoveAt(Particles.Count - 1);
                span = System.Runtime.InteropServices.CollectionsMarshal.AsSpan(Particles);
            }
            else idx++;
        }

        // Update snowdrifts & icicles
        for (int wi = 0; wi < ZTop.Count; wi++)
        {
            var w = ZTop[wi];
            int n = w.Heights.Length;
            float maxCorner = MathF.Min(w.Rounding, w.H * 0.5f);

            if (mouseOn && mspeed > 25f
                && Cx > w.X - 30f && Cx < w.X + w.W + 30f
                && Cy > w.Y - Cfg.MaxCap - 30f && Cy < w.Y + maxCorner + 12f)
            {
                const float R = 26f;
                int i0 = Math.Max(0, (int)((Cx - R - w.Origin) / Cell));
                int i1 = Math.Min(n - 1, (int)((Cx + R - w.Origin) / Cell));
                int dir = Mvx >= 0f ? 1 : -1;
                float sprayM = 0f, sprayX = 0f, sprayY = 0f;
                float spillM = 0f, spillX = 0f, spillY = 0f;
                float plowM = 0f;

                for (int stepIdx = i0; stepIdx <= i1; stepIdx++)
                {
                    int i = dir > 0 ? (i1 - (stepIdx - i0)) : stepIdx;
                    float cxw = w.Origin + (i + 0.5f) * Cell;
                    float s = w.BaseProfile[i] - w.Heights[i];
                    if (w.Heights[i] < 0.05f || Cy < s - 12f || Occluded(w, cxw, s)) continue;

                    float f = 1f - MathF.Abs(cxw - Cx) / R;
                    float resist = 0.45f + Cfg.Cohesion * 0.8f;
                    if (mspeed > 850f)
                    {
                        float take = MathF.Min(w.Heights[i], f * MathF.Min(mspeed, 2400f) * dt * 0.024f / resist);
                        w.Heights[i] -= take;
                        float cm = take * Cell;
                        sprayM += cm; sprayX += cxw * cm; sprayY += s * cm;
                    }
                    else
                    {
                        float depthIn = MathF.Max(0f, Cy - s + 6f);
                        float take = MathF.Min(w.Heights[i], depthIn * f * MathF.Min(1f, MathF.Abs(Mvx) * dt * 0.07f) / resist);
                        int j = i + dir * (2 + (int)(MathF.Abs(Mvx) / 320f));
                        w.Heights[i] -= take;
                        plowM += take * Cell;
                        if (j >= 0 && j < n)
                        {
                            float jxw = w.Origin + (j + 0.5f) * Cell;
                            float capLim = MathF.Min(Cfg.MaxCap, MathF.Max(0f, w.BaseProfile[j] - TopLimitAt(jxw)));
                            float space = MathF.Max(0f, capLim - w.Heights[j]);
                            float add = MathF.Min(take, space);
                            w.Heights[j] += add;
                            float over = (take - add) * Cell;
                            if (over > 0f) { spillM += over; spillX += jxw * over; spillY += (w.BaseProfile[j] - w.Heights[j]) * over; }
                        }
                        else
                        {
                            if (dir < 0) w.ShedL += take * Cell;
                            else w.ShedR += take * Cell;
                        }
                    }
                }

                if (sprayM > 0.05f)
                {
                    float sx = sprayX / sprayM, sy = sprayY / sprayM;
                    float lvx = Clampf(Mvx * 0.40f, -440f, 440f);
                    float lvy = Clampf(Mvy * 0.22f, -160f, 30f) - Frand(65f, 195f);
                    EmitMass(sx, sy, MathF.Max(0.45f, sprayM), lvx, lvy, 5f, 0.25f);
                    EmitDustPuff(sx, sy - 1f, lvx * 0.55f, lvy * 0.45f, Math.Clamp(2 + (int)(sprayM * 0.4f), 2, 7), 8f, 0.2f);
                }
                if (spillM > 0.15f)
                {
                    float sx = spillX / spillM, sy = spillY / spillM;
                    float lvx = Clampf(Mvx * 0.35f, -260f, 260f) + dir * 25f;
                    EmitMass(sx, sy, MathF.Max(0.45f, spillM), lvx, -Frand(35f, 105f), 4f, 0.22f);
                }
                else if (plowM > 0.15f && Frand(0f, 1f) < MathF.Min(0.85f, plowM * 0.35f))
                {
                    EmitDustPuff(Cx, Cy - 2f, Clampf(Mvx * 0.35f, -220f, 220f), -Frand(18f, 65f), 2, 6f, 0.15f);
                }
            }

            // Knock off icicles with a fast swipe
            if (mouseOn && Cfg.Icicles && mspeed > 420f
                && Cx > w.X - 16f && Cx < w.X + w.W + 16f
                && Cy > w.Y - 8f && Cy < w.Y + maxCorner + Cfg.IcicleMaxLen + 10f)
            {
                for (int icIdx = 0; icIdx < w.Icicles.Count; icIdx++)
                {
                    var ic = w.Icicles[icIdx];
                    if (ic.Len < 2.8f) continue;
                    float wx = IcicleWorldX(w, ic), wy = BaseProfileAt(w, wx);
                    if (MathF.Abs(Cx - wx) < 16f && Cy >= wy - 6f && Cy <= wy + ic.Len + 8f)
                    {
                        PushParticle(new Particle
                        {
                            X = wx,
                            Y = wy + ic.Len * 0.5f,
                            Vx = Clampf(Mvx * 0.35f, -320f, 320f),
                            Vy = Clampf(Mvy * 0.2f, -80f, 80f),
                            R = Clampf(ic.Len * 0.4f, 2.2f, 7f),
                            M = 0.2f,
                            Ph = Frand(-0.4f, 0.4f),
                            Life = Frand(1.2f, 2.4f),
                            Type = ParticleType.Shard,
                            Layer = 1,
                            Ignore = 0.25f,
                            Spin = Frand(-8f, 8f)
                        }, true);
                        EmitDustPuff(wx, wy + ic.Len * 0.4f, Clampf(Mvx * 0.25f, -200f, 200f), -25f, 3, 4f, 0.15f);
                        ic.Len = 0f;
                        w.Icicles[icIdx] = ic;
                    }
                }
            }

            ApplySurfaceDrift(w, gx, dt);
            Relax(w, dt);
            UpdateIcicles(w, dt);
        }
    }
}
