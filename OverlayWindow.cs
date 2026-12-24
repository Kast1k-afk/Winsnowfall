namespace Winsnowfall;

/// <summary>
/// Borderless, topmost, click-through per-monitor layered Win32 overlay backed by a
/// 32-bit premultiplied BGRA DIB section updated via UpdateLayeredWindow.
/// </summary>
public sealed unsafe class OverlayWindow : NativeWindow, IDisposable
{
    public MonitorState Monitor { get; private set; }
    public int Width { get; private set; }
    public int Height { get; private set; }

    private IntPtr _memDc;
    private IntPtr _dib;
    private IntPtr _oldObj;
    private uint* _bits;
    private bool _clearedOnce;

    public OverlayWindow(MonitorState monitor)
    {
        Monitor = monitor;
        Width = Math.Max(1, (int)monitor.W);
        Height = Math.Max(1, (int)monitor.H);

        var cp = new CreateParams
        {
            Caption = "WinsnowfallOverlay",
            X = (int)monitor.X,
            Y = (int)monitor.Y,
            Width = Width,
            Height = Height,
            Style = Native.WS_POPUP,
            ExStyle = Native.WS_EX_LAYERED
                    | Native.WS_EX_TRANSPARENT
                    | Native.WS_EX_TOPMOST
                    | Native.WS_EX_TOOLWINDOW
                    | Native.WS_EX_NOACTIVATE
        };

        CreateHandle(cp);
        CreateBuffer(Width, Height);
        Native.SetWindowPos(Handle, Native.HWND_TOPMOST, (int)monitor.X, (int)monitor.Y, Width, Height,
            Native.SWP_NOACTIVATE | Native.SWP_SHOWWINDOW);
    }

    public void UpdateMonitor(MonitorState monitor)
    {
        Monitor = monitor;
        int w = Math.Max(1, (int)monitor.W);
        int h = Math.Max(1, (int)monitor.H);
        if (w != Width || h != Height)
        {
            DestroyBuffer();
            Width = w;
            Height = h;
            CreateBuffer(w, h);
        }
        Native.SetWindowPos(Handle, Native.HWND_TOPMOST, (int)monitor.X, (int)monitor.Y, Width, Height,
            Native.SWP_NOACTIVATE | Native.SWP_SHOWWINDOW);
        _clearedOnce = false;
    }

    public void Render(Renderer renderer, Simulation sim, bool paused)
    {
        if (Handle == IntPtr.Zero || _bits == null) return;

        bool shouldClear = paused || !Monitor.Active;
        if (shouldClear)
        {
            if (_clearedOnce) return;
            new Span<uint>(_bits, Width * Height).Clear();
            Present();
            _clearedOnce = true;
            return;
        }

        _clearedOnce = false;
        renderer.RenderMonitor(_bits, Width, Height, sim, Monitor);
        Present();
    }

    public void KeepOnTop()
    {
        if (Handle == IntPtr.Zero) return;
        Native.SetWindowPos(Handle, Native.HWND_TOPMOST, 0, 0, 0, 0,
            Native.SWP_NOMOVE | Native.SWP_NOSIZE | Native.SWP_NOACTIVATE);
    }

    private void CreateBuffer(int w, int h)
    {
        IntPtr screenDc = Native.GetDC(IntPtr.Zero);
        _memDc = Native.CreateCompatibleDC(screenDc);
        Native.ReleaseDC(IntPtr.Zero, screenDc);

        var bmi = new Native.BITMAPINFO
        {
            bmiHeader = new Native.BITMAPINFOHEADER
            {
                biSize = (uint)System.Runtime.InteropServices.Marshal.SizeOf<Native.BITMAPINFOHEADER>(),
                biWidth = w,
                biHeight = -h, // top-down DIB
                biPlanes = 1,
                biBitCount = 32,
                biCompression = Native.BI_RGB,
                biSizeImage = (uint)(w * h * 4)
            }
        };

        _dib = Native.CreateDIBSection(_memDc, ref bmi, Native.DIB_RGB_COLORS, out IntPtr pvBits, IntPtr.Zero, 0);
        _bits = (uint*)pvBits;
        _oldObj = Native.SelectObject(_memDc, _dib);
    }

    private void DestroyBuffer()
    {
        if (_memDc != IntPtr.Zero)
        {
            if (_oldObj != IntPtr.Zero) Native.SelectObject(_memDc, _oldObj);
            if (_dib != IntPtr.Zero) Native.DeleteObject(_dib);
            Native.DeleteDC(_memDc);
        }
        _memDc = IntPtr.Zero;
        _dib = IntPtr.Zero;
        _oldObj = IntPtr.Zero;
        _bits = null;
    }

    private void Present()
    {
        var dst = new Native.POINT { X = (int)Monitor.X, Y = (int)Monitor.Y };
        var size = new Native.SIZE { CX = Width, CY = Height };
        var src = new Native.POINT { X = 0, Y = 0 };
        var blend = new Native.BLENDFUNCTION
        {
            BlendOp = Native.AC_SRC_OVER,
            BlendFlags = 0,
            SourceConstantAlpha = 255,
            AlphaFormat = Native.AC_SRC_ALPHA
        };
        Native.UpdateLayeredWindow(Handle, IntPtr.Zero, ref dst, ref size, _memDc, ref src, 0, ref blend, Native.ULW_ALPHA);
    }

    public void Dispose()
    {
        DestroyBuffer();
        if (Handle != IntPtr.Zero) DestroyHandle();
        GC.SuppressFinalize(this);
    }

    ~OverlayWindow() => DestroyBuffer();
}
