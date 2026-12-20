#![windows_subsystem = "windows"]

mod app;
mod power;

use eframe::egui;

use power::{get_cpu_info, is_admin, log, request_elevation};

fn install_fonts(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    let mut fonts = egui::FontDefinitions::default();
    let mut loaded = false;
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("cjk".to_string(), egui::FontData::from_owned(bytes).into());
            loaded = true;
            break;
        }
    }
    if loaded {
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            family.insert(0, "cjk".to_string());
        }
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            family.insert(0, "cjk".to_string());
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::dark());
}

fn main() {
    log("CPU Control Rust starting");
    if !is_admin() {
        request_elevation();
        return;
    }

    let cpu = get_cpu_info().unwrap_or_default();
    log(&format!("CPU: {}", cpu.name));

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([380.0, 620.0])
        .with_resizable(false);
    if let Some((rgba, width, height)) = cpu_common::load_icon_rgba() {
        viewport = viewport.with_icon(egui::viewport::IconData {
            rgba,
            width,
            height,
        });
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let result = eframe::run_native(
        "CPU Control",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            Ok(Box::new(app::CpuControlApp::new(cpu)))
        }),
    );

    if let Err(err) = result {
        log(&format!("eframe error: {err}"));
    }
}
