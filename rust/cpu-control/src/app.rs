use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};

use crate::power::{
    CpuInfo, Frequency, Gpu, PerfSampler, PowerScheme, ProcessorState, UsageSampler,
    get_cpu_frequencies, get_current_scheme_guid, get_gpu_info, get_power_schemes,
    get_processor_state, log, preferred_gpu_names, preset_values, set_max_percent,
    set_min_percent, set_preferred_gpu,
};

const GOLD: Color32 = Color32::from_rgb(247, 201, 72);
const CYAN: Color32 = Color32::from_rgb(78, 205, 196);
const MUTED: Color32 = Color32::from_rgb(140, 140, 160);

const SLIDER_DEBOUNCE: Duration = Duration::from_millis(180);
const USER_QUIET: Duration = Duration::from_millis(600);
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

pub struct CpuControlApp {
    cpu: CpuInfo,
    max_state: ProcessorState,
    min_state: ProcessorState,
    frequency: Frequency,
    perf: PerfSampler,
    usage: UsageSampler,
    usage_pct: f64,
    schemes: Vec<PowerScheme>,
    active_scheme: String,
    gpus: Vec<Gpu>,
    gpu_rx: Receiver<Vec<Gpu>>,
    min_ui: u32,
    max_ui: u32,
    pending_min: Option<u32>,
    pending_max: Option<u32>,
    last_commit: Instant,
    last_user_change: Instant,
    last_refresh: Instant,
    dragging: bool,
    last_error: Option<String>,
    styled: bool,
}

impl CpuControlApp {
    pub fn new(cpu: CpuInfo) -> Self {
        let (gpu_tx, gpu_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = gpu_tx.send(get_gpu_info());
        });
        let now = Instant::now();
        let mut app = Self {
            cpu,
            max_state: ProcessorState::default(),
            min_state: ProcessorState::default(),
            frequency: Frequency::default(),
            perf: PerfSampler::new(),
            usage: UsageSampler::default(),
            usage_pct: 0.0,
            schemes: Vec::new(),
            active_scheme: String::new(),
            gpus: Vec::new(),
            gpu_rx,
            min_ui: 100,
            max_ui: 100,
            pending_min: None,
            pending_max: None,
            last_commit: now - SLIDER_DEBOUNCE,
            last_user_change: now - USER_QUIET,
            last_refresh: now - REFRESH_INTERVAL,
            dragging: false,
            last_error: None,
            styled: false,
        };
        app.refresh();
        app.min_ui = app.min_state.ac;
        app.max_ui = app.max_state.ac;
        app
    }

    fn apply_preferred(&mut self) {
        let preferred = preferred_gpu_names();
        for gpu in &mut self.gpus {
            gpu.preferred = preferred.contains(&gpu.name);
        }
    }

    fn refresh(&mut self) {
        self.max_state = get_processor_state("max");
        self.min_state = get_processor_state("min");
        if let Some(mhz) = self.perf.current_mhz(self.cpu.max_clock_speed) {
            self.frequency.current_mhz = mhz;
        } else {
            self.frequency = get_cpu_frequencies();
        }
        self.usage_pct = self.usage.sample();
        self.schemes = get_power_schemes();
        self.active_scheme = get_current_scheme_guid();
        self.apply_preferred();
    }

    fn flush_pending(&mut self) {
        if self.pending_min.is_none() && self.pending_max.is_none() {
            return;
        }
        self.last_commit = Instant::now();
        if let Some(v) = self.pending_min.take() {
            match set_min_percent(v) {
                Ok(()) => {
                    self.min_state = ProcessorState { ac: v };
                    self.last_error = None;
                    log(&format!("set min={v}"));
                }
                Err(err) => {
                    log(&format!("set min={v} failed: {err}"));
                    self.last_error = Some(err);
                }
            }
        }
        if let Some(v) = self.pending_max.take() {
            match set_max_percent(v) {
                Ok(()) => {
                    self.max_state = ProcessorState { ac: v };
                    self.last_error = None;
                    log(&format!("set max={v}"));
                }
                Err(err) => {
                    log(&format!("set max={v} failed: {err}"));
                    self.last_error = Some(err);
                }
            }
        }
    }

    fn apply_preset(&mut self, mode: &str) {
        let (min, max) = preset_values(mode);
        let mut error = None;
        match set_min_percent(min) {
            Ok(()) => self.min_state = ProcessorState { ac: min },
            Err(err) => {
                log(&format!("preset={mode} min={min} failed: {err}"));
                error = Some(err);
            }
        }
        match set_max_percent(max) {
            Ok(()) => self.max_state = ProcessorState { ac: max },
            Err(err) => {
                log(&format!("preset={mode} max={max} failed: {err}"));
                error = Some(err);
            }
        }
        self.min_ui = min;
        self.max_ui = max;
        self.pending_min = None;
        self.pending_max = None;
        self.last_user_change = Instant::now();
        self.last_error = error;
        if self.last_error.is_none() {
            log(&format!("preset={mode} min={min} max={max}"));
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        while let Ok(gpus) = self.gpu_rx.try_recv() {
            self.gpus = gpus;
            self.apply_preferred();
        }
        if self.last_refresh.elapsed() >= REFRESH_INTERVAL {
            self.last_refresh = Instant::now();
            self.refresh();
        }

        let busy = self.dragging
            || self.pending_min.is_some()
            || self.pending_max.is_some()
            || self.last_user_change.elapsed() < USER_QUIET;
        if !busy && (self.min_ui != self.min_state.ac || self.max_ui != self.max_state.ac) {
            self.min_ui = self.min_state.ac;
            self.max_ui = self.max_state.ac;
        }

        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

        ui.horizontal(|ui| {
            ui.label(RichText::new("C").color(GOLD).size(28.0).strong());
            ui.label(RichText::new("CPU Control").size(18.0).strong());
        });

        if let Some(err) = &self.last_error {
            ui.colored_label(GOLD, format!("⚠ 设置失败: {err}"));
        }

        ui.separator();

        ui.label(RichText::new(&self.cpu.name).size(15.0).strong());
        ui.horizontal(|ui| {
            ui.label(format!("核心 {}", self.cpu.cores));
            ui.label("|");
            ui.label(format!("线程 {}", self.cpu.threads));
            ui.label("|");
            ui.label(format!("基础 {} MHz", self.cpu.max_clock_speed));
        });

        ui.separator();

        ui.label(RichText::new("最大处理器状态 (频率限制)").strong());
        let effective_max_freq = (self.cpu.max_clock_speed as f64 * self.max_state.ac as f64
            / 100.0)
            .round() as u64;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(format!("{effective_max_freq} MHz"))
                        .color(GOLD)
                        .size(20.0)
                        .strong(),
                );
                ui.label(RichText::new("实际最大频率").color(MUTED).size(11.0));
            });
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(format!("{} MHz", self.frequency.current_mhz))
                        .color(CYAN)
                        .size(20.0)
                        .strong(),
                );
                ui.label(RichText::new("当前频率").color(MUTED).size(11.0));
            });
        });

        let min_resp = ui.add(
            egui::Slider::new(&mut self.min_ui, 0..=100).text("最小处理器状态"),
        );
        if min_resp.changed() {
            if self.min_ui > self.max_ui {
                self.min_ui = self.max_ui;
            }
            self.pending_min = Some(self.min_ui);
            self.last_user_change = Instant::now();
        }

        let max_resp = ui.add(
            egui::Slider::new(&mut self.max_ui, 0..=100).text("最大处理器状态"),
        );
        if max_resp.changed() {
            if self.max_ui < self.min_ui {
                self.max_ui = self.min_ui;
            }
            self.pending_max = Some(self.max_ui);
            self.last_user_change = Instant::now();
        }
        self.dragging = min_resp.dragged() || max_resp.dragged();

        if self.max_state.ac < 100 {
            ui.label(
                RichText::new("已自动禁用处理器性能提升(睿频)以确保频率上限；设为 100% 自动恢复")
                    .color(MUTED)
                    .size(11.0),
            );
        }

        let pending = self.pending_min.is_some() || self.pending_max.is_some();
        if pending && self.last_commit.elapsed() >= SLIDER_DEBOUNCE {
            self.flush_pending();
        }
        if self.pending_min.is_some() || self.pending_max.is_some() {
            if min_resp.drag_stopped() || max_resp.drag_stopped() {
                self.flush_pending();
            } else {
                let remaining = SLIDER_DEBOUNCE.saturating_sub(self.last_commit.elapsed());
                ui.ctx()
                    .request_repaint_after(remaining.max(Duration::from_millis(10)));
            }
        }

        ui.horizontal(|ui| {
            for (label, mode) in [
                ("节能", "powersave"),
                ("平衡", "balanced"),
                ("性能", "performance"),
                ("极致", "max"),
            ] {
                if ui.button(label).clicked() {
                    self.apply_preset(mode);
                }
            }
        });

        ui.separator();

        ui.label(RichText::new("CPU 使用率").strong());
        let usage = self.usage_pct.clamp(0.0, 100.0);
        ui.add(
            egui::ProgressBar::new((usage / 100.0) as f32)
                .text(format!("{usage:.1}%"))
                .desired_width(ui.available_width()),
        );

        ui.separator();

        ui.label(RichText::new("GPU 显卡").strong());
        let mut clicked_gpu: Option<String> = None;
        {
            let gpus = &self.gpus;
            egui::ScrollArea::vertical()
                .id_salt("gpu_scroll")
                .max_height(130.0)
                .show(ui, |ui| {
                    if gpus.is_empty() {
                        ui.label(RichText::new("未检测到显卡").color(MUTED));
                    }
                    for gpu in gpus {
                        let vendor_lower = gpu.vendor.to_lowercase();
                        let is_igpu = vendor_lower.contains("amd")
                            || vendor_lower.contains("advanced micro devices")
                            || vendor_lower.contains("intel");
                        let badge = if is_igpu { "核显" } else { "独显" };
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{} {}", gpu.name, badge)).color(
                                    if gpu.preferred {
                                        GOLD
                                    } else {
                                        egui::Color32::WHITE
                                    },
                                ),
                            );
                            if ui.button("设为首选").clicked() {
                                clicked_gpu = Some(gpu.name.clone());
                            }
                        });
                        let mut spec = gpu.vendor.clone();
                        if gpu.vram > 0 {
                            spec.push_str(&format!(
                                " | {:.1} GB",
                                gpu.vram as f64 / 1_073_741_824.0
                            ));
                        }
                        ui.label(RichText::new(spec).color(MUTED).size(11.0));
                    }
                });
        }
        if let Some(name) = clicked_gpu {
            if set_preferred_gpu(&name) {
                for item in &mut self.gpus {
                    if item.name == name {
                        item.preferred = true;
                    }
                }
                log(&format!("GPU preferred set via UI: {name}"));
            }
        }

        ui.separator();

        let scheme_name = self
            .schemes
            .iter()
            .find(|s| s.guid == self.active_scheme)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| self.active_scheme.clone());
        ui.horizontal(|ui| {
            ui.label(RichText::new("●").color(CYAN));
            ui.label("实时监控中");
            ui.label("|");
            ui.label(format!("电源计划: {scheme_name}"));
        });

        ui.horizontal(|ui| {
            if ui.button("退出").clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }
}

impl eframe::App for CpuControlApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.styled {
            ui.visuals_mut().widgets.active.bg_fill = GOLD;
            ui.visuals_mut().widgets.hovered.bg_fill = GOLD;
            ui.visuals_mut().selection.bg_fill = CYAN;
            self.styled = true;
        }
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("main_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.draw(ui);
                });
        });
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}
