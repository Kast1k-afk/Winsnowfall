use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::{format_hex, parse_hex, Config};
use crate::win32;

const ID_PRESET_LIGHT: usize = 2001;
const ID_PRESET_MEDIUM: usize = 2002;
const ID_PRESET_BLIZZARD: usize = 2003;

const ID_CHK_IN_WINDOWS: usize = 2101;
const ID_CHK_TASKBAR: usize = 2102;
const ID_CHK_ICICLES: usize = 2103;
const ID_CHK_MOUSE: usize = 2104;

const ID_CMB_FPS: usize = 2201;

const ID_SL_RATE: usize = 2301;
const ID_SL_MAXP: usize = 2302;
const ID_SL_SIZE: usize = 2303;
const ID_SL_CAP: usize = 2304;
const ID_SL_WIND: usize = 2305;
const ID_SL_GUST: usize = 2306;
const ID_SL_DRIFT: usize = 2307;
const ID_SL_WARMTH: usize = 2308;

const ID_ED_TOP: usize = 2401;
const ID_ED_MID: usize = 2402;
const ID_ED_SHADOW: usize = 2403;

const ID_BTN_SAVE: usize = 2501;
const ID_BTN_RESET: usize = 2502;
const ID_BTN_FILE: usize = 2503;
const ID_BTN_CLOSE: usize = 2504;

const FPS_OPTIONS: [u32; 5] = [30, 60, 120, 144, 240];

pub static LIVE_DIRTY: AtomicBool = AtomicBool::new(false);
pub static OPEN_FILE_REQ: AtomicBool = AtomicBool::new(false);

struct UiState {
    hwnd: win32::HWND,
    font: win32::HGDIOBJ,
    font_bold: win32::HGDIOBJ,
    cfg: Config,
    cfg_path: PathBuf,
    updating: bool,

    chk_in_win: win32::HWND,
    chk_taskbar: win32::HWND,
    chk_icicles: win32::HWND,
    chk_mouse: win32::HWND,
    cmb_fps: win32::HWND,

    sl_rate: win32::HWND,
    lbl_rate: win32::HWND,
    sl_maxp: win32::HWND,
    lbl_maxp: win32::HWND,
    sl_size: win32::HWND,
    lbl_size: win32::HWND,
    sl_cap: win32::HWND,
    lbl_cap: win32::HWND,
    sl_wind: win32::HWND,
    lbl_wind: win32::HWND,
    sl_gust: win32::HWND,
    lbl_gust: win32::HWND,
    sl_drift: win32::HWND,
    lbl_drift: win32::HWND,
    sl_warmth: win32::HWND,
    lbl_warmth: win32::HWND,

    ed_top: win32::HWND,
    ed_mid: win32::HWND,
    ed_shadow: win32::HWND,
    lbl_status: win32::HWND,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            hwnd: std::ptr::null_mut(),
            font: std::ptr::null_mut(),
            font_bold: std::ptr::null_mut(),
            cfg: Config::default(),
            cfg_path: PathBuf::new(),
            updating: false,
            chk_in_win: std::ptr::null_mut(),
            chk_taskbar: std::ptr::null_mut(),
            chk_icicles: std::ptr::null_mut(),
            chk_mouse: std::ptr::null_mut(),
            cmb_fps: std::ptr::null_mut(),
            sl_rate: std::ptr::null_mut(),
            lbl_rate: std::ptr::null_mut(),
            sl_maxp: std::ptr::null_mut(),
            lbl_maxp: std::ptr::null_mut(),
            sl_size: std::ptr::null_mut(),
            lbl_size: std::ptr::null_mut(),
            sl_cap: std::ptr::null_mut(),
            lbl_cap: std::ptr::null_mut(),
            sl_wind: std::ptr::null_mut(),
            lbl_wind: std::ptr::null_mut(),
            sl_gust: std::ptr::null_mut(),
            lbl_gust: std::ptr::null_mut(),
            sl_drift: std::ptr::null_mut(),
            lbl_drift: std::ptr::null_mut(),
            sl_warmth: std::ptr::null_mut(),
            lbl_warmth: std::ptr::null_mut(),
            ed_top: std::ptr::null_mut(),
            ed_mid: std::ptr::null_mut(),
            ed_shadow: std::ptr::null_mut(),
            lbl_status: std::ptr::null_mut(),
        }
    }
}

thread_local! {
    static UI: RefCell<UiState> = RefCell::new(UiState::default());
}

fn set_text(hwnd: win32::HWND, s: &str) {
    if hwnd.is_null() {
        return;
    }
    let w = win32::wide(s);
    unsafe { win32::SetWindowTextW(hwnd, w.as_ptr()) };
}

fn get_text(hwnd: win32::HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 64];
    let len = unsafe { win32::GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len > 0 {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    }
}

fn set_font(hwnd: win32::HWND, font: win32::HGDIOBJ) {
    unsafe { win32::SendMessageW(hwnd, win32::WM_SETFONT, font as usize, 1) };
}

fn create_ctrl(
    parent: win32::HWND,
    hinst: win32::HINSTANCE,
    cls: &str,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    font: win32::HGDIOBJ,
) -> win32::HWND {
    let cw = win32::wide(cls);
    let tw = win32::wide(text);
    let hwnd = unsafe {
        win32::CreateWindowExW(
            0,
            cw.as_ptr(),
            tw.as_ptr(),
            win32::WS_CHILD | win32::WS_VISIBLE | style,
            x,
            y,
            w,
            h,
            parent,
            id as win32::HMENU,
            hinst,
            std::ptr::null_mut(),
        )
    };
    set_font(hwnd, font);
    hwnd
}

fn make_slider(
    parent: win32::HWND,
    hinst: win32::HINSTANCE,
    title: &str,
    y: i32,
    min: i32,
    max: i32,
    id: usize,
    font: win32::HGDIOBJ,
) -> (win32::HWND, win32::HWND) {
    create_ctrl(parent, hinst, "STATIC", title, win32::SS_LEFT, 16, y + 3, 155, 20, 0, font);
    let sl = create_ctrl(
        parent,
        hinst,
        "msctls_trackbar32",
        "",
        win32::TBS_HORZ | win32::TBS_NOTICKS | win32::WS_TABSTOP,
        175,
        y,
        205,
        24,
        id,
        font,
    );
    unsafe {
        win32::SendMessageW(sl, win32::TBM_SETRANGEMIN, 0, min as isize);
        win32::SendMessageW(sl, win32::TBM_SETRANGEMAX, 1, max as isize);
    }
    let lbl = create_ctrl(parent, hinst, "STATIC", "", win32::SS_RIGHT, 385, y + 3, 62, 20, 0, font);
    (sl, lbl)
}

fn set_slider(sl: win32::HWND, val: i32) {
    unsafe { win32::SendMessageW(sl, win32::TBM_SETPOS, 1, val as isize) };
}

fn get_slider(sl: win32::HWND) -> i32 {
    unsafe { win32::SendMessageW(sl, win32::TBM_GETPOS, 0, 0) as i32 }
}

fn set_check(chk: win32::HWND, on: bool) {
    let v = if on { win32::BST_CHECKED } else { win32::BST_UNCHECKED };
    unsafe { win32::SendMessageW(chk, win32::BM_SETCHECK, v, 0) };
}

fn get_check(chk: win32::HWND) -> bool {
    unsafe { win32::SendMessageW(chk, win32::BM_GETCHECK, 0, 0) as usize == win32::BST_CHECKED }
}

fn sync_controls_from_cfg(st: &mut UiState) {
    st.updating = true;
    let c = &st.cfg;
    set_slider(st.sl_rate, c.rate as i32);
    set_text(st.lbl_rate, &format!("{:.0}", c.rate));
    set_slider(st.sl_maxp, c.max_particles as i32);
    set_text(st.lbl_maxp, &format!("{}", c.max_particles));
    set_slider(st.sl_size, (c.flake_size * 100.0).round() as i32);
    set_text(st.lbl_size, &format!("{:.2}x", c.flake_size));
    set_slider(st.sl_cap, c.max_cap as i32);
    set_text(st.lbl_cap, &format!("{:.0} px", c.max_cap));
    set_slider(st.sl_wind, c.wind as i32);
    set_text(st.lbl_wind, &format!("{:.0}", c.wind));
    set_slider(st.sl_gust, c.gust as i32);
    set_text(st.lbl_gust, &format!("{:.0}", c.gust));
    set_slider(st.sl_drift, (c.drift * 100.0).round() as i32);
    set_text(st.lbl_drift, &format!("{:.2}", c.drift));
    set_slider(st.sl_warmth, (c.tint_warmth * 100.0).round() as i32);
    set_text(st.lbl_warmth, &format!("{:+.2}", c.tint_warmth));

    set_check(st.chk_in_win, c.snow_in_windows);
    set_check(st.chk_taskbar, c.taskbar_snow);
    set_check(st.chk_icicles, c.icicles);
    set_check(st.chk_mouse, c.mouse);

    let fps_idx = FPS_OPTIONS
        .iter()
        .position(|&f| f == c.fps)
        .unwrap_or(2);
    unsafe { win32::SendMessageW(st.cmb_fps, win32::CB_SETCURSEL, fps_idx, 0) };

    set_text(st.ed_top, &format_hex(c.top));
    set_text(st.ed_mid, &format_hex(c.mid));
    set_text(st.ed_shadow, &format_hex(c.shadow));
    st.updating = false;
}

fn read_controls_into_cfg(st: &mut UiState) {
    if st.updating {
        return;
    }
    let rate = get_slider(st.sl_rate) as f32;
    let maxp = get_slider(st.sl_maxp) as usize;
    let size = (get_slider(st.sl_size) as f32 / 100.0).clamp(0.3, 4.0);
    let cap = get_slider(st.sl_cap) as f32;
    let wind = get_slider(st.sl_wind) as f32;
    let gust = get_slider(st.sl_gust) as f32;
    let drift = (get_slider(st.sl_drift) as f32 / 100.0).clamp(0.0, 2.5);
    let warmth = (get_slider(st.sl_warmth) as f32 / 100.0).clamp(-1.0, 1.0);

    st.cfg.rate = rate;
    st.cfg.max_particles = maxp.clamp(200, 25000);
    st.cfg.flake_size = size;
    st.cfg.max_cap = cap;
    st.cfg.wind = wind;
    st.cfg.gust = gust;
    st.cfg.drift = drift;
    st.cfg.tint_warmth = warmth;

    st.cfg.snow_in_windows = get_check(st.chk_in_win);
    st.cfg.taskbar_snow = get_check(st.chk_taskbar);
    st.cfg.icicles = get_check(st.chk_icicles);
    st.cfg.mouse = get_check(st.chk_mouse);

    let sel = unsafe { win32::SendMessageW(st.cmb_fps, win32::CB_GETCURSEL, 0, 0) } as usize;
    if sel < FPS_OPTIONS.len() {
        st.cfg.fps = FPS_OPTIONS[sel];
    }

    if let Some(c) = parse_hex(get_text(st.ed_top).trim()) {
        st.cfg.top = c;
    }
    if let Some(c) = parse_hex(get_text(st.ed_mid).trim()) {
        st.cfg.mid = c;
    }
    if let Some(c) = parse_hex(get_text(st.ed_shadow).trim()) {
        st.cfg.shadow = c;
    }

    set_text(st.lbl_rate, &format!("{:.0}", st.cfg.rate));
    set_text(st.lbl_maxp, &format!("{}", st.cfg.max_particles));
    set_text(st.lbl_size, &format!("{:.2}x", st.cfg.flake_size));
    set_text(st.lbl_cap, &format!("{:.0} px", st.cfg.max_cap));
    set_text(st.lbl_wind, &format!("{:.0}", st.cfg.wind));
    set_text(st.lbl_gust, &format!("{:.0}", st.cfg.gust));
    set_text(st.lbl_drift, &format!("{:.2}", st.cfg.drift));
    set_text(st.lbl_warmth, &format!("{:+.2}", st.cfg.tint_warmth));
    set_text(st.lbl_status, "Применено на лету (не сохранено)");
    LIVE_DIRTY.store(true, Ordering::Relaxed);
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: win32::HWND,
    msg: win32::UINT,
    wparam: win32::WPARAM,
    _lparam: win32::LPARAM,
) -> win32::LRESULT {
    match msg {
        win32::WM_HSCROLL => {
            UI.with(|cell| {
                let mut st = cell.borrow_mut();
                read_controls_into_cfg(&mut st);
            });
            0
        }
        win32::WM_COMMAND => {
            let id = wparam & 0xFFFF;
            let code = (wparam >> 16) & 0xFFFF;
            UI.with(|cell| {
                let mut st = cell.borrow_mut();
                match id {
                    ID_PRESET_LIGHT => {
                        st.cfg.apply_preset("light");
                        sync_controls_from_cfg(&mut st);
                        set_text(st.lbl_status, "Пресет «Лёгкий» применён");
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                    }
                    ID_PRESET_MEDIUM => {
                        st.cfg.apply_preset("medium");
                        sync_controls_from_cfg(&mut st);
                        set_text(st.lbl_status, "Пресет «Средний» применён");
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                    }
                    ID_PRESET_BLIZZARD => {
                        st.cfg.apply_preset("blizzard");
                        sync_controls_from_cfg(&mut st);
                        set_text(st.lbl_status, "Пресет «Метель» применён");
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                    }
                    ID_CHK_IN_WINDOWS | ID_CHK_TASKBAR | ID_CHK_ICICLES | ID_CHK_MOUSE => {
                        read_controls_into_cfg(&mut st);
                    }
                    ID_CMB_FPS if code == win32::CBN_SELCHANGE => {
                        read_controls_into_cfg(&mut st);
                    }
                    ID_ED_TOP | ID_ED_MID | ID_ED_SHADOW if code == win32::EN_CHANGE => {
                        read_controls_into_cfg(&mut st);
                    }
                    ID_BTN_SAVE => {
                        read_controls_into_cfg(&mut st);
                        match st.cfg.save(&st.cfg_path) {
                            Ok(_) => set_text(st.lbl_status, "Сохранено в winsnowfall.conf"),
                            Err(_) => set_text(st.lbl_status, "Ошибка сохранения файла!"),
                        }
                    }
                    ID_BTN_RESET => {
                        let d = Config::default();
                        st.cfg = d;
                        sync_controls_from_cfg(&mut st);
                        set_text(st.lbl_status, "Сброшено на значения по умолчанию");
                        LIVE_DIRTY.store(true, Ordering::Relaxed);
                    }
                    ID_BTN_FILE => {
                        OPEN_FILE_REQ.store(true, Ordering::Relaxed);
                    }
                    ID_BTN_CLOSE => {
                        win32::ShowWindow(hwnd, win32::SW_HIDE);
                    }
                    _ => {}
                }
            });
            0
        }
        win32::WM_CLOSE => {
            win32::ShowWindow(hwnd, win32::SW_HIDE);
            0
        }
        _ => win32::DefWindowProcW(hwnd, msg, wparam, _lparam),
    }
}

pub fn take_live_config() -> Option<Config> {
    if LIVE_DIRTY.swap(false, Ordering::Relaxed) {
        Some(UI.with(|cell| cell.borrow().cfg.clone()))
    } else {
        None
    }
}

pub fn show_settings(hinst: win32::HINSTANCE, current_cfg: &Config, cfg_path: &PathBuf) {
    UI.with(|cell| {
        let mut st = cell.borrow_mut();
        st.cfg = current_cfg.clone();
        st.cfg_path = cfg_path.clone();

        if st.hwnd.is_null() {
            unsafe { win32::InitCommonControls() };
            let cls = win32::wide("WinsnowfallSettingsClass");
            let wc = win32::WNDCLASSEXW {
                cbSize: std::mem::size_of::<win32::WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(settings_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: std::ptr::null_mut(),
                hCursor: unsafe { win32::LoadCursorW(std::ptr::null_mut(), win32::IDC_ARROW as win32::LPCWSTR) },
                hbrBackground: (win32::COLOR_BTNFACE + 1) as win32::HBRUSH,
                lpszMenuName: std::ptr::null(),
                lpszClassName: cls.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            unsafe { win32::RegisterClassExW(&wc) };

            let w = 480;
            let h = 560;
            let sx = unsafe { win32::GetSystemMetrics(win32::SM_CXSCREEN) };
            let sy = unsafe { win32::GetSystemMetrics(win32::SM_CYSCREEN) };
            let x = (sx - w) / 2;
            let y = (sy - h) / 2;
            let title = win32::wide("Winsnowfall — Настройки");
            let hwnd = unsafe {
                win32::CreateWindowExW(
                    0,
                    cls.as_ptr(),
                    title.as_ptr(),
                    win32::WS_OVERLAPPED | win32::WS_CAPTION | win32::WS_SYSMENU | win32::WS_MINIMIZEBOX,
                    x,
                    y,
                    w,
                    h,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    hinst,
                    std::ptr::null_mut(),
                )
            };
            st.hwnd = hwnd;

            let face = win32::wide("Segoe UI");
            let font = unsafe {
                win32::CreateFontW(-13, 0, 0, 0, win32::FW_NORMAL, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::CLEARTYPE_QUALITY, 0, face.as_ptr())
            };
            let font_bold = unsafe {
                win32::CreateFontW(-13, 0, 0, 0, win32::FW_SEMIBOLD, 0, 0, 0, win32::DEFAULT_CHARSET, 0, 0, win32::CLEARTYPE_QUALITY, 0, face.as_ptr())
            };
            st.font = font;
            st.font_bold = font_bold;

            // Presets row
            create_ctrl(hwnd, hinst, "STATIC", "Пресеты:", win32::SS_LEFT, 16, 16, 70, 20, 0, font_bold);
            create_ctrl(hwnd, hinst, "BUTTON", "Лёгкий", win32::BS_PUSHBUTTON | win32::WS_TABSTOP, 95, 11, 105, 28, ID_PRESET_LIGHT, font);
            create_ctrl(hwnd, hinst, "BUTTON", "Средний", win32::BS_PUSHBUTTON | win32::WS_TABSTOP, 210, 11, 110, 28, ID_PRESET_MEDIUM, font);
            create_ctrl(hwnd, hinst, "BUTTON", "Метель", win32::BS_PUSHBUTTON | win32::WS_TABSTOP, 330, 11, 115, 28, ID_PRESET_BLIZZARD, font);

            // Sliders
            let (sl, lbl) = make_slider(hwnd, hinst, "Интенсивность снега", 54, 0, 1000, ID_SL_RATE, font);
            st.sl_rate = sl; st.lbl_rate = lbl;
            let (sl, lbl) = make_slider(hwnd, hinst, "Максимум частиц", 84, 200, 20000, ID_SL_MAXP, font);
            st.sl_maxp = sl; st.lbl_maxp = lbl;
            let (sl, lbl) = make_slider(hwnd, hinst, "Размер частиц", 114, 30, 250, ID_SL_SIZE, font);
            st.sl_size = sl; st.lbl_size = lbl;
            let (sl, lbl) = make_slider(hwnd, hinst, "Высота сугробов", 144, 4, 80, ID_SL_CAP, font);
            st.sl_cap = sl; st.lbl_cap = lbl;
            let (sl, lbl) = make_slider(hwnd, hinst, "Ветер (px/s)", 174, -150, 150, ID_SL_WIND, font);
            st.sl_wind = sl; st.lbl_wind = lbl;
            let (sl, lbl) = make_slider(hwnd, hinst, "Порывы ветра", 204, 0, 150, ID_SL_GUST, font);
            st.sl_gust = sl; st.lbl_gust = lbl;
            let (sl, lbl) = make_slider(hwnd, hinst, "Позёмка (drift)", 234, 0, 250, ID_SL_DRIFT, font);
            st.sl_drift = sl; st.lbl_drift = lbl;
            let (sl, lbl) = make_slider(hwnd, hinst, "Оттенок света", 264, -100, 100, ID_SL_WARMTH, font);
            st.sl_warmth = sl; st.lbl_warmth = lbl;

            // FPS dropdown
            create_ctrl(hwnd, hinst, "STATIC", "Частота кадров (FPS)", win32::SS_LEFT, 16, 300, 155, 20, 0, font);
            let cmb = create_ctrl(
                hwnd,
                hinst,
                "COMBOBOX",
                "",
                win32::CBS_DROPDOWNLIST | win32::WS_TABSTOP,
                175,
                296,
                110,
                140,
                ID_CMB_FPS,
                font,
            );
            for f in FPS_OPTIONS {
                let fw = win32::wide(&format!("{} FPS", f));
                unsafe { win32::SendMessageW(cmb, win32::CB_ADDSTRING, 0, fw.as_ptr() as isize) };
            }
            st.cmb_fps = cmb;

            // Checkboxes
            st.chk_in_win = create_ctrl(
                hwnd, hinst, "BUTTON", "Снег внутри окон (выкл = только за окнами)",
                win32::BS_AUTOCHECKBOX | win32::WS_TABSTOP, 16, 336, 430, 22, ID_CHK_IN_WINDOWS, font,
            );
            st.chk_taskbar = create_ctrl(
                hwnd, hinst, "BUTTON", "Снег на нижней панели задач",
                win32::BS_AUTOCHECKBOX | win32::WS_TABSTOP, 16, 362, 220, 22, ID_CHK_TASKBAR, font,
            );
            st.chk_icicles = create_ctrl(
                hwnd, hinst, "BUTTON", "Сосульки на окнах",
                win32::BS_AUTOCHECKBOX | win32::WS_TABSTOP, 245, 362, 200, 22, ID_CHK_ICICLES, font,
            );
            st.chk_mouse = create_ctrl(
                hwnd, hinst, "BUTTON", "Реакция на мышь",
                win32::BS_AUTOCHECKBOX | win32::WS_TABSTOP, 16, 388, 220, 22, ID_CHK_MOUSE, font,
            );

            // Colors
            create_ctrl(hwnd, hinst, "STATIC", "Палитра (HEX):", win32::SS_LEFT, 16, 422, 100, 20, 0, font_bold);
            create_ctrl(hwnd, hinst, "STATIC", "Верх:", win32::SS_LEFT, 120, 422, 38, 20, 0, font);
            st.ed_top = create_ctrl(hwnd, hinst, "EDIT", "", win32::WS_BORDER | win32::ES_AUTOHSCROLL | win32::WS_TABSTOP, 158, 419, 68, 22, ID_ED_TOP, font);
            create_ctrl(hwnd, hinst, "STATIC", "Снег:", win32::SS_LEFT, 234, 422, 38, 20, 0, font);
            st.ed_mid = create_ctrl(hwnd, hinst, "EDIT", "", win32::WS_BORDER | win32::ES_AUTOHSCROLL | win32::WS_TABSTOP, 272, 419, 68, 22, ID_ED_MID, font);
            create_ctrl(hwnd, hinst, "STATIC", "Тень:", win32::SS_LEFT, 348, 422, 38, 20, 0, font);
            st.ed_shadow = create_ctrl(hwnd, hinst, "EDIT", "", win32::WS_BORDER | win32::ES_AUTOHSCROLL | win32::WS_TABSTOP, 386, 419, 68, 22, ID_ED_SHADOW, font);

            // Status
            st.lbl_status = create_ctrl(hwnd, hinst, "STATIC", "Изменения применяются сразу на лету", win32::SS_LEFT, 16, 452, 435, 18, 0, font);

            // Bottom buttons
            create_ctrl(hwnd, hinst, "BUTTON", "Сохранить", win32::BS_PUSHBUTTON | win32::WS_TABSTOP, 16, 478, 110, 32, ID_BTN_SAVE, font_bold);
            create_ctrl(hwnd, hinst, "BUTTON", "Сбросить", win32::BS_PUSHBUTTON | win32::WS_TABSTOP, 134, 478, 95, 32, ID_BTN_RESET, font);
            create_ctrl(hwnd, hinst, "BUTTON", "Открыть файл", win32::BS_PUSHBUTTON | win32::WS_TABSTOP, 237, 478, 110, 32, ID_BTN_FILE, font);
            create_ctrl(hwnd, hinst, "BUTTON", "Закрыть", win32::BS_PUSHBUTTON | win32::WS_TABSTOP, 355, 478, 95, 32, ID_BTN_CLOSE, font);
        }

        sync_controls_from_cfg(&mut st);
        set_text(st.lbl_status, "Изменения применяются сразу на лету");
        unsafe {
            win32::ShowWindow(st.hwnd, win32::SW_SHOW);
            win32::SetForegroundWindow(st.hwnd);
        }
    });
}
