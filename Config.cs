using System.Globalization;

namespace Winsnowfall;

public sealed class Config
{
    public List<string> IgnoredWindows { get; set; } = new();
    public float Rate { get; set; } = 190f;
    public float Wind { get; set; } = 14f;
    public float Gust { get; set; } = 30f;
    public float Turbulence { get; set; } = 1.0f;
    public float ReposeDeg { get; set; } = 33f;
    public float Cohesion { get; set; } = 0.55f;
    public float FlakeSize { get; set; } = 1.0f;
    public float MaxCap { get; set; } = 24f;
    public float TopMargin { get; set; } = -1f; // < 0 => auto per monitor
    public int MaxParticles { get; set; } = 6000;
    public int Fps { get; set; } = 120;
    public bool Mouse { get; set; } = true;

    public bool Icicles { get; set; } = true;
    public float IcicleMaxLen { get; set; } = 22f;
    public float Drift { get; set; } = 1.0f;
    public float TintWarmth { get; set; } = 0.15f;
    public float CrestGlint { get; set; } = 0.65f;

    public float TopR { get; set; } = 1.0f;
    public float TopG { get; set; } = 0.914f;
    public float TopB { get; set; } = 0.953f;

    public float MidR { get; set; } = 1.0f;
    public float MidG { get; set; } = 1.0f;
    public float MidB { get; set; } = 1.0f;

    public float ShadowR { get; set; } = 0.863f;
    public float ShadowG { get; set; } = 0.933f;
    public float ShadowB { get; set; } = 1.0f;

    public static string ConfigPath
    {
        get
        {
            string appData = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
                "winsnowfall",
                "winsnowfall.conf");
            if (File.Exists(appData)) return appData;

            string local = Path.Combine(AppContext.BaseDirectory, "winsnowfall.conf");
            if (File.Exists(local)) return local;

            return appData;
        }
    }

    public static Config Load(string path)
    {
        var c = new Config();
        if (!File.Exists(path)) return c;

        try
        {
            foreach (var rawLine in File.ReadAllLines(path))
            {
                string line = rawLine;
                int semi = line.IndexOf(';');
                if (semi >= 0) line = line[..semi];

                int eq = line.IndexOf('=');
                if (eq < 0) continue;

                string k = line[..eq].Trim().ToLowerInvariant();
                string v = line[(eq + 1)..].Trim();
                if (k.Length == 0 || v.Length == 0) continue;

                if (k == "ignore_windows" || k == "ignore_layers")
                {
                    foreach (var part in v.Split(','))
                    {
                        string rule = part.Trim();
                        if (rule.Length == 0 || rule == "*") continue;
                        int star = rule.IndexOf('*');
                        if (star >= 0 && star != rule.Length - 1) continue;
                        c.IgnoredWindows.Add(rule);
                    }
                    continue;
                }

                float.TryParse(v, NumberStyles.Float, CultureInfo.InvariantCulture, out float fv);
                int.TryParse(v, NumberStyles.Integer, CultureInfo.InvariantCulture, out int iv);

                switch (k)
                {
                    case "rate": c.Rate = Math.Clamp(fv, 0f, 2000f); break;
                    case "wind": c.Wind = Math.Clamp(fv, -300f, 300f); break;
                    case "gust": c.Gust = Math.Clamp(fv, 0f, 300f); break;
                    case "turbulence": c.Turbulence = Math.Clamp(fv, 0f, 4f); break;
                    case "repose_deg": c.ReposeDeg = Math.Clamp(fv, 10f, 60f); break;
                    case "cohesion": c.Cohesion = Math.Clamp(fv, 0f, 1f); break;
                    case "flake_size": c.FlakeSize = Math.Clamp(fv, 0.3f, 4f); break;
                    case "max_cap": c.MaxCap = Math.Clamp(fv, 4f, 300f); break;
                    case "top_margin":
                        c.TopMargin = (v.Equals("auto", StringComparison.OrdinalIgnoreCase) || fv < 0f)
                            ? -1f : Math.Clamp(fv, 0f, 300f);
                        break;
                    case "max_particles": c.MaxParticles = Math.Clamp(iv, 200, 50000); break;
                    case "fps": c.Fps = Math.Clamp(iv, 15, 240); break;
                    case "mouse": c.Mouse = ParseBool(v); break;
                    case "icicles": c.Icicles = ParseBool(v); break;
                    case "icicle_max_len": c.IcicleMaxLen = Math.Clamp(fv, 6f, 60f); break;
                    case "drift": c.Drift = Math.Clamp(fv, 0f, 2.5f); break;
                    case "tint_warmth": c.TintWarmth = Math.Clamp(fv, -1f, 1f); break;
                    case "crest_glint": c.CrestGlint = Math.Clamp(fv, 0f, 2f); break;
                    case "color_top":
                        if (ParseHex(v, out float tr, out float tg, out float tb))
                        { c.TopR = tr; c.TopG = tg; c.TopB = tb; }
                        break;
                    case "color_mid":
                        if (ParseHex(v, out float mr, out float mg, out float mb))
                        { c.MidR = mr; c.MidG = mg; c.MidB = mb; }
                        break;
                    case "color_shadow":
                        if (ParseHex(v, out float sr, out float sg, out float sb))
                        { c.ShadowR = sr; c.ShadowG = sg; c.ShadowB = sb; }
                        break;
                }
            }
        }
        catch
        {
            // Keep defaults if config is momentarily locked while being saved.
        }

        return c;
    }

    private static bool ParseBool(string v)
    {
        return v.Equals("true", StringComparison.OrdinalIgnoreCase)
            || v == "1"
            || v.Equals("yes", StringComparison.OrdinalIgnoreCase)
            || v.Equals("on", StringComparison.OrdinalIgnoreCase);
    }

    private static bool ParseHex(string s, out float r, out float g, out float b)
    {
        r = g = b = 1f;
        string h = s.StartsWith('#') ? s[1..] : s;
        if (h.Length != 6) return false;
        if (!uint.TryParse(h, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out uint v)) return false;
        r = ((v >> 16) & 255) / 255f;
        g = ((v >> 8) & 255) / 255f;
        b = (v & 255) / 255f;
        return true;
    }
}
