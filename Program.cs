using System.Diagnostics;

namespace Winsnowfall;

internal static class Program
{
    private const string EventName = @"Local\Winsnowfall_ToggleEvent";
    private const string MutexName = @"Local\Winsnowfall_SingleInstance";

    [STAThread]
    private static int Main(string[] args)
    {
        bool toggle = false;
        bool generic = false;

        foreach (var arg in args)
        {
            switch (arg)
            {
                case "--toggle": toggle = true; break;
                case "--generic": generic = true; break;
                case "--version":
                    MessageBox.Show("Winsnowfall 0.2.0", "Winsnowfall", MessageBoxButtons.OK, MessageBoxIcon.Information);
                    return 0;
                case "--help":
                case "-h":
                    MessageBox.Show(
                        "Winsnowfall [--toggle] [--generic] [--version]\n\n" +
                        "--toggle   Start snow if stopped, or stop if running\n" +
                        "--generic  Simple click-through snowfall (no window accumulation)\n\n" +
                        $"Config: {Config.ConfigPath}",
                        "Winsnowfall Help", MessageBoxButtons.OK, MessageBoxIcon.Information);
                    return 0;
            }
        }

        // Single-instance check / --toggle
        using var mutex = new Mutex(true, MutexName, out bool createdNew);
        if (!createdNew)
        {
            if (toggle)
            {
                try
                {
                    using var ev = EventWaitHandle.OpenExisting(EventName);
                    ev.Set();
                }
                catch { }
            }
            return 0;
        }

        Native.SetProcessDpiAwarenessContext(Native.DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);

        Native.timeBeginPeriod(1);
        try
        {
            using var stopEvent = new EventWaitHandle(false, EventResetMode.AutoReset, EventName);
            using var ctx = new SnowAppContext(generic, stopEvent);
            Application.Run(ctx);
        }
        finally
        {
            Native.timeEndPeriod(1);
        }
        return 0;
    }
}

internal sealed class SnowAppContext : ApplicationContext
{
    private readonly Simulation _sim = new();
    private readonly Renderer _renderer = new();
    private readonly List<OverlayWindow> _overlays = new();
    private readonly HashSet<IntPtr> _ownHandles = new();
    private readonly EventWaitHandle _stopEvent;
    private readonly NotifyIcon _tray;
    private readonly ToolStripMenuItem _pauseItem;
    private readonly FileSystemWatcher? _watcher;

    private readonly Stopwatch _clock = Stopwatch.StartNew();
    private double _lastFrameSec;
    private double _nextFrameSec;
    private double _lastWinSyncSec = -10;
    private double _lastMonSyncSec = -10;
    private double _lastTopmostSec = -10;
    private bool _paused;
    private bool _disposed;
    private volatile bool _reloadConfig;
    private readonly string _configPath;

    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern bool PeekMessage(out MSG lpMsg, IntPtr hWnd, uint wMsgFilterMin, uint wMsgFilterMax, uint wRemoveMsg);

    [System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
    private struct MSG
    {
        public IntPtr hWnd;
        public uint message;
        public IntPtr wParam;
        public IntPtr lParam;
        public uint time;
        public int ptX;
        public int ptY;
    }

    public SnowAppContext(bool genericMode, EventWaitHandle stopEvent)
    {
        _stopEvent = stopEvent;
        _sim.GenericMode = genericMode;
        _configPath = Config.ConfigPath;
        EnsureDefaultConfig();
        _sim.Cfg = Config.Load(_configPath);

        _watcher = CreateConfigWatcher(_configPath);

        SyncMonitorsAndOverlays();
        _sim.SyncWindows(_ownHandles);

        var menu = new ContextMenuStrip();
        _pauseItem = new ToolStripMenuItem("Пауза", null, (_, _) => TogglePause());
        menu.Items.Add(_pauseItem);
        menu.Items.Add("Открыть настройки (winsnowfall.conf)", null, (_, _) => OpenConfig());
        menu.Items.Add("Перезагрузить настройки", null, (_, _) => _reloadConfig = true);
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("Выход", null, (_, _) => ExitThread());

        _tray = new NotifyIcon
        {
            Icon = CreateSnowflakeIcon(),
            Text = "Winsnowfall",
            ContextMenuStrip = menu,
            Visible = true
        };
        _tray.DoubleClick += (_, _) => TogglePause();

        _lastFrameSec = _clock.Elapsed.TotalSeconds;
        _nextFrameSec = _lastFrameSec;
        Application.Idle += OnApplicationIdle;
    }

    private void EnsureDefaultConfig()
    {
        try
        {
            if (!File.Exists(_configPath))
            {
                string local = Path.Combine(AppContext.BaseDirectory, "winsnowfall.conf");
                if (File.Exists(local) && !string.Equals(local, _configPath, StringComparison.OrdinalIgnoreCase))
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(_configPath)!);
                    File.Copy(local, _configPath, false);
                }
            }
        }
        catch { }
    }

    private FileSystemWatcher? CreateConfigWatcher(string path)
    {
        try
        {
            string? dir = Path.GetDirectoryName(path);
            string file = Path.GetFileName(path);
            if (string.IsNullOrEmpty(dir) || !Directory.Exists(dir)) return null;

            var w = new FileSystemWatcher(dir, file)
            {
                NotifyFilter = NotifyFilters.LastWrite | NotifyFilters.FileName | NotifyFilters.Size
            };
            w.Changed += (_, _) => _reloadConfig = true;
            w.Created += (_, _) => _reloadConfig = true;
            w.Renamed += (_, _) => _reloadConfig = true;
            w.EnableRaisingEvents = true;
            return w;
        }
        catch
        {
            return null;
        }
    }

    private void SyncMonitorsAndOverlays()
    {
        _sim.SyncMonitors();

        // Keep overlay list aligned with current monitors.
        while (_overlays.Count > _sim.Mons.Count)
        {
            var last = _overlays[^1];
            _ownHandles.Remove(last.Handle);
            last.Dispose();
            _overlays.RemoveAt(_overlays.Count - 1);
        }

        for (int i = 0; i < _sim.Mons.Count; i++)
        {
            if (i < _overlays.Count)
            {
                _overlays[i].UpdateMonitor(_sim.Mons[i]);
            }
            else
            {
                var ov = new OverlayWindow(_sim.Mons[i]);
                _overlays.Add(ov);
                _ownHandles.Add(ov.Handle);
            }
        }
    }

    private void OnApplicationIdle(object? sender, EventArgs e)
    {
        while (!_disposed && !PeekMessage(out _, IntPtr.Zero, 0, 0, 0))
        {
            double now = _clock.Elapsed.TotalSeconds;
            double frameInterval = 1.0 / Math.Clamp(_sim.Cfg.Fps, 15, 240);
            if (now < _nextFrameSec)
            {
                double remainMs = (_nextFrameSec - now) * 1000.0;
                if (remainMs > 2.0) Thread.Sleep(1);
                else Thread.SpinWait(64);
                continue;
            }

            _nextFrameSec = now + frameInterval;
            RunFrame(now);
        }
    }

    private void RunFrame(double now)
    {
        if (_disposed) return;

        if (_stopEvent.WaitOne(0))
        {
            ExitThread();
            return;
        }

        if (_reloadConfig)
        {
            _reloadConfig = false;
            _sim.Cfg = Config.Load(_configPath);
            _sim.RecomputeWorldBounds();
        }

        float dt = (float)Math.Clamp(now - _lastFrameSec, 0.001, 0.05);
        _lastFrameSec = now;

        if (now - _lastMonSyncSec >= 2.0)
        {
            _lastMonSyncSec = now;
            SyncMonitorsAndOverlays();
        }

        if (now - _lastWinSyncSec >= 0.016) // ~60 Hz ultra-responsive window tracking
        {
            _lastWinSyncSec = now;
            _sim.SyncWindows(_ownHandles);
        }

        if (now - _lastTopmostSec >= 2.0)
        {
            _lastTopmostSec = now;
            foreach (var ov in _overlays) ov.KeepOnTop();
        }

        if (!_paused)
        {
            _sim.PollCursor();
            _sim.Step(dt);
        }

        foreach (var ov in _overlays)
        {
            ov.Render(_renderer, _sim, _paused);
        }
    }

    private void TogglePause()
    {
        _paused = !_paused;
        _pauseItem.Text = _paused ? "Продолжить" : "Пауза";
        foreach (var ov in _overlays) ov.Render(_renderer, _sim, _paused);
    }

    private void OpenConfig()
    {
        try
        {
            EnsureDefaultConfig();
            Process.Start(new ProcessStartInfo("notepad.exe", $"\"{_configPath}\"") { UseShellExecute = true });
        }
        catch { }
    }

    private static Icon CreateSnowflakeIcon()
    {
        using var bmp = new Bitmap(32, 32);
        using (var g = Graphics.FromImage(bmp))
        {
            g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            g.Clear(Color.Transparent);
            using var pen = new Pen(Color.FromArgb(255, 220, 240, 255), 2.4f)
            {
                StartCap = System.Drawing.Drawing2D.LineCap.Round,
                EndCap = System.Drawing.Drawing2D.LineCap.Round
            };
            float cx = 16f, cy = 16f, r = 12f;
            for (int i = 0; i < 6; i++)
            {
                double a = i * Math.PI / 3.0;
                float ex = cx + (float)Math.Cos(a) * r;
                float ey = cy + (float)Math.Sin(a) * r;
                g.DrawLine(pen, cx, cy, ex, ey);
                float bx = cx + (float)Math.Cos(a) * (r * 0.62f);
                float by = cy + (float)Math.Sin(a) * (r * 0.62f);
                for (int s = -1; s <= 1; s += 2)
                {
                    double a2 = a + s * 0.7;
                    g.DrawLine(pen, bx, by, bx + (float)Math.Cos(a2) * 3.8f, by + (float)Math.Sin(a2) * 3.8f);
                }
            }
        }
        return Icon.FromHandle(bmp.GetHicon());
    }

    protected override void Dispose(bool disposing)
    {
        if (!_disposed && disposing)
        {
            _disposed = true;
            Application.Idle -= OnApplicationIdle;
            _watcher?.Dispose();
            _tray.Visible = false;
            _tray.Dispose();
            foreach (var ov in _overlays) ov.Dispose();
            _overlays.Clear();
        }
        base.Dispose(disposing);
    }
}
