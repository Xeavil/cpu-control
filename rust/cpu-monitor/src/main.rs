#![windows_subsystem = "windows"]

mod icon;
mod monitor;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, GetSystemMetrics, MSG, PM_NOREMOVE, PeekMessageW,
    PostThreadMessageW, SM_CXSMICON, TranslateMessage, WM_APP,
};

use monitor::{MemoryInfo, Snapshot};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const MSG_REFRESH: u32 = WM_APP + 1;
const MSG_QUIT: u32 = WM_APP + 2;
const REFRESH_TICK: Duration = Duration::from_secs(2);

fn log(msg: &str) {
    cpu_common::log_line("cpu_monitor.log", msg);
}

fn temp_text(temp: Option<f32>) -> String {
    match temp {
        Some(t) => format!("{:.0}", t.round()),
        None => "--".to_string(),
    }
}

fn mem_text(mem: MemoryInfo) -> String {
    if mem.total_bytes == 0 {
        return "--".to_string();
    }
    format!("{}", mem.percent.min(100))
}

fn taskbar_light_theme() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .ok()
        .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme").ok())
        .map(|v| v != 0)
        .unwrap_or(false)
}

fn render_icon_for(
    size: u32,
    temp: Option<f32>,
    mem: MemoryInfo,
    light_theme: bool,
) -> Option<Icon> {
    let (rgba, w, h) =
        icon::render_tray_icon(size, &temp_text(temp), &mem_text(mem), light_theme);
    Icon::from_rgba(rgba, w, h).ok()
}

struct TrayUi {
    icon: TrayIcon,
    size: u32,
    light_theme: bool,
    last_top: String,
    last_bottom: String,
}

impl TrayUi {
    fn update(&mut self, snap: &Snapshot) {
        let light = taskbar_light_theme();
        let top = temp_text(snap.temp_c);
        let bottom = mem_text(snap.memory);
        if light == self.light_theme && top == self.last_top && bottom == self.last_bottom {
            return;
        }
        if let Some(icon) = render_icon_for(self.size, snap.temp_c, snap.memory, light) {
            if self.icon.set_icon(Some(icon)).is_ok() {
                self.light_theme = light;
                self.last_top = top;
                self.last_bottom = bottom;
            }
        }
    }
}

fn build_tray(size: u32) -> TrayUi {
    let menu = Menu::new();
    let quit = MenuItem::with_id("quit", "退出", true, None);
    let _ = menu.append(&quit);

    let light = taskbar_light_theme();
    let initial_icon = render_icon_for(size, None, MemoryInfo::default(), light)
        .unwrap_or_else(|| Icon::from_rgba(vec![0u8; 16 * 16 * 4], 16, 16).expect("fallback icon"));
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon(initial_icon)
        .with_menu_on_left_click(false)
        .build();
    let icon = match tray {
        Ok(icon) => {
            let _ = icon.set_tooltip::<&str>(None);
            icon
        }
        Err(err) => {
            log(&format!("tray init failed: {err}"));
            let menu = Menu::new();
            let quit = MenuItem::with_id("quit", "退出", true, None);
            let _ = menu.append(&quit);
            TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_icon(
                    Icon::from_rgba(vec![0u8; 16 * 16 * 4], 16, 16).expect("fallback icon"),
                )
                .build()
                .expect("fallback tray icon")
        }
    };

    TrayUi {
        icon,
        size,
        light_theme: light,
        last_top: temp_text(None),
        last_bottom: mem_text(MemoryInfo::default()),
    }
}

fn main() {
    log("CPU Monitor starting");
    if !monitor::is_elevated() {
        if monitor::request_elevation() {
            log("relaunching elevated");
            return;
        }
        log("not elevated: memory cleanup may be limited");
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let icon_size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
    log(&format!("tray icon size: {icon_size}"));

    let main_thread_id = unsafe { GetCurrentThreadId() };
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
    }

    let quit_flag = Arc::new(AtomicBool::new(false));
    let quit_flag_menu = quit_flag.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if event.id == MenuId::from("quit") {
            quit_flag_menu.store(true, Ordering::SeqCst);
            unsafe {
                let _ = PostThreadMessageW(main_thread_id, MSG_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    })));

    let mut tray = build_tray(icon_size);

    let (wake_tx, wake_rx) = mpsc::channel::<()>();
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } = event
        {
            let _ = wake_tx.send(());
        }
    }));

    let (tx, rx) = mpsc::channel::<Snapshot>();
    thread::spawn(move || {
        let mut temp = monitor::TempReader::default();
        loop {
            let snapshot = Snapshot {
                temp_c: temp.sample(),
                memory: monitor::get_memory_info(),
            };
            if tx.send(snapshot).is_err() {
                break;
            }
            unsafe {
                let _ = PostThreadMessageW(main_thread_id, MSG_REFRESH, WPARAM(0), LPARAM(0));
            }
            match wake_rx.recv_timeout(REFRESH_TICK) {
                Ok(()) => {
                    let (before, after, trimmed, total) = monitor::clean_memory();
                    log(&format!(
                        "memory cleaned: {before}% -> {after}% ({trimmed}/{total} processes)"
                    ));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    unsafe {
        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 <= 0 {
                break;
            }
            if msg.message == MSG_QUIT || quit_flag.load(Ordering::SeqCst) {
                break;
            }
            if msg.message == MSG_REFRESH {
                while let Ok(snap) = rx.try_recv() {
                    tray.update(&snap);
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    log("CPU Monitor exit");
}
