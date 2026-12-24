#![windows_subsystem = "windows"]

mod config;
mod renderer;
mod settings_ui;
mod sim;
mod win32;

use std::collections::HashSet;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use config::{config_path, file_mtime, Config};
use renderer::Renderer;
use sim::{MonitorState, Simulation};

static PAUSED: AtomicBool = AtomicBool::new(false);
static RELOAD_CFG: AtomicBool = AtomicBool::new(false);
static OPEN_SETTINGS_REQ: AtomicBool = AtomicBool::new(false);
static EXIT_REQ: AtomicBool = AtomicBool::new(false);

struct OverlayWindow {
    hwnd: win32::HWND,
    mem_dc: win32::HDC,
    dib: win32::HBITMAP,
    old_obj: win32::HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
    monitor: MonitorState,
    cleared_once: bool,
}

impl OverlayWindow {
    fn new(class_name: &[u16], hinst: win32::HINSTANCE, mon: MonitorState) -> Self {
        let w = (mon.w as i32).max(1);
        let h = (mon.h as i32).max(1);
        let title = win32::wide("WinsnowfallOverlay");
        let hwnd = unsafe {
            win32::CreateWindowExW(
                win32::WS_EX_LAYERED
                    | win32::WS_EX_TRANSPARENT
                    | win32::WS_EX_TOPMOST
                    | win32::WS_EX_TOOLWINDOW
                    | win32::WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                title.as_ptr(),
                win32::WS_POPUP,
                mon.x as i32,
                mon.y as i32,
                w,
                h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null_mut(),
            )
        };

        let mut ov = Self {
            hwnd,
            mem_dc: std::ptr::null_mut(),
            dib: std::ptr::null_mut(),
            old_obj: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            width: w,
            height: h,
            monitor: mon,
            cleared_once: false,
        };
        ov.create_buffer(w, h);
        unsafe {
            win32::SetWindowPos(
                hwnd,
                win32::HWND_TOPMOST,
                ov.monitor.x as i32,
                ov.monitor.y as i32,
                w,
                h,
                win32::SWP_NOACTIVATE | win32::SWP_SHOWWINDOW,
            );
        }
        ov
    }

    fn create_buffer(&mut self, w: i32, h: i32) {
        unsafe {
            let screen_dc = win32::GetDC(std::ptr::null_mut());
            self.mem_dc = win32::CreateCompatibleDC(screen_dc);
            win32::ReleaseDC(std::ptr::null_mut(), screen_dc);

            let bmi = win32::BITMAPINFO {
                bmiHeader: win32::BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<win32::BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: win32::BI_RGB,
                    biSizeImage: (w * h * 4) as u32,
                    ..Default::default()
                },
                bmiColors: [0],
            };
            let mut pv_bits: *mut c_void = std::ptr::null_mut();
            self.dib = win32::CreateDIBSection(
                self.mem_dc,
                &bmi,
                win32::DIB_RGB_COLORS,
                &mut pv_bits,
                std::ptr::null_mut(),
                0,
            );
            self.bits = pv_bits as *mut u32;
            self.old_obj = win32::SelectObject(self.mem_dc, self.dib);
        }
    }

    fn destroy_buffer(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() {
                if !self.old_obj.is_null() {
                    win32::SelectObject(self.mem_dc, self.old_obj);
                }
                if !self.dib.is_null() {
                    win32::DeleteObject(self.dib);
                }
                win32::DeleteDC(self.mem_dc);
            }
        }
        self.mem_dc = std::ptr::null_mut();
        self.dib = std::ptr::null_mut();
        self.old_obj = std::ptr::null_mut();
        self.bits = std::ptr::null_mut();
    }

    fn update_monitor(&mut self, mon: MonitorState) {
        let w = (mon.w as i32).max(1);
        let h = (mon.h as i32).max(1);
        if w != self.width || h != self.height {
            self.destroy_buffer();
            self.width = w;
            self.height = h;
            self.create_buffer(w, h);
        }
        self.monitor = mon;
        unsafe {
            win32::SetWindowPos(
                self.hwnd,
                win32::HWND_TOPMOST,
                self.monitor.x as i32,
                self.monitor.y as i32,
                w,
                h,
                win32::SWP_NOACTIVATE | win32::SWP_SHOWWINDOW,
            );
        }
        self.cleared_once = false;
    }

    fn keep_on_top(&self) {
        unsafe {
            win32::SetWindowPos(
                self.hwnd,
                win32::HWND_TOPMOST,
                0,
                0,
                0,
                0,
                win32::SWP_NOMOVE | win32::SWP_NOSIZE | win32::SWP_NOACTIVATE,
            );
        }
    }

    fn present(&self) {
        let dst = win32::POINT {
            x: self.monitor.x as i32,
            y: self.monitor.y as i32,
        };
        let size = win32::SIZE {
            cx: self.width,
            cy: self.height,
        };
        let src = win32::POINT { x: 0, y: 0 };
        let blend = win32::BLENDFUNCTION {
            BlendOp: win32::AC_SRC_OVER,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: win32::AC_SRC_ALPHA,
        };
        unsafe {
            win32::UpdateLayeredWindow(
                self.hwnd,
                std::ptr::null_mut(),
                &dst,
                &size,
                self.mem_dc,
                &src,
                0,
                &blend,
                win32::ULW_ALPHA,
            );
        }
    }

    fn render(&mut self, renderer: &mut Renderer, sim: &Simulation, paused: bool) {
        if self.bits.is_null() {
            return;
        }
        let len = (self.width * self.height) as usize;
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, len) };
        if paused || !self.monitor.active() {
            if self.cleared_once {
                return;
            }
            pixels.fill(0);
            self.present();
            self.cleared_once = true;
            return;
        }
        self.cleared_once = false;
        renderer.render_monitor(pixels, self.width as usize, self.height as usize, sim, &self.monitor);
        self.present();
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        self.destroy_buffer();
        if !self.hwnd.is_null() {
            unsafe {
                win32::DestroyWindow(self.hwnd);
            }
            self.hwnd = std::ptr::null_mut();
        }
    }
}

fn create_snowflake_icon() -> win32::HICON {
    let mut color = [0u32; 32 * 32];
    let mut mask = [0xFFu8; 32 * 4];
    let (cx, cy) = (15.5f32, 15.5f32);
    for y in 0..32 {
        for x in 0..32 {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let r = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx);
            let spoke = ((ang * 3.0).cos()).abs();
            let on_main = r < 12.0 && spoke > 0.92;
            let on_dot = r < 2.6;
            if on_main || on_dot {
                let a = if on_dot { 1.0 } else { ((12.5 - r) * 0.6).clamp(0.4, 1.0) };
                let ia = (a * 255.0) as u32;
                color[y * 32 + x] = (ia << 24) | (220 << 16) | (240 << 8) | 255;
                mask[y * 4 + (x / 8)] &= !(1 << (7 - (x % 8)));
            }
        }
    }
    unsafe {
        let hbm_color = win32::CreateBitmap(32, 32, 1, 32, color.as_ptr() as *const c_void);
        let hbm_mask = win32::CreateBitmap(32, 32, 1, 1, mask.as_ptr() as *const c_void);
        let ii = win32::ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = win32::CreateIconIndirect(&ii);
        win32::DeleteObject(hbm_color);
        win32::DeleteObject(hbm_mask);
        icon
    }
}

fn show_tray_menu(hwnd: win32::HWND) {
    unsafe {
        let menu = win32::CreatePopupMenu();
        let settings_txt = win32::wide("Настройки...");
        let pause_txt = win32::wide(if PAUSED.load(Ordering::Relaxed) {
            "Продолжить"
        } else {
            "Пауза"
        });
        let cfg_txt = win32::wide("Открыть winsnowfall.conf");
        let rel_txt = win32::wide("Перезагрузить настройки");
        let exit_txt = win32::wide("Выход");

        win32::AppendMenuW(menu, win32::MF_STRING, win32::ID_SETTINGS, settings_txt.as_ptr());
        win32::AppendMenuW(menu, win32::MF_SEPARATOR, 0, std::ptr::null());
        win32::AppendMenuW(menu, win32::MF_STRING, win32::ID_PAUSE, pause_txt.as_ptr());
        win32::AppendMenuW(menu, win32::MF_STRING, win32::ID_CONFIG, cfg_txt.as_ptr());
        win32::AppendMenuW(menu, win32::MF_STRING, win32::ID_RELOAD, rel_txt.as_ptr());
        win32::AppendMenuW(menu, win32::MF_SEPARATOR, 0, std::ptr::null());
        win32::AppendMenuW(menu, win32::MF_STRING, win32::ID_EXIT, exit_txt.as_ptr());

        let mut pt = win32::POINT::default();
        win32::GetCursorPos(&mut pt);
        win32::SetForegroundWindow(hwnd);
        let cmd = win32::TrackPopupMenu(
            menu,
            win32::TPM_RIGHTBUTTON | win32::TPM_RETURNCMD | win32::TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        ) as usize;
        win32::DestroyMenu(menu);

        match cmd {
            win32::ID_SETTINGS => OPEN_SETTINGS_REQ.store(true, Ordering::Relaxed),
            win32::ID_PAUSE => {
                let p = PAUSED.load(Ordering::Relaxed);
                PAUSED.store(!p, Ordering::Relaxed);
            }
            win32::ID_CONFIG => open_config(&config_path()),
            win32::ID_RELOAD => RELOAD_CFG.store(true, Ordering::Relaxed),
            win32::ID_EXIT => EXIT_REQ.store(true, Ordering::Relaxed),
            _ => {}
        }
    }
}

fn open_config(path: &PathBuf) {
    ensure_default_config(path);
    let op = win32::wide("open");
    let file = win32::wide("notepad.exe");
    let param = win32::wide(&format!("\"{}\"", path.display()));
    unsafe {
        win32::ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            param.as_ptr(),
            std::ptr::null(),
            win32::SW_SHOWNORMAL,
        );
    }
}

fn ensure_default_config(path: &PathBuf) {
    if path.exists() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let local = dir.join("winsnowfall.conf");
            if local.exists() && local != *path {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::copy(local, path);
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: win32::HWND,
    msg: win32::UINT,
    wparam: win32::WPARAM,
    lparam: win32::LPARAM,
) -> win32::LRESULT {
    match msg {
        win32::WM_TRAYICON => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == win32::WM_RBUTTONUP {
                show_tray_menu(hwnd);
            } else if ev == win32::WM_LBUTTONDBLCLK {
                let p = PAUSED.load(Ordering::Relaxed);
                PAUSED.store(!p, Ordering::Relaxed);
            }
            0
        }
        win32::WM_COMMAND => {
            match wparam & 0xFFFF {
                win32::ID_SETTINGS => OPEN_SETTINGS_REQ.store(true, Ordering::Relaxed),
                win32::ID_PAUSE => {
                    let p = PAUSED.load(Ordering::Relaxed);
                    PAUSED.store(!p, Ordering::Relaxed);
                }
                win32::ID_CONFIG => open_config(&config_path()),
                win32::ID_RELOAD => RELOAD_CFG.store(true, Ordering::Relaxed),
                win32::ID_EXIT => EXIT_REQ.store(true, Ordering::Relaxed),
                _ => {}
            }
            0
        }
        win32::WM_DESTROY => {
            win32::PostQuitMessage(0);
            0
        }
        _ => win32::DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn sync_overlays(
    class_name: &[u16],
    hinst: win32::HINSTANCE,
    sim: &mut Simulation,
    overlays: &mut Vec<OverlayWindow>,
    own_handles: &mut HashSet<usize>,
) {
    sim.sync_monitors();
    while overlays.len() > sim.mons.len() {
        if let Some(ov) = overlays.pop() {
            own_handles.remove(&(ov.hwnd as usize));
        }
    }
    for (i, m) in sim.mons.iter().enumerate() {
        if i < overlays.len() {
            overlays[i].update_monitor(m.clone());
        } else {
            let ov = OverlayWindow::new(class_name, hinst, m.clone());
            own_handles.insert(ov.hwnd as usize);
            overlays.push(ov);
        }
    }
}

fn main() {
    let mut toggle = false;
    let mut generic = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--toggle" => toggle = true,
            "--generic" => generic = true,
            "--version" => {
                let text = win32::wide("Winsnowfall 0.3.2 (Rust edition)");
                let cap = win32::wide("Winsnowfall");
                unsafe { win32::MessageBoxW(std::ptr::null_mut(), text.as_ptr(), cap.as_ptr(), win32::MB_OK | win32::MB_ICONINFORMATION) };
                return;
            }
            "--help" | "-h" => {
                let text = win32::wide(&format!(
                    "Winsnowfall [--toggle] [--generic] [--version]\n\n--toggle   Start snow if stopped, or stop if running\n--generic  Simple click-through snowfall\n\nConfig: {}",
                    config_path().display()
                ));
                let cap = win32::wide("Winsnowfall Help");
                unsafe { win32::MessageBoxW(std::ptr::null_mut(), text.as_ptr(), cap.as_ptr(), win32::MB_OK | win32::MB_ICONINFORMATION) };
                return;
            }
            _ => {}
        }
    }

    let mutex_name = win32::wide("Local\\Winsnowfall_SingleInstance");
    let event_name = win32::wide("Local\\Winsnowfall_ToggleEvent");

    let mutex = unsafe { win32::CreateMutexW(std::ptr::null_mut(), 1, mutex_name.as_ptr()) };
    if unsafe { win32::GetLastError() } == win32::ERROR_ALREADY_EXISTS {
        if toggle {
            unsafe {
                let ev = win32::OpenEventW(win32::EVENT_MODIFY_STATE, 0, event_name.as_ptr());
                if !ev.is_null() {
                    win32::SetEvent(ev);
                    win32::CloseHandle(ev);
                }
            }
        }
        if !mutex.is_null() {
            unsafe { win32::CloseHandle(mutex) };
        }
        return;
    }

    let stop_event = unsafe { win32::CreateEventW(std::ptr::null_mut(), 0, 0, event_name.as_ptr()) };

    unsafe {
        win32::SetProcessDpiAwarenessContext(win32::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        win32::timeBeginPeriod(1);
    }

    let hinst = unsafe { win32::GetModuleHandleW(std::ptr::null()) };
    let class_name = win32::wide("WinsnowfallOverlayClass");
    let wc = win32::WNDCLASSEXW {
        cbSize: std::mem::size_of::<win32::WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    unsafe { win32::RegisterClassExW(&wc) };

    let tray_title = win32::wide("WinsnowfallTray");
    let tray_hwnd = unsafe {
        win32::CreateWindowExW(
            win32::WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            tray_title.as_ptr(),
            win32::WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null_mut(),
        )
    };

    let tray_icon = create_snowflake_icon();
    let mut nid = win32::NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<win32::NOTIFYICONDATAW>() as u32,
        hWnd: tray_hwnd,
        uID: 1,
        uFlags: win32::NIF_MESSAGE | win32::NIF_ICON | win32::NIF_TIP,
        uCallbackMessage: win32::WM_TRAYICON,
        hIcon: tray_icon,
        szTip: [0; 128],
    };
    let tip = win32::wide("Winsnowfall");
    for (i, &c) in tip.iter().take(127).enumerate() {
        nid.szTip[i] = c;
    }
    unsafe { win32::Shell_NotifyIconW(win32::NIM_ADD, &nid) };

    let cfg_path = config_path();
    ensure_default_config(&cfg_path);
    let mut last_cfg_mtime: Option<SystemTime> = file_mtime(&cfg_path);
    let cfg = Config::load(&cfg_path);

    let mut sim = Simulation::new(cfg, generic);
    let mut renderer = Renderer::new();
    let mut overlays: Vec<OverlayWindow> = Vec::new();
    let mut own_handles: HashSet<usize> = HashSet::new();
    own_handles.insert(tray_hwnd as usize);

    sync_overlays(&class_name, hinst, &mut sim, &mut overlays, &mut own_handles);
    sim.sync_windows(&own_handles);

    let start = Instant::now();
    let mut last_frame = start.elapsed().as_secs_f64();
    let mut next_frame = last_frame;
    let mut last_win_sync = -10.0f64;
    let mut last_mon_sync = -10.0f64;
    let mut last_topmost = -10.0f64;
    let mut last_cfg_check = -10.0f64;

    let mut msg = unsafe { std::mem::zeroed::<win32::MSG>() };

    'main_loop: loop {
        while unsafe { win32::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, win32::PM_REMOVE) } != 0 {
            if msg.message == win32::WM_QUIT {
                break 'main_loop;
            }
            unsafe {
                win32::TranslateMessage(&msg);
                win32::DispatchMessageW(&msg);
            }
        }

        if EXIT_REQ.load(Ordering::Relaxed)
            || (!stop_event.is_null() && unsafe { win32::WaitForSingleObject(stop_event, 0) } == win32::WAIT_OBJECT_0)
        {
            break 'main_loop;
        }

        let now = start.elapsed().as_secs_f64();
        let frame_interval = 1.0 / (sim.cfg.fps.clamp(15, 240) as f64);
        if now < next_frame {
            let remain_ms = (next_frame - now) * 1000.0;
            if remain_ms > 2.0 {
                std::thread::sleep(Duration::from_millis(1));
            } else {
                std::hint::spin_loop();
            }
            continue;
        }
        next_frame = now + frame_interval;

        if now - last_cfg_check >= 0.5 {
            last_cfg_check = now;
            let cur_mtime = file_mtime(&cfg_path);
            if cur_mtime != last_cfg_mtime {
                last_cfg_mtime = cur_mtime;
                RELOAD_CFG.store(true, Ordering::Relaxed);
            }
        }

        if OPEN_SETTINGS_REQ.swap(false, Ordering::Relaxed) {
            settings_ui::show_settings(hinst, &sim.cfg, &cfg_path);
        }
        if settings_ui::OPEN_FILE_REQ.swap(false, Ordering::Relaxed) {
            open_config(&cfg_path);
        }
        if let Some(new_cfg) = settings_ui::take_live_config() {
            sim.cfg = new_cfg;
            sim.recompute_world_bounds();
            sim.sync_windows(&own_handles);
        }

        if RELOAD_CFG.swap(false, Ordering::Relaxed) {
            sim.cfg = Config::load(&cfg_path);
            sim.recompute_world_bounds();
            sim.sync_windows(&own_handles);
        }

        let dt = (now - last_frame).clamp(0.001, 0.05) as f32;
        last_frame = now;

        if now - last_mon_sync >= 2.0 {
            last_mon_sync = now;
            sync_overlays(&class_name, hinst, &mut sim, &mut overlays, &mut own_handles);
        }
        if now - last_win_sync >= 0.016 {
            last_win_sync = now;
            sim.sync_windows(&own_handles);
        }
        if now - last_topmost >= 2.0 {
            last_topmost = now;
            for ov in &overlays {
                ov.keep_on_top();
            }
        }

        let paused = PAUSED.load(Ordering::Relaxed);
        if !paused {
            sim.poll_cursor();
            sim.step(dt);
        }
        for ov in &mut overlays {
            ov.render(&mut renderer, &sim, paused);
        }
    }

    overlays.clear();
    unsafe {
        win32::Shell_NotifyIconW(win32::NIM_DELETE, &nid);
        if !tray_icon.is_null() {
            win32::DestroyIcon(tray_icon);
        }
        if !tray_hwnd.is_null() {
            win32::DestroyWindow(tray_hwnd);
        }
        win32::timeEndPeriod(1);
        if !stop_event.is_null() {
            win32::CloseHandle(stop_event);
        }
        if !mutex.is_null() {
            win32::CloseHandle(mutex);
        }
    }
}
