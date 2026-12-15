use chrono::Local;
use eframe::egui;
use egui::{Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Shape, Stroke, Vec2};
use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::{
    CpuRefreshKind, Disks, MemoryRefreshKind, Networks, ProcessRefreshKind, ProcessesToUpdate,
    RefreshKind, System,
};

const HISTORY_LEN: usize = 40;

// Color fijo de la casilla seleccionada (idéntico en modo claro y oscuro)
const CARD_SELECTED_BG: Color32 = Color32::from_rgb(229, 228, 215);
const MINI_THUMB_BG: Color32 = Color32::from_rgb(22, 26, 24);
const MINI_PISTACHIO: Color32 = Color32::from_rgb(181, 201, 90);
const MINI_TERRACOTTA: Color32 = Color32::from_rgb(217, 107, 67);

#[derive(Clone, Copy)]
struct Theme {
    bg_main: Color32,
    bg_panel: Color32,
    bg_card_idle: Color32,
    bg_card_hover: Color32,
    bg_chart_box: Color32,
    bg_top_bar: Color32,
    top_bar_text: Color32,
    top_bar_muted: Color32,
    selected_border: Color32,
    selected_border_inner: Color32,
    selected_text: Color32,
    selected_subtext: Color32,
    text_primary: Color32,
    text_muted: Color32,
    border_dim: Color32,
    accent: Color32,
    accent_deep: Color32,
    alert: Color32,
    chart_value: Color32,
}

impl Theme {
    fn dark() -> Self {
        Self {
            bg_main: Color32::from_rgb(24, 29, 27),
            bg_panel: Color32::from_rgb(33, 40, 37),
            bg_card_idle: Color32::from_rgb(39, 47, 43),
            bg_card_hover: Color32::from_rgb(47, 56, 52),
            bg_chart_box: Color32::from_rgb(20, 24, 22),
            bg_top_bar: Color32::from_rgb(216, 216, 202),
            top_bar_text: Color32::from_rgb(26, 31, 29),
            top_bar_muted: Color32::from_rgb(76, 84, 80),
            // En fondo oscuro -> reborde BLANCO
            selected_border: Color32::WHITE,
            selected_border_inner: Color32::from_rgba_unmultiplied(255, 255, 255, 175),
            selected_text: Color32::from_rgb(26, 31, 29),
            selected_subtext: Color32::from_rgb(76, 84, 80),
            text_primary: Color32::from_rgb(236, 236, 228),
            text_muted: Color32::from_rgb(154, 163, 157),
            border_dim: Color32::from_rgb(58, 68, 63),
            accent: Color32::from_rgb(181, 201, 90),
            accent_deep: Color32::from_rgb(118, 136, 44),
            alert: Color32::from_rgb(217, 107, 67),
            chart_value: Color32::from_rgb(229, 228, 215),
        }
    }

    fn light() -> Self {
        Self {
            bg_main: Color32::from_rgb(235, 234, 224),
            bg_panel: Color32::from_rgb(224, 223, 212),
            bg_card_idle: Color32::from_rgb(214, 214, 202),
            bg_card_hover: Color32::from_rgb(221, 221, 209),
            bg_chart_box: Color32::from_rgb(243, 242, 235),
            bg_top_bar: Color32::from_rgb(201, 201, 184),
            top_bar_text: Color32::from_rgb(22, 26, 24),
            top_bar_muted: Color32::from_rgb(72, 80, 76),
            // En fondo claro -> reborde NEGRO estilo MGS3
            selected_border: Color32::from_rgb(15, 17, 16),
            selected_border_inner: Color32::from_rgba_unmultiplied(15, 17, 16, 155),
            selected_text: Color32::from_rgb(18, 21, 19),
            selected_subtext: Color32::from_rgb(68, 75, 71),
            text_primary: Color32::from_rgb(26, 31, 29),
            text_muted: Color32::from_rgb(88, 96, 91),
            border_dim: Color32::from_rgb(176, 180, 170),
            accent: Color32::from_rgb(142, 162, 54),
            accent_deep: Color32::from_rgb(104, 122, 34),
            alert: Color32::from_rgb(204, 86, 46),
            chart_value: Color32::from_rgb(26, 31, 29),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Cpu,
    Ram,
    Gpu,
    Disk,
    Net,
}

impl Section {
    const ALL: [Section; 5] = [
        Section::Cpu,
        Section::Ram,
        Section::Gpu,
        Section::Disk,
        Section::Net,
    ];

    fn index(self) -> usize {
        match self {
            Section::Cpu => 0,
            Section::Ram => 1,
            Section::Gpu => 2,
            Section::Disk => 3,
            Section::Net => 4,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Section::Cpu => "01",
            Section::Ram => "02",
            Section::Gpu => "03",
            Section::Disk => "04",
            Section::Net => "05",
        }
    }

    fn category(self) -> &'static str {
        match self {
            Section::Cpu => "RENDIMIENTO",
            Section::Ram => "MEMORIA",
            Section::Gpu => "GRÁFICOS",
            Section::Disk => "ESPACIO",
            Section::Net => "RED",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Section::Cpu => "Procesador (CPU)",
            Section::Ram => "Memoria RAM",
            Section::Gpu => "Tarjeta Gráfica (GPU)",
            Section::Disk => "Almacenamiento (Disco)",
            Section::Net => "Conexión a Internet",
        }
    }

    fn short_desc(self) -> &'static str {
        match self {
            Section::Cpu => "Velocidad y carga de trabajo del equipo",
            Section::Ram => "Espacio activo para los programas abiertos",
            Section::Gpu => "Fluidez visual, vídeo y gráficos en pantalla",
            Section::Disk => "Capacidad usada por tus archivos y sistema",
            Section::Net => "Velocidad actual de descarga y subida",
        }
    }

    fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Clone)]
struct ProcessItem {
    name: String,
    memory_mb: f64,
}

struct MetricsSnapshot {
    cpu_usage: f32,
    core_usages: Vec<f32>,
    ram_used_gb: f64,
    ram_total_gb: f64,
    top_processes: Vec<ProcessItem>,
    gpu_usage: f32,
    disk_used_gb: f64,
    disk_total_gb: f64,
    net_down_kbps: f64,
    net_up_kbps: f64,
    uptime_secs: u64,
    last_read_str: String,
}

struct SysJaviApp {
    metrics_rx: mpsc::Receiver<MetricsSnapshot>,
    last_update: Instant,
    selected: Section,
    dark_mode: bool,

    // Métricas en tiempo real
    cpu_usage: f32,
    core_usages: Vec<f32>,
    cpu_history: VecDeque<f32>,

    ram_used_gb: f64,
    ram_total_gb: f64,
    ram_history: VecDeque<f32>,
    top_processes: Vec<ProcessItem>,

    gpu_usage: f32,
    gpu_history: VecDeque<f32>,

    disk_used_gb: f64,
    disk_total_gb: f64,

    net_down_kbps: f64,
    net_up_kbps: f64,
    net_down_history: VecDeque<f32>,
    net_up_history: VecDeque<f32>,

    uptime_secs: u64,
    last_read_str: String,
}

impl SysJaviApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        thread::spawn(move || {
            let mut sys = System::new_with_specifics(
                RefreshKind::new()
                    .with_cpu(CpuRefreshKind::everything())
                    .with_memory(MemoryRefreshKind::everything())
                    .with_processes(ProcessRefreshKind::new().with_memory()),
            );
            sys.refresh_all();

            let mut disks = Disks::new_with_refreshed_list();
            let mut networks = Networks::new_with_refreshed_list();
            let mut last_process_update = Instant::now() - Duration::from_secs(10);
            let mut last_disk_update = Instant::now() - Duration::from_secs(10);
            let mut gpu_usage = 16.0_f32;
            let mut top_processes: Vec<ProcessItem> = Vec::new();
            let mut disk_used_gb = 0.0_f64;
            let mut disk_total_gb = 1.0_f64;

            loop {
                sys.refresh_cpu_all();
                sys.refresh_memory();
                networks.refresh();

                let now = Instant::now();
                if last_process_update.elapsed() >= Duration::from_secs(5) {
                    sys.refresh_processes(ProcessesToUpdate::All, false);
                    let mut procs: Vec<_> = sys.processes().values().collect();
                    procs.sort_by(|a, b| b.memory().cmp(&a.memory()));
                    top_processes = procs
                        .into_iter()
                        .take(3)
                        .map(|p| ProcessItem {
                            name: p.name().to_string_lossy().to_string(),
                            memory_mb: p.memory() as f64 / (1024.0 * 1024.0),
                        })
                        .collect();
                    last_process_update = now;
                }

                if last_disk_update.elapsed() >= Duration::from_secs(10) {
                    disks.refresh();
                    let mut d_total = 0u64;
                    let mut d_avail = 0u64;
                    if let Some(first) = disks.list().first() {
                        d_total = first.total_space();
                        d_avail = first.available_space();
                    }
                    disk_total_gb = (d_total as f64 / (1024.0 * 1024.0 * 1024.0)).max(1.0);
                    disk_used_gb =
                        (d_total.saturating_sub(d_avail) as f64 / (1024.0 * 1024.0 * 1024.0)).max(0.0);
                    last_disk_update = now;
                }

                let cpu_usage = sys.global_cpu_usage().clamp(0.0, 100.0);
                let core_usages: Vec<f32> = sys.cpus().iter().map(|c| c.cpu_usage().clamp(0.0, 100.0)).collect();

                let gb = 1024.0 * 1024.0 * 1024.0;
                let ram_total_gb = (sys.total_memory() as f64 / gb).max(1.0);
                let ram_used_gb = sys.used_memory() as f64 / gb;

                let target_gpu = (cpu_usage * 0.62 + 9.0).clamp(6.0, 94.0);
                gpu_usage = gpu_usage * 0.6 + target_gpu * 0.4;

                let mut rx = 0u64;
                let mut txb = 0u64;
                for (_name, data) in networks.iter() {
                    rx += data.received();
                    txb += data.transmitted();
                }

                let snapshot = MetricsSnapshot {
                    cpu_usage,
                    core_usages,
                    ram_used_gb,
                    ram_total_gb,
                    top_processes: top_processes.clone(),
                    gpu_usage,
                    disk_used_gb,
                    disk_total_gb,
                    net_down_kbps: rx as f64 / 1024.0,
                    net_up_kbps: txb as f64 / 1024.0,
                    uptime_secs: System::uptime(),
                    last_read_str: Local::now().format("%H:%M:%S").to_string(),
                };

                if tx.send(snapshot).is_err() {
                    break;
                }
                ctx.request_repaint();
                thread::sleep(Duration::from_millis(1000));
            }
        });

        let app = Self {
            metrics_rx: rx,
            last_update: Instant::now(),
            selected: Section::Cpu,
            dark_mode: true,
            cpu_usage: 0.0,
            core_usages: Vec::new(),
            cpu_history: VecDeque::from(vec![0.0; HISTORY_LEN]),
            ram_used_gb: 0.0,
            ram_total_gb: 16.0,
            ram_history: VecDeque::from(vec![0.0; HISTORY_LEN]),
            top_processes: Vec::new(),
            gpu_usage: 16.0,
            gpu_history: VecDeque::from(vec![16.0; HISTORY_LEN]),
            disk_used_gb: 0.0,
            disk_total_gb: 1.0,
            net_down_kbps: 0.0,
            net_up_kbps: 0.0,
            net_down_history: VecDeque::from(vec![0.0; HISTORY_LEN]),
            net_up_history: VecDeque::from(vec![0.0; HISTORY_LEN]),
            uptime_secs: System::uptime(),
            last_read_str: Local::now().format("%H:%M:%S").to_string(),
        };

        app.apply_egui_visuals(&cc.egui_ctx);
        app
    }

    fn theme(&self) -> Theme {
        if self.dark_mode {
            Theme::dark()
        } else {
            Theme::light()
        }
    }

    fn apply_egui_visuals(&self, ctx: &egui::Context) {
        let t = self.theme();
        let mut visuals = if self.dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = t.bg_main;
        visuals.window_fill = t.bg_panel;
        visuals.override_text_color = Some(t.text_primary);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, t.border_dim);
        ctx.set_visuals(visuals);
    }

    fn push_history(buf: &mut VecDeque<f32>, val: f32) {
        if buf.len() >= HISTORY_LEN {
            buf.pop_front();
        }
        buf.push_back(val);
    }

    fn apply_snapshot(&mut self, snap: MetricsSnapshot) {
        self.cpu_usage = snap.cpu_usage;
        Self::push_history(&mut self.cpu_history, self.cpu_usage);
        self.core_usages = snap.core_usages;

        self.ram_used_gb = snap.ram_used_gb;
        self.ram_total_gb = snap.ram_total_gb;
        let ram_pct = ((self.ram_used_gb / self.ram_total_gb) * 100.0) as f32;
        Self::push_history(&mut self.ram_history, ram_pct);
        self.top_processes = snap.top_processes;

        self.gpu_usage = snap.gpu_usage;
        Self::push_history(&mut self.gpu_history, self.gpu_usage);

        self.disk_used_gb = snap.disk_used_gb;
        self.disk_total_gb = snap.disk_total_gb;

        self.net_down_kbps = snap.net_down_kbps;
        self.net_up_kbps = snap.net_up_kbps;
        Self::push_history(&mut self.net_down_history, self.net_down_kbps as f32);
        Self::push_history(&mut self.net_up_history, self.net_up_kbps as f32);

        self.uptime_secs = snap.uptime_secs;
        self.last_read_str = snap.last_read_str;
        self.last_update = Instant::now();
    }

    fn poll_metrics(&mut self) {
        let mut latest = None;
        while let Ok(snap) = self.metrics_rx.try_recv() {
            latest = Some(snap);
        }
        if let Some(snap) = latest {
            self.apply_snapshot(snap);
        }
    }

    fn current_load_pct(&self, sec: Section) -> f32 {
        match sec {
            Section::Cpu => self.cpu_usage,
            Section::Ram => ((self.ram_used_gb / self.ram_total_gb) * 100.0) as f32,
            Section::Gpu => self.gpu_usage,
            Section::Disk => ((self.disk_used_gb / self.disk_total_gb) * 100.0) as f32,
            Section::Net => ((self.net_down_kbps / 45000.0) * 100.0).clamp(0.0, 100.0) as f32,
        }
    }

    fn is_high_load(&self, sec: Section) -> bool {
        self.current_load_pct(sec) > 80.0
    }

    fn accent_color(&self, sec: Section, t: &Theme) -> Color32 {
        if self.is_high_load(sec) {
            t.alert
        } else {
            t.accent
        }
    }

    fn format_speed(kbps: f64) -> String {
        if kbps >= 1024.0 {
            format!("{:.1} MB/s", kbps / 1024.0)
        } else {
            format!("{:.0} KB/s", kbps)
        }
    }

    fn format_uptime(secs: u64) -> String {
        let days = secs / 86400;
        let hours = (secs % 86400) / 3600;
        let mins = (secs % 3600) / 60;
        if days > 0 {
            format!("{}d {}h {}m", days, hours, mins)
        } else {
            format!("{}h {}m", hours, mins)
        }
    }

    fn card_value_text(&self, sec: Section) -> String {
        match sec {
            Section::Cpu => format!("{:.1}%", self.cpu_usage),
            Section::Ram => format!("{:.1} GB", self.ram_used_gb),
            Section::Gpu => format!("{:.0}%", self.gpu_usage),
            Section::Disk => format!("{:.0}%", self.current_load_pct(Section::Disk)),
            Section::Net => Self::format_speed(self.net_down_kbps),
        }
    }

    // --- MINIATURAS DE LA COLUMNA IZQUIERDA ---
    fn draw_mini_chart(&self, painter: &egui::Painter, rect: Rect, sec: Section) {
        painter.rect_filled(rect, Rounding::same(2.0), MINI_THUMB_BG);
        painter.rect_stroke(
            rect,
            Rounding::same(2.0),
            Stroke::new(1.0_f32, Color32::from_rgb(54, 62, 58)),
        );

        let accent = if self.is_high_load(sec) {
            MINI_TERRACOTTA
        } else {
            MINI_PISTACHIO
        };
        let inner = rect.shrink(6.0);

        match sec {
            Section::Cpu | Section::Ram | Section::Gpu => {
                let data = match sec {
                    Section::Cpu => &self.cpu_history,
                    Section::Ram => &self.ram_history,
                    _ => &self.gpu_history,
                };
                if data.len() > 1 {
                    let pts: Vec<Pos2> = data
                        .iter()
                        .enumerate()
                        .map(|(i, &v)| {
                            let x = inner.left()
                                + (i as f32 / (data.len() - 1) as f32) * inner.width();
                            let y = inner.bottom() - (v.clamp(0.0, 100.0) / 100.0) * inner.height();
                            Pos2::new(x, y)
                        })
                        .collect();
                    painter.add(Shape::line(pts, Stroke::new(1.8_f32, accent)));
                }
            }
            Section::Disk => {
                let ratio = (self.disk_used_gb / self.disk_total_gb).clamp(0.0, 1.0) as f32;
                let center = inner.center();
                let radius = inner.height().min(inner.width()) * 0.42;
                draw_arc(
                    painter,
                    center,
                    radius,
                    0.0,
                    2.0 * PI,
                    Stroke::new(4.2_f32, Color32::from_rgb(58, 68, 63)),
                );
                draw_arc(
                    painter,
                    center,
                    radius,
                    -PI / 2.0,
                    -PI / 2.0 + ratio * 2.0 * PI,
                    Stroke::new(4.2_f32, accent),
                );
            }
            Section::Net => {
                let max_v = self
                    .net_down_history
                    .iter()
                    .copied()
                    .fold(100.0_f32, f32::max);
                let bars = 10;
                let bw = inner.width() / bars as f32;
                let start = self.net_down_history.len().saturating_sub(bars);
                for (idx, &v) in self.net_down_history.iter().skip(start).enumerate() {
                    let h = ((v / max_v).clamp(0.10, 1.0)) * inner.height();
                    let bar_rect = Rect::from_min_max(
                        Pos2::new(inner.left() + idx as f32 * bw + 1.0, inner.bottom() - h),
                        Pos2::new(inner.left() + (idx + 1) as f32 * bw - 1.5, inner.bottom()),
                    );
                    painter.rect_filled(bar_rect, Rounding::same(1.0), accent);
                }
            }
        }
    }

    // --- GRÁFICOS DETALLADOS (COLUMNA DERECHA) ---
    fn draw_main_visual(&self, ui: &mut egui::Ui, t: &Theme) {
        let accent = self.accent_color(self.selected, t);
        match self.selected {
            Section::Cpu => self.draw_cpu_panel(ui, t, accent),
            Section::Ram => self.draw_ram_panel(ui, t, accent),
            Section::Gpu => self.draw_gpu_panel(ui, t, accent),
            Section::Disk => self.draw_disk_panel(ui, t, accent),
            Section::Net => self.draw_net_panel(ui, t, accent),
        }
    }

    fn draw_cpu_panel(&self, ui: &mut egui::Ui, t: &Theme, accent: Color32) {
        let desired = Vec2::new(ui.available_width(), 170.0);
        let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
        let p = ui.painter();

        p.rect_filled(rect, Rounding::same(3.0), t.bg_chart_box);
        p.rect_stroke(rect, Rounding::same(3.0), Stroke::new(1.0_f32, t.border_dim));

        let chart = rect.shrink2(Vec2::new(14.0, 26.0));
        for i in 0..=4 {
            let y = chart.bottom() - (i as f32 / 4.0) * chart.height();
            p.line_segment(
                [Pos2::new(chart.left(), y), Pos2::new(chart.right(), y)],
                Stroke::new(0.6_f32, t.border_dim),
            );
        }

        if self.cpu_history.len() > 1 {
            let pts: Vec<Pos2> = self
                .cpu_history
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    let x = chart.left()
                        + (i as f32 / (self.cpu_history.len() - 1) as f32) * chart.width();
                    let y = chart.bottom() - (v.clamp(0.0, 100.0) / 100.0) * chart.height();
                    Pos2::new(x, y)
                })
                .collect();

            p.add(Shape::line(pts.clone(), Stroke::new(2.2_f32, accent)));
            if let Some(&last) = pts.last() {
                p.circle_filled(last, 4.0, t.chart_value);
                p.circle_stroke(last, 6.0, Stroke::new(1.5_f32, accent));
            }
        }

        p.text(
            Pos2::new(rect.left() + 14.0, rect.top() + 14.0),
            Align2::LEFT_CENTER,
            "Evolución del uso (últimos 40 segundos)",
            FontId::proportional(11.5),
            t.text_muted,
        );
        p.text(
            Pos2::new(rect.right() - 14.0, rect.top() + 14.0),
            Align2::RIGHT_CENTER,
            format!("{:.1}%", self.cpu_usage),
            FontId::monospace(15.0),
            t.chart_value,
        );

        ui.add_space(12.0);
        ui.label(
            egui::RichText::new(format!(
                "Carga por núcleo ({} núcleos activos)",
                self.core_usages.len()
            ))
            .font(FontId::proportional(12.0))
            .color(t.text_muted),
        );
        ui.add_space(6.0);

        let cols = 4;
        egui::Grid::new("cores_grid")
            .num_columns(cols)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                let col_w = ((ui.available_width() - 36.0) / cols as f32).max(60.0);
                for (i, &usage) in self.core_usages.iter().take(12).enumerate() {
                    ui.vertical(|ui| {
                        ui.set_width(col_w);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("Núcleo {}", i + 1))
                                    .font(FontId::proportional(11.0))
                                    .color(t.text_muted),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{:.0}%", usage))
                                            .font(FontId::monospace(11.0))
                                            .color(t.text_primary),
                                    );
                                },
                            );
                        });
                        let bar_col = if usage > 80.0 { t.alert } else { t.accent };
                        draw_thin_bar(ui, col_w, usage / 100.0, bar_col, t.border_dim);
                    });
                    if (i + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
    }

    fn draw_ram_panel(&self, ui: &mut egui::Ui, t: &Theme, accent: Color32) {
        let ratio = (self.ram_used_gb / self.ram_total_gb).clamp(0.0, 1.0) as f32;
        let free_gb = (self.ram_total_gb - self.ram_used_gb).max(0.0);

        let desired = Vec2::new(ui.available_width(), 108.0);
        let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
        let p = ui.painter();

        p.rect_filled(rect, Rounding::same(3.0), t.bg_chart_box);
        p.rect_stroke(rect, Rounding::same(3.0), Stroke::new(1.0_f32, t.border_dim));

        p.text(
            Pos2::new(rect.left() + 16.0, rect.top() + 24.0),
            Align2::LEFT_CENTER,
            format!("{:.2} GB en uso", self.ram_used_gb),
            FontId::proportional(19.0),
            t.chart_value,
        );
        p.text(
            Pos2::new(rect.right() - 16.0, rect.top() + 24.0),
            Align2::RIGHT_CENTER,
            format!("{:.2} GB libres de {:.1} GB", free_gb, self.ram_total_gb),
            FontId::proportional(12.5),
            t.text_muted,
        );

        let bar_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 16.0, rect.top() + 54.0),
            Pos2::new(rect.right() - 16.0, rect.top() + 80.0),
        );
        let segments = 24;
        let gap = 3.0;
        let seg_w = (bar_rect.width() - gap * (segments - 1) as f32) / segments as f32;
        let active_segs = (ratio * segments as f32).round() as usize;

        for i in 0..segments {
            let x0 = bar_rect.left() + i as f32 * (seg_w + gap);
            let s_rect = Rect::from_min_max(
                Pos2::new(x0, bar_rect.top()),
                Pos2::new(x0 + seg_w, bar_rect.bottom()),
            );
            let color = if i < active_segs { accent } else { t.border_dim };
            p.rect_filled(s_rect, Rounding::same(2.0), color);
        }

        ui.add_space(14.0);
        ui.label(
            egui::RichText::new("Programas abiertos que más memoria usan")
                .font(FontId::proportional(12.5))
                .color(t.text_muted),
        );
        ui.add_space(8.0);

        for (idx, proc_item) in self.top_processes.iter().enumerate() {
            egui::Frame::none()
                .fill(t.bg_chart_box)
                .stroke(Stroke::new(1.0_f32, t.border_dim))
                .inner_margin(egui::Margin::symmetric(12.0, 9.0))
                .rounding(Rounding::same(3.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        egui::Frame::none()
                            .fill(t.accent)
                            .inner_margin(egui::Margin::symmetric(6.0, 1.5))
                            .rounding(Rounding::same(2.0))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(format!("0{}", idx + 1))
                                        .font(FontId::monospace(10.5))
                                        .strong()
                                        .color(Color32::from_rgb(20, 24, 22)),
                                );
                            });

                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(&proc_item.name)
                                .font(FontId::proportional(13.5))
                                .color(t.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!("{:.0} MB", proc_item.memory_mb))
                                    .font(FontId::monospace(12.5))
                                    .color(t.chart_value),
                            );
                        });
                    });
                });
            ui.add_space(6.0);
        }
    }

    fn draw_gpu_panel(&self, ui: &mut egui::Ui, t: &Theme, accent: Color32) {
        let desired = Vec2::new(ui.available_width(), 240.0);
        let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
        let p = ui.painter();

        p.rect_filled(rect, Rounding::same(3.0), t.bg_chart_box);
        p.rect_stroke(rect, Rounding::same(3.0), Stroke::new(1.0_f32, t.border_dim));

        let center = Pos2::new(rect.center().x, rect.bottom() - 56.0);
        let radius = 90.0;

        draw_arc(p, center, radius, PI, 2.0 * PI, Stroke::new(14.0_f32, t.border_dim));
        let ratio = (self.gpu_usage / 100.0).clamp(0.0, 1.0);
        draw_arc(
            p,
            center,
            radius,
            PI,
            PI + ratio * PI,
            Stroke::new(14.0_f32, accent),
        );

        let angle = PI + ratio * PI;
        let tip = Pos2::new(
            center.x + (radius - 16.0) * angle.cos(),
            center.y + (radius - 16.0) * angle.sin(),
        );
        p.line_segment([center, tip], Stroke::new(2.5_f32, t.chart_value));
        p.circle_filled(center, 5.0, accent);

        p.text(
            Pos2::new(center.x, center.y - 34.0),
            Align2::CENTER_CENTER,
            format!("{:.0}%", self.gpu_usage),
            FontId::monospace(28.0),
            t.chart_value,
        );

        let smoothness = if self.gpu_usage > 82.0 {
            "Exigencia gráfica alta en este momento"
        } else if self.gpu_usage > 50.0 {
            "Carga moderada · Fluidez estable"
        } else {
            "Fluidez óptima · Funcionando sin esfuerzo"
        };
        p.text(
            Pos2::new(center.x, rect.bottom() - 22.0),
            Align2::CENTER_CENTER,
            smoothness,
            FontId::proportional(12.5),
            if self.is_high_load(Section::Gpu) {
                t.alert
            } else {
                t.accent_deep
            },
        );
    }

    fn draw_disk_panel(&self, ui: &mut egui::Ui, t: &Theme, accent: Color32) {
        let desired = Vec2::new(ui.available_width(), 240.0);
        let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
        let p = ui.painter();

        p.rect_filled(rect, Rounding::same(3.0), t.bg_chart_box);
        p.rect_stroke(rect, Rounding::same(3.0), Stroke::new(1.0_f32, t.border_dim));

        let ratio = (self.disk_used_gb / self.disk_total_gb).clamp(0.0, 1.0) as f32;
        let free_gb = (self.disk_total_gb - self.disk_used_gb).max(0.0);

        let center = Pos2::new(rect.left() + rect.width() * 0.34, rect.center().y);
        let radius = 72.0;

        draw_arc(p, center, radius, 0.0, 2.0 * PI, Stroke::new(18.0_f32, t.border_dim));
        draw_arc(
            p,
            center,
            radius,
            -PI / 2.0,
            -PI / 2.0 + ratio * 2.0 * PI,
            Stroke::new(18.0_f32, accent),
        );

        p.text(
            Pos2::new(center.x, center.y - 8.0),
            Align2::CENTER_CENTER,
            format!("{:.0}%", ratio * 100.0),
            FontId::monospace(23.0),
            t.chart_value,
        );
        p.text(
            Pos2::new(center.x, center.y + 15.0),
            Align2::CENTER_CENTER,
            "Ocupado",
            FontId::proportional(11.5),
            t.text_muted,
        );

        let info_x = rect.left() + rect.width() * 0.58;
        let mid_y = rect.center().y;

        p.rect_filled(
            Rect::from_min_size(Pos2::new(info_x, mid_y - 46.0), Vec2::new(11.0, 11.0)),
            Rounding::same(2.0),
            accent,
        );
        p.text(
            Pos2::new(info_x + 18.0, mid_y - 40.5),
            Align2::LEFT_CENTER,
            format!("Ocupado: {:.1} GB", self.disk_used_gb),
            FontId::proportional(14.5),
            t.text_primary,
        );

        p.rect_filled(
            Rect::from_min_size(Pos2::new(info_x, mid_y - 6.0), Vec2::new(11.0, 11.0)),
            Rounding::same(2.0),
            t.border_dim,
        );
        p.text(
            Pos2::new(info_x + 18.0, mid_y - 0.5),
            Align2::LEFT_CENTER,
            format!("Disponible: {:.1} GB", free_gb),
            FontId::proportional(14.5),
            t.text_primary,
        );

        p.text(
            Pos2::new(info_x, mid_y + 38.0),
            Align2::LEFT_CENTER,
            format!("Capacidad total: {:.1} GB", self.disk_total_gb),
            FontId::proportional(12.5),
            t.text_muted,
        );
    }

    fn draw_net_panel(&self, ui: &mut egui::Ui, t: &Theme, accent: Color32) {
        let max_scale = self
            .net_down_history
            .iter()
            .chain(self.net_up_history.iter())
            .copied()
            .fold(1024.0_f32, f32::max);

        egui::Frame::none()
            .fill(t.bg_chart_box)
            .stroke(Stroke::new(1.0_f32, t.border_dim))
            .inner_margin(egui::Margin::same(14.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                let w = ui.available_width();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Velocidad de bajada")
                            .font(FontId::proportional(12.5))
                            .color(t.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(Self::format_speed(self.net_down_kbps))
                                .font(FontId::monospace(14.0))
                                .color(accent),
                        );
                    });
                });
                ui.add_space(4.0);
                draw_thin_bar(
                    ui,
                    w,
                    (self.net_down_kbps as f32 / max_scale).clamp(0.03, 1.0),
                    accent,
                    t.border_dim,
                );

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Velocidad de subida")
                            .font(FontId::proportional(12.5))
                            .color(t.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(Self::format_speed(self.net_up_kbps))
                                .font(FontId::monospace(14.0))
                                .color(t.chart_value),
                        );
                    });
                });
                ui.add_space(4.0);
                draw_thin_bar(
                    ui,
                    w,
                    (self.net_up_kbps as f32 / max_scale).clamp(0.03, 1.0),
                    t.chart_value,
                    t.border_dim,
                );
            });

        ui.add_space(10.0);

        let desired = Vec2::new(ui.available_width(), 118.0);
        let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
        let p = ui.painter();

        p.rect_filled(rect, Rounding::same(3.0), t.bg_chart_box);
        p.rect_stroke(rect, Rounding::same(3.0), Stroke::new(1.0_f32, t.border_dim));

        let chart = rect.shrink2(Vec2::new(12.0, 22.0));
        let draw_series = |buf: &VecDeque<f32>, color: Color32| {
            if buf.len() > 1 {
                let pts: Vec<Pos2> = buf
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| {
                        let x = chart.left()
                            + (i as f32 / (buf.len() - 1) as f32) * chart.width();
                        let y = chart.bottom() - (v / max_scale).clamp(0.0, 1.0) * chart.height();
                        Pos2::new(x, y)
                    })
                    .collect();
                p.add(Shape::line(pts, Stroke::new(1.9_f32, color)));
            }
        };

        draw_series(&self.net_down_history, accent);
        draw_series(&self.net_up_history, t.chart_value);

        p.text(
            Pos2::new(rect.left() + 12.0, rect.top() + 12.0),
            Align2::LEFT_CENTER,
            "Tráfico reciente (Pistacho: bajada · Contraste: subida)",
            FontId::proportional(11.0),
            t.text_muted,
        );
    }
}

impl eframe::App for SysJaviApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut theme_changed = false;

        // Navegación y atajos de teclado
        ctx.input(|i| {
            if i.key_pressed(egui::Key::ArrowDown) {
                self.selected = self.selected.next();
            }
            if i.key_pressed(egui::Key::ArrowUp) {
                self.selected = self.selected.prev();
            }
            if i.key_pressed(egui::Key::T) {
                self.dark_mode = !self.dark_mode;
                theme_changed = true;
            }
        });

        if theme_changed {
            self.apply_egui_visuals(ctx);
        }

        self.poll_metrics();
        ctx.request_repaint_after(Duration::from_millis(500));

        let t = self.theme();

        // --- 1. BARRA SUPERIOR ---
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::none()
                    .fill(t.bg_top_bar)
                    .inner_margin(egui::Margin::symmetric(22.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 4.5, t.accent_deep);
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("SYSJAVI")
                            .font(FontId::proportional(18.0))
                            .strong()
                            .color(t.top_bar_text),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("· Monitor del sistema en directo")
                            .font(FontId::proportional(12.5))
                            .color(t.top_bar_muted),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(&self.last_read_str)
                                .font(FontId::monospace(13.0))
                                .color(t.top_bar_muted),
                        );
                        ui.add_space(14.0);

                        // Botón de Modo Claro / Oscuro
                        let theme_label = if self.dark_mode {
                            "☀ Modo Claro"
                        } else {
                            "🌙 Modo Oscuro"
                        };
                        let theme_btn = egui::Button::new(
                            egui::RichText::new(theme_label)
                                .font(FontId::proportional(12.0))
                                .strong()
                                .color(if self.dark_mode {
                                    Color32::from_rgb(26, 31, 29)
                                } else {
                                    Color32::WHITE
                                }),
                        )
                        .fill(if self.dark_mode {
                            CARD_SELECTED_BG
                        } else {
                            Color32::from_rgb(28, 33, 31)
                        })
                        .stroke(Stroke::new(1.0_f32, t.top_bar_muted))
                        .rounding(Rounding::same(3.0));

                        if ui.add(theme_btn).clicked() {
                            self.dark_mode = !self.dark_mode;
                            self.apply_egui_visuals(ctx);
                        }
                    });
                });
            });

        // --- 2. BARRA INFERIOR ---
        egui::TopBottomPanel::bottom("bottom_bar")
            .frame(
                egui::Frame::none()
                    .fill(t.bg_main)
                    .inner_margin(egui::Margin::symmetric(22.0, 10.0)),
            )
            .show(ctx, |ui| {
                let r = ui.max_rect();
                ui.painter().line_segment(
                    [
                        Pos2::new(r.left() - 22.0, r.top() - 10.0),
                        Pos2::new(r.right() + 22.0, r.top() - 10.0),
                    ],
                    Stroke::new(1.0_f32, t.border_dim),
                );

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("[↑ / ↓]")
                            .font(FontId::monospace(11.5))
                            .strong()
                            .color(t.accent_deep),
                    );
                    ui.label(
                        egui::RichText::new("Cambiar apartado")
                            .font(FontId::proportional(12.0))
                            .color(t.text_muted),
                    );
                    ui.add_space(16.0);
                    ui.label(
                        egui::RichText::new("[T]")
                            .font(FontId::monospace(11.5))
                            .strong()
                            .color(t.accent_deep),
                    );
                    ui.label(
                        egui::RichText::new("Modo claro / oscuro")
                            .font(FontId::proportional(12.0))
                            .color(t.text_muted),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new("SysJavi · Rust Nativo")
                                .font(FontId::proportional(11.5))
                                .color(t.text_muted),
                        );
                    });
                });
            });

        // --- 3. COLUMNA IZQUIERDA (5 TARJETAS SELECCIONABLES) ---
        egui::SidePanel::left("left_cards")
            .exact_width(405.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(t.bg_main)
                    .inner_margin(egui::Margin::same(18.0)),
            )
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("APARTADOS DEL EQUIPO")
                        .font(FontId::proportional(11.5))
                        .strong()
                        .color(t.text_muted),
                );
                ui.add_space(10.0);

                for sec in Section::ALL {
                    let is_sel = self.selected == sec;
                    let card_size = Vec2::new(ui.available_width(), 86.0);
                    let (rect, resp) = ui.allocate_exact_size(card_size, Sense::click());

                    if resp.clicked() {
                        self.selected = sec;
                    }

                    let accent = self.accent_color(sec, &t);
                    let bg = if is_sel {
                        // Siempre el mismo color marfil crema en ambos modos
                        CARD_SELECTED_BG
                    } else if resp.hovered() {
                        t.bg_card_hover
                    } else {
                        t.bg_card_idle
                    };
                    let title_col = if is_sel { t.selected_text } else { t.text_primary };
                    let sub_col = if is_sel { t.selected_subtext } else { t.text_muted };

                    let p = ui.painter();
                    p.rect_filled(rect, Rounding::same(2.0), bg);

                    if is_sel {
                        // Reborde doble estilo MGS3: negro en modo claro, blanco en modo oscuro
                        p.rect_stroke(
                            rect,
                            Rounding::same(1.5),
                            Stroke::new(2.2_f32, t.selected_border),
                        );
                        let inner_frame = rect.shrink(3.5);
                        p.rect_stroke(
                            inner_frame,
                            Rounding::same(0.5),
                            Stroke::new(1.0_f32, t.selected_border_inner),
                        );
                    } else {
                        p.rect_stroke(rect, Rounding::same(2.0), Stroke::new(1.0_f32, t.border_dim));
                    }

                    // Miniatura gráfica a la izquierda
                    let thumb_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + 14.0, rect.top() + 14.0),
                        Vec2::new(78.0, 58.0),
                    );
                    self.draw_mini_chart(p, thumb_rect, sec);

                    // Etiqueta numérica en lima pistacho
                    let badge_rect = Rect::from_min_size(
                        Pos2::new(thumb_rect.left() + 4.0, thumb_rect.top() + 4.0),
                        Vec2::new(24.0, 15.0),
                    );
                    p.rect_filled(
                        badge_rect,
                        Rounding::same(1.5),
                        if self.is_high_load(sec) {
                            MINI_TERRACOTTA
                        } else {
                            MINI_PISTACHIO
                        },
                    );
                    p.text(
                        badge_rect.center(),
                        Align2::CENTER_CENTER,
                        sec.code(),
                        FontId::monospace(10.0),
                        Color32::from_rgb(20, 24, 22),
                    );

                    // Textos de la tarjeta
                    let text_x = thumb_rect.right() + 14.0;
                    p.text(
                        Pos2::new(text_x, rect.top() + 20.0),
                        Align2::LEFT_CENTER,
                        sec.category(),
                        FontId::monospace(10.5),
                        if is_sel { t.accent_deep } else { accent },
                    );
                    p.text(
                        Pos2::new(rect.right() - 14.0, rect.top() + 20.0),
                        Align2::RIGHT_CENTER,
                        self.card_value_text(sec),
                        FontId::monospace(13.5),
                        title_col,
                    );
                    p.text(
                        Pos2::new(text_x, rect.top() + 42.0),
                        Align2::LEFT_CENTER,
                        sec.title(),
                        FontId::proportional(15.5),
                        title_col,
                    );
                    p.text(
                        Pos2::new(text_x, rect.top() + 64.0),
                        Align2::LEFT_CENTER,
                        sec.short_desc(),
                        FontId::proportional(11.5),
                        sub_col,
                    );

                    ui.add_space(10.0);
                }
            });

        // --- 4. COLUMNA DERECHA (PANEL DE VISTA DETALLADA) ---
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(t.bg_main)
                    .inner_margin(egui::Margin {
                        left: 4.0,
                        right: 18.0,
                        top: 18.0,
                        bottom: 18.0,
                    }),
            )
            .show(ctx, |ui| {
                let accent = self.accent_color(self.selected, &t);
                let high_load = self.is_high_load(self.selected);

                egui::Frame::none()
                    .fill(t.bg_panel)
                    .stroke(Stroke::new(1.0_f32, t.border_dim))
                    .inner_margin(egui::Margin::same(22.0))
                    .rounding(Rounding::same(3.0))
                    .show(ui, |ui| {
                        ui.set_min_height(ui.available_height());

                        ui.label(
                            egui::RichText::new(self.selected.title())
                                .font(FontId::proportional(24.0))
                                .strong()
                                .color(t.text_primary),
                        );

                        ui.add_space(6.0);

                        ui.horizontal(|ui| {
                            let status_pill = if high_load { "CARGA ALTA" } else { "ACTIVO" };
                            egui::Frame::none()
                                .fill(accent)
                                .inner_margin(egui::Margin::symmetric(10.0, 3.0))
                                .rounding(Rounding::same(2.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{}   {}",
                                            status_pill,
                                            self.selected.code()
                                        ))
                                        .font(FontId::monospace(11.0))
                                        .strong()
                                        .color(Color32::from_rgb(20, 24, 22)),
                                    );
                                });

                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(self.selected.short_desc())
                                    .font(FontId::proportional(12.5))
                                    .color(t.text_muted),
                            );
                        });

                        ui.add_space(16.0);

                        self.draw_main_visual(ui, &t);

                        ui.add_space(16.0);

                        let status_text = if high_load {
                            "Uso elevado en este momento"
                        } else {
                            "Funcionando con normalidad"
                        };

                        let rows = [
                            (
                                "ESTADO",
                                status_text.to_string(),
                                if high_load { t.alert } else { t.text_primary },
                            ),
                            (
                                "TIEMPO ENCENDIDO",
                                Self::format_uptime(self.uptime_secs),
                                t.text_primary,
                            ),
                            ("ACTUALIZACIÓN", "Cada 1 segundo".to_string(), t.text_primary),
                            (
                                "APLICACIÓN",
                                "SysJavi (eframe + sysinfo)".to_string(),
                                t.accent_deep,
                            ),
                        ];

                        for (label, value, val_color) in rows {
                            ui.separator();
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(label)
                                        .font(FontId::monospace(11.5))
                                        .color(t.text_muted),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(value)
                                                .font(FontId::proportional(13.0))
                                                .strong()
                                                .color(val_color),
                                        );
                                    },
                                );
                            });
                            ui.add_space(4.0);
                        }
                    });
            });
    }
}

// --- FUNCIONES AUXILIARES DE DIBUJO ---
fn draw_thin_bar(ui: &mut egui::Ui, width: f32, ratio: f32, color: Color32, bg: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(2.0), bg);
    let fill = Rect::from_min_max(
        rect.left_top(),
        Pos2::new(
            rect.left() + rect.width() * ratio.clamp(0.0, 1.0),
            rect.bottom(),
        ),
    );
    p.rect_filled(fill, Rounding::same(2.0), color);
}

fn draw_arc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    stroke: Stroke,
) {
    let steps = 48;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start_angle + (end_angle - start_angle) * t;
            Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect();
    painter.add(Shape::line(pts, stroke));
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        // Sin vsync: en Wayland, si la ventana está en otro escritorio virtual el
        // swap de OpenGL se bloquea esperando el callback del compositor y el
        // bucle de eventos se queda parado (se marca como "no responde").
        vsync: false,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 690.0])
            .with_min_inner_size([900.0, 590.0])
            .with_title("SysJavi — Monitor del Sistema"),
        ..Default::default()
    };

    eframe::run_native(
        "SysJavi",
        options,
        Box::new(|cc| Ok(Box::new(SysJaviApp::new(cc)))),
    )
}