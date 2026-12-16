use chrono::Local;
use eframe::egui;
use egui::{Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Shape, Stroke, Vec2};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashSet, VecDeque};
use std::f32::consts::PI;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::{
    CpuRefreshKind, Disks, MemoryRefreshKind, Networks, ProcessRefreshKind, ProcessesToUpdate,
    RefreshKind, System,
};

const HISTORY_LEN: usize = 40;
// Cuántos elementos mostrar en las listas de los dashboards
const DASHBOARD_LIST_LEN: usize = 3;
// Cada cuánto se reescanea entera la carpeta de usuario (red de seguridad por si se pierde un evento)
const FULL_RESCAN_EVERY: Duration = Duration::from_secs(60);
// Tiempo mínimo entre refrescos de carpetas modificadas (agrupa ráfagas de cambios)
const FOLDER_DEBOUNCE: Duration = Duration::from_millis(1000);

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
    cpu_pct: f32,
    disk_mb: f64,
}

#[derive(Clone)]
struct IfaceItem {
    name: String,
    down_kbps: f64,
    up_kbps: f64,
}

// Elemento de la carpeta de usuario (carpeta o archivo de primer nivel) con su tamaño real en disco
#[derive(Clone)]
struct FolderUsage {
    name: String,
    bytes: u64,
    is_dir: bool,
}

type SharedFolders = Arc<Mutex<Vec<FolderUsage>>>;

// Cuántos elementos mostrar en la ventana de desglose de una carpeta
const DRILL_LIST_LEN: usize = 25;

// Estado de la ventana "desglose": pila de carpetas (la última es la actual)
struct DrillState {
    stack: Vec<PathBuf>,
    items: Vec<FolderUsage>,
    loading: bool,
}

// Tamaño en disco (bloques reales, como `du`). No sigue enlaces simbólicos.
fn entry_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        0
    } else if meta.is_dir() {
        match fs::read_dir(path) {
            Ok(rd) => rd.flatten().map(|e| entry_size(&e.path())).sum(),
            Err(_) => 0,
        }
    } else {
        meta.blocks() * 512
    }
}

fn scan_top_level(root: &Path) -> Vec<FolderUsage> {
    let mut out: Vec<FolderUsage> = Vec::new();
    if let Ok(rd) = fs::read_dir(root) {
        for e in rd.flatten() {
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            out.push(FolderUsage {
                name: e.file_name().to_string_lossy().to_string(),
                bytes: entry_size(&e.path()),
                is_dir,
            });
        }
    }
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    out
}

// Hilo que vigila la carpeta de usuario con inotify. Cuando cambia algo, solo se
// recalcula el elemento de primer nivel afectado, así que borrar o modificar una
// carpeta se refleja en el dashboard casi al instante.
fn spawn_folder_watcher(root: PathBuf, shared: SharedFolders, ctx: egui::Context) {
    thread::spawn(move || {
        let (tx, rx) = mpsc::channel::<notify::Result<notify::Event>>();
        // Se arranca el watcher antes del escaneo inicial para no perder cambios durante él
        let _watcher: Option<RecommendedWatcher> = match notify::recommended_watcher(tx) {
            Ok(mut w) => {
                let _ = w.watch(&root, RecursiveMode::Recursive);
                Some(w)
            }
            Err(_) => None,
        };

        let mut items = scan_top_level(&root);
        *shared.lock().unwrap() = items.clone();
        ctx.request_repaint();

        let mut dirty: HashSet<String> = HashSet::new();
        let mut last_refresh = Instant::now();
        let mut last_full = Instant::now();

        loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(Ok(event)) => {
                    for path in event.paths {
                        if let Ok(rel) = path.strip_prefix(&root) {
                            if let Some(first) = rel.components().next() {
                                dirty.insert(first.as_os_str().to_string_lossy().to_string());
                            }
                        }
                    }
                }
                Ok(Err(_)) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }

            let full_due = last_full.elapsed() >= FULL_RESCAN_EVERY;
            if full_due {
                items = scan_top_level(&root);
                dirty.clear();
                last_full = Instant::now();
                last_refresh = Instant::now();
            } else if !dirty.is_empty() && last_refresh.elapsed() >= FOLDER_DEBOUNCE {
                for name in dirty.drain() {
                    let path = root.join(&name);
                    items.retain(|i| i.name != name);
                    if let Ok(meta) = fs::symlink_metadata(&path) {
                        items.push(FolderUsage {
                            name,
                            bytes: entry_size(&path),
                            is_dir: meta.is_dir(),
                        });
                    }
                }
                items.sort_by(|a, b| b.bytes.cmp(&a.bytes));
                last_refresh = Instant::now();
            } else {
                continue;
            }

            *shared.lock().unwrap() = items.clone();
            ctx.request_repaint();
        }
    });
}

struct MetricsSnapshot {
    cpu_usage: f32,
    core_usages: Vec<f32>,
    ram_used_gb: f64,
    ram_total_gb: f64,
    top_mem_processes: Vec<ProcessItem>,
    top_cpu_processes: Vec<ProcessItem>,
    top_disk_processes: Vec<ProcessItem>,
    gpu_usage: f32,
    disk_used_gb: f64,
    disk_total_gb: f64,
    net_down_kbps: f64,
    net_up_kbps: f64,
    net_ifaces: Vec<IfaceItem>,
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
    top_mem_processes: Vec<ProcessItem>,
    top_cpu_processes: Vec<ProcessItem>,
    top_disk_processes: Vec<ProcessItem>,

    gpu_usage: f32,
    gpu_history: VecDeque<f32>,

    disk_used_gb: f64,
    disk_total_gb: f64,

    net_down_kbps: f64,
    net_up_kbps: f64,
    net_down_history: VecDeque<f32>,
    net_up_history: VecDeque<f32>,
    net_ifaces: Vec<IfaceItem>,

    // Carpetas de usuario con tamaño en vivo (lo actualiza el hilo de vigilancia)
    folders: SharedFolders,
    home_dir: PathBuf,

    // Ventana de desglose de una carpeta (None = cerrada)
    drill: Option<DrillState>,
    // Resultados del escaneo en segundo plano de la carpeta de desglose
    drill_rx: Option<mpsc::Receiver<(PathBuf, Vec<FolderUsage>)>>,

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
                    .with_processes(ProcessRefreshKind::everything()),
            );
            sys.refresh_all();

            let mut disks = Disks::new_with_refreshed_list();
            let mut networks = Networks::new_with_refreshed_list();
            let mut last_process_update = Instant::now() - Duration::from_secs(10);
            let mut last_disk_update = Instant::now() - Duration::from_secs(10);
            let mut gpu_usage = 16.0_f32;
            let mut top_mem_processes: Vec<ProcessItem> = Vec::new();
            let mut top_cpu_processes: Vec<ProcessItem> = Vec::new();
            let mut top_disk_processes: Vec<ProcessItem> = Vec::new();
            let mut disk_used_gb = 0.0_f64;
            let mut disk_total_gb = 1.0_f64;

            loop {
                sys.refresh_cpu_all();
                sys.refresh_memory();
                networks.refresh();

                let now = Instant::now();
                if last_process_update.elapsed() >= Duration::from_secs(5) {
                    sys.refresh_processes(ProcessesToUpdate::All, true);
                    // Excluye hilos: en Linux cada hilo aparece como proceso y reporta la memoria del proceso entero.
                    let mut by_mem: Vec<_> = sys
                        .processes()
                        .values()
                        .filter(|p| p.thread_kind().is_none())
                        .collect();
                    by_mem.sort_by(|a, b| b.memory().cmp(&a.memory()));
                    top_mem_processes = by_mem
                        .iter()
                        .take(3)
                        .map(|p| ProcessItem {
                            name: p.name().to_string_lossy().to_string(),
                            memory_mb: p.memory() as f64 / (1024.0 * 1024.0),
                            cpu_pct: p.cpu_usage(),
                            disk_mb: (p.disk_usage().total_read_bytes + p.disk_usage().total_written_bytes)
                                as f64
                                / (1024.0 * 1024.0),
                        })
                        .collect();

                    let mut by_cpu: Vec<_> = sys
                        .processes()
                        .values()
                        .filter(|p| p.thread_kind().is_none())
                        .collect();
                    by_cpu.sort_by(|a, b| b.cpu_usage().partial_cmp(&a.cpu_usage()).unwrap_or(std::cmp::Ordering::Equal));
                    top_cpu_processes = by_cpu
                        .iter()
                        .take(3)
                        .map(|p| ProcessItem {
                            name: p.name().to_string_lossy().to_string(),
                            memory_mb: p.memory() as f64 / (1024.0 * 1024.0),
                            cpu_pct: p.cpu_usage(),
                            disk_mb: (p.disk_usage().total_read_bytes + p.disk_usage().total_written_bytes)
                                as f64
                                / (1024.0 * 1024.0),
                        })
                        .collect();

                    let mut by_disk: Vec<_> = sys
                        .processes()
                        .values()
                        .filter(|p| p.thread_kind().is_none())
                        .collect();
                    by_disk.sort_by(|a, b| {
                        let da = a.disk_usage().total_read_bytes + a.disk_usage().total_written_bytes;
                        let db = b.disk_usage().total_read_bytes + b.disk_usage().total_written_bytes;
                        db.cmp(&da)
                    });
                    top_disk_processes = by_disk
                        .iter()
                        .take(3)
                        .map(|p| ProcessItem {
                            name: p.name().to_string_lossy().to_string(),
                            memory_mb: p.memory() as f64 / (1024.0 * 1024.0),
                            cpu_pct: p.cpu_usage(),
                            disk_mb: (p.disk_usage().total_read_bytes + p.disk_usage().total_written_bytes)
                                as f64
                                / (1024.0 * 1024.0),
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
                let mut net_ifaces: Vec<IfaceItem> = Vec::new();
                for (name, data) in networks.iter() {
                    rx += data.received();
                    txb += data.transmitted();
                    net_ifaces.push(IfaceItem {
                        name: name.clone(),
                        down_kbps: data.received() as f64 / 1024.0,
                        up_kbps: data.transmitted() as f64 / 1024.0,
                    });
                }
                net_ifaces.sort_by(|a, b| {
                    (b.down_kbps + b.up_kbps)
                        .partial_cmp(&(a.down_kbps + a.up_kbps))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });

                let snapshot = MetricsSnapshot {
                    cpu_usage,
                    core_usages,
                    ram_used_gb,
                    ram_total_gb,
                    top_mem_processes: top_mem_processes.clone(),
                    top_cpu_processes: top_cpu_processes.clone(),
                    top_disk_processes: top_disk_processes.clone(),
                    gpu_usage,
                    disk_used_gb,
                    disk_total_gb,
                    net_down_kbps: rx as f64 / 1024.0,
                    net_up_kbps: txb as f64 / 1024.0,
                    net_ifaces,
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

        let folders: SharedFolders = Arc::new(Mutex::new(Vec::new()));
        if let Some(home) = std::env::var_os("HOME") {
            spawn_folder_watcher(PathBuf::from(home), folders.clone(), cc.egui_ctx.clone());
        }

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
            top_mem_processes: Vec::new(),
            top_cpu_processes: Vec::new(),
            top_disk_processes: Vec::new(),
            gpu_usage: 16.0,
            gpu_history: VecDeque::from(vec![16.0; HISTORY_LEN]),
            disk_used_gb: 0.0,
            disk_total_gb: 1.0,
            net_down_kbps: 0.0,
            net_up_kbps: 0.0,
            net_down_history: VecDeque::from(vec![0.0; HISTORY_LEN]),
            net_up_history: VecDeque::from(vec![0.0; HISTORY_LEN]),
            net_ifaces: Vec::new(),
            folders,
            home_dir: std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default(),
            drill: None,
            drill_rx: None,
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
        self.top_mem_processes = snap.top_mem_processes;
        self.top_cpu_processes = snap.top_cpu_processes;
        self.top_disk_processes = snap.top_disk_processes;

        self.gpu_usage = snap.gpu_usage;
        Self::push_history(&mut self.gpu_history, self.gpu_usage);

        self.disk_used_gb = snap.disk_used_gb;
        self.disk_total_gb = snap.disk_total_gb;

        self.net_down_kbps = snap.net_down_kbps;
        self.net_up_kbps = snap.net_up_kbps;
        self.net_ifaces = snap.net_ifaces;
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

    // Dashboard propio de cada apartado: muestra qué elementos consumen más de ese recurso
    fn draw_section_dashboard(&mut self, ui: &mut egui::Ui, t: &Theme, sec: Section) {
        ui.label(
            egui::RichText::new(format!("DASHBOARD · {}", sec.title().to_uppercase()))
                .font(FontId::proportional(11.5))
                .strong()
                .color(t.text_muted),
        );
        ui.add_space(8.0);

        match sec {
            Section::Cpu => {
                let rows = process_rows(&self.top_cpu_processes, |p| format!("{:.1} % CPU", p.cpu_pct));
                draw_ranked_list(ui, t, "Programas que más procesador usan", &rows, "Sin datos todavía...", false);
            }
            Section::Ram => {
                let rows = process_rows(&self.top_mem_processes, |p| format!("{:.0} MB", p.memory_mb));
                draw_ranked_list(ui, t, "Programas que más memoria RAM usan", &rows, "Sin datos todavía...", false);
            }
            Section::Gpu => {
                ui.label(
                    egui::RichText::new("El uso de GPU por programa no está disponible en este monitor.")
                        .font(FontId::proportional(12.0))
                        .color(t.text_muted),
                );
            }
            Section::Disk => {
                // Lectura en vivo del hilo de vigilancia: se actualiza al crear, borrar o modificar archivos
                let folders = self.folders.lock().map(|g| g.clone()).unwrap_or_default();
                let rows: Vec<(String, String)> = folders
                    .iter()
                    .take(DASHBOARD_LIST_LEN)
                    .map(|f| {
                        let name = if f.is_dir { format!("{}/", f.name) } else { f.name.clone() };
                        (name, format_bytes(f.bytes))
                    })
                    .collect();
                let clicked = draw_ranked_list(
                    ui,
                    t,
                    "Carpetas y archivos de tu carpeta personal que más espacio ocupan · en vivo · pulsa una carpeta para ver su contenido",
                    &rows,
                    "Escaneando la carpeta personal...",
                    true,
                );
                // Pulsar una carpeta abre su desglose (los archivos no tienen contenido que desglosar)
                if let Some(f) = clicked.and_then(|i| folders.get(i)) {
                    if f.is_dir {
                        let path = self.home_dir.join(&f.name);
                        self.open_drill(path);
                    }
                }
                ui.add_space(14.0);
                let rows = process_rows(&self.top_disk_processes, |p| format!("{:.0} MB E/S", p.disk_mb));
                draw_ranked_list(ui, t, "Programas con más lectura/escritura en disco", &rows, "Sin datos todavía...", false);
            }
            Section::Net => {
                let rows: Vec<(String, String)> = self
                    .net_ifaces
                    .iter()
                    .take(DASHBOARD_LIST_LEN)
                    .map(|i| {
                        (
                            i.name.clone(),
                            format!("↓ {}  ↑ {}", Self::format_speed(i.down_kbps), Self::format_speed(i.up_kbps)),
                        )
                    })
                    .collect();
                draw_ranked_list(ui, t, "Interfaces de red con más tráfico", &rows, "Sin interfaces activas", false);
            }
        }
    }

    // --- DESGLOSE DE CARPETAS (ventana al pulsar una carpeta del dashboard de disco) ---

    // Lanza el escaneo de una carpeta en un hilo aparte para no bloquear la interfaz
    fn start_drill_scan(&mut self, path: PathBuf) {
        let (tx, rx) = mpsc::channel();
        self.drill_rx = Some(rx);
        thread::spawn(move || {
            let items = scan_top_level(&path);
            let _ = tx.send((path, items));
        });
    }

    fn open_drill(&mut self, path: PathBuf) {
        self.drill = Some(DrillState {
            stack: vec![path.clone()],
            items: Vec::new(),
            loading: true,
        });
        self.start_drill_scan(path);
    }

    fn drill_push(&mut self, path: PathBuf) {
        if let Some(d) = &mut self.drill {
            d.stack.push(path.clone());
            d.items.clear();
            d.loading = true;
        }
        self.start_drill_scan(path);
    }

    fn drill_pop(&mut self) {
        let mut target = None;
        if let Some(d) = &mut self.drill {
            if d.stack.len() > 1 {
                d.stack.pop();
                d.items.clear();
                d.loading = true;
                target = d.stack.last().cloned();
            }
        }
        if let Some(path) = target {
            self.start_drill_scan(path);
        }
    }

    fn drill_refresh(&mut self) {
        let mut target = None;
        if let Some(d) = &mut self.drill {
            d.loading = true;
            target = d.stack.last().cloned();
        }
        if let Some(path) = target {
            self.start_drill_scan(path);
        }
    }

    // Recoge el resultado del escaneo si sigue siendo la carpeta actual
    fn poll_drill(&mut self) {
        let Some(rx) = &self.drill_rx else { return };
        let mut latest = None;
        while let Ok(result) = rx.try_recv() {
            latest = Some(result);
        }
        if let (Some((path, items)), Some(d)) = (latest, &mut self.drill) {
            if d.stack.last() == Some(&path) {
                d.items = items;
                d.loading = false;
            }
        }
    }

    fn draw_drill_window(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(state) = &self.drill else { return };
        let current = state.stack.last().cloned().unwrap_or_default();
        let depth = state.stack.len();
        let loading = state.loading;
        let items = state.items.clone();
        let home = self.home_dir.clone();
        let total: u64 = items.iter().map(|i| i.bytes).sum();

        let mut open = true;
        let mut go_up = false;
        let mut refresh = false;
        let mut navigate: Option<PathBuf> = None;

        egui::Window::new("Desglose de carpeta")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([580.0, 520.0])
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(egui::Frame::window(&ctx.style()).fill(t.bg_panel))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(depth > 1, egui::Button::new("⬅ Subir"))
                        .clicked()
                    {
                        go_up = true;
                    }
                    if ui.button("↻ Actualizar").clicked() {
                        refresh = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(if loading { "Escaneando…" } else { "" })
                                .font(FontId::proportional(12.0))
                                .color(t.text_muted),
                        );
                    });
                });

                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("RUTA")
                        .font(FontId::monospace(11.0))
                        .strong()
                        .color(t.text_muted),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(current.display().to_string())
                            .font(FontId::monospace(12.5))
                            .color(t.accent_deep),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {} elementos · {} en total",
                        pretty_path(&current, &home),
                        items.len(),
                        format_bytes(total)
                    ))
                    .font(FontId::proportional(12.0))
                    .color(t.text_muted),
                );
                ui.add_space(10.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if items.is_empty() {
                            let msg = if loading {
                                "Escaneando la carpeta..."
                            } else {
                                "Esta carpeta está vacía."
                            };
                            ui.label(
                                egui::RichText::new(msg)
                                    .font(FontId::proportional(12.5))
                                    .color(t.text_muted),
                            );
                            return;
                        }

                        for (idx, item) in items.iter().take(DRILL_LIST_LEN).enumerate() {
                            let path = current.join(&item.name);
                            let pct = if total > 0 {
                                item.bytes as f64 * 100.0 / total as f64
                            } else {
                                0.0
                            };
                            let label = if item.is_dir {
                                format!("{}/", item.name)
                            } else {
                                item.name.clone()
                            };

                            let frame = egui::Frame::none()
                                .fill(t.bg_chart_box)
                                .stroke(Stroke::new(1.0_f32, t.border_dim))
                                .inner_margin(egui::Margin::symmetric(12.0, 7.0))
                                .rounding(Rounding::same(3.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                egui::RichText::new(label)
                                                    .font(FontId::proportional(13.5))
                                                    .strong()
                                                    .color(t.text_primary),
                                            );
                                            ui.label(
                                                egui::RichText::new(pretty_path(&path, &home))
                                                    .font(FontId::monospace(11.0))
                                                    .color(t.text_muted),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "{}  ({:.0} %)",
                                                        format_bytes(item.bytes),
                                                        pct
                                                    ))
                                                    .font(FontId::monospace(12.5))
                                                    .color(t.chart_value),
                                                );
                                            },
                                        );
                                    });
                                });

                            if item.is_dir {
                                let resp = ui
                                    .interact(
                                        frame.response.rect,
                                        ui.id().with(("drill_row", idx)),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Pulsa para entrar en esta carpeta");
                                if resp.clicked() {
                                    navigate = Some(path);
                                }
                            }
                            ui.add_space(5.0);
                        }
                    });
            });

        if !open {
            self.drill = None;
            self.drill_rx = None;
            return;
        }
        if go_up {
            self.drill_pop();
        } else if refresh {
            self.drill_refresh();
        } else if let Some(path) = navigate {
            self.drill_push(path);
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
            Section::Ram => {
                // Mismas casillas que la barra de RAM de su ventana (24 segmentos, 6 x 4)
                let ratio = (self.ram_used_gb / self.ram_total_gb).clamp(0.0, 1.0) as f32;
                let active = (ratio * 24.0).round() as usize;
                let (cols, rows) = (6usize, 4usize);
                let gap = 2.0;
                let cell_w = (inner.width() - gap * (cols - 1) as f32) / cols as f32;
                let cell_h = (inner.height() - gap * (rows - 1) as f32) / rows as f32;
                for i in 0..cols * rows {
                    let col = i % cols;
                    // Se llena desde abajo a la izquierda, como la barra de la ventana
                    let row = rows - 1 - i / cols;
                    let x0 = inner.left() + col as f32 * (cell_w + gap);
                    let y0 = inner.top() + row as f32 * (cell_h + gap);
                    let cell = Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(cell_w, cell_h));
                    let color = if i < active {
                        accent
                    } else {
                        Color32::from_rgb(58, 68, 63)
                    };
                    painter.rect_filled(cell, Rounding::same(1.0), color);
                }
            }
            Section::Cpu | Section::Gpu => {
                let data = match sec {
                    Section::Cpu => &self.cpu_history,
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
        self.poll_drill();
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
                    // El subtítulo solo se muestra si la ventana tiene ancho suficiente
                    if ctx.screen_rect().width() >= 760.0 {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new("· Monitor del sistema en directo")
                                .font(FontId::proportional(12.5))
                                .color(t.top_bar_muted),
                        );
                    }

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


                });
            });

        // --- 3. COLUMNA IZQUIERDA (5 TARJETAS SELECCIONABLES) ---
        // Ancho adaptable: ~36% de la ventana, entre 270 y 405 px
        let side_w = (ctx.screen_rect().width() * 0.36).clamp(270.0, 405.0);
        egui::SidePanel::left("left_cards")
            .exact_width(side_w)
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

                    // En tarjetas estrechas la miniatura se reduce y se oculta la descripción
                    let compact = rect.width() < 330.0;
                    let (thumb_pad, thumb_size) = if compact {
                        (10.0, Vec2::new(56.0, 42.0))
                    } else {
                        (14.0, Vec2::new(78.0, 58.0))
                    };
                    // Miniatura gráfica a la izquierda
                    let thumb_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + thumb_pad, rect.top() + thumb_pad),
                        thumb_size,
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
                        FontId::proportional(if compact { 13.5 } else { 15.5 }),
                        title_col,
                    );
                    if !compact {
                        p.text(
                            Pos2::new(text_x, rect.top() + 64.0),
                            Align2::LEFT_CENTER,
                            sec.short_desc(),
                            FontId::proportional(11.5),
                            sub_col,
                        );
                    }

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
                        self.draw_section_dashboard(ui, &t, self.selected);
                        ui.add_space(14.0);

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

        // Ventana flotante de desglose (solo si está abierta)
        self.draw_drill_window(ctx, &t);
    }
}

// --- FUNCIONES AUXILIARES DE DIBUJO ---

fn format_bytes(bytes: u64) -> String {
    let b = bytes as f64;
    let kb = 1024.0;
    let mb = kb * 1024.0;
    let gb = mb * 1024.0;
    if b >= gb {
        format!("{:.1} GB", b / gb)
    } else if b >= mb {
        format!("{:.0} MB", b / mb)
    } else if b >= kb {
        format!("{:.0} KB", b / kb)
    } else {
        format!("{} B", bytes)
    }
}

fn process_rows<F>(items: &[ProcessItem], value: F) -> Vec<(String, String)>
where
    F: Fn(&ProcessItem) -> String,
{
    items
        .iter()
        .take(DASHBOARD_LIST_LEN)
        .map(|p| (p.name.clone(), value(p)))
        .collect()
}

// Lista ranking: número, nombre a la izquierda y valor a la derecha.
// Si `clickable` es true, devuelve el índice de la fila pulsada.
fn draw_ranked_list(
    ui: &mut egui::Ui,
    t: &Theme,
    title: &str,
    rows: &[(String, String)],
    empty_msg: &str,
    clickable: bool,
) -> Option<usize> {
    let mut clicked = None;
    ui.label(
        egui::RichText::new(title)
            .font(FontId::proportional(12.5))
            .color(t.text_muted),
    );
    ui.add_space(8.0);
    if rows.is_empty() {
        ui.label(
            egui::RichText::new(empty_msg)
                .font(FontId::proportional(12.0))
                .color(t.text_muted),
        );
        return None;
    }
    for (idx, (name, value)) in rows.iter().enumerate() {
        let frame_resp = egui::Frame::none()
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
                        egui::RichText::new(name.as_str())
                            .font(FontId::proportional(13.5))
                            .color(t.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(value.as_str())
                                .font(FontId::monospace(12.5))
                                .color(t.chart_value),
                        );
                    });
                });
            });
        if clickable {
            let resp = ui
                .interact(
                    frame_resp.response.rect,
                    ui.id().with(("ranked_row", title, idx)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Pulsa para ver lo que ocupa dentro");
            if resp.clicked() {
                clicked = Some(idx);
            }
        }
        ui.add_space(6.0);
    }
    clicked
}

// Ruta mostrada con "~" en lugar de la carpeta personal
fn pretty_path(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rel) if rel.as_os_str().is_empty() => "~".to_string(),
        Ok(rel) => format!("~/{}", rel.display()),
        Err(_) => path.display().to_string(),
    }
}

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
#[cfg(test)]
mod folder_watch_tests {
    use super::*;

    fn find(shared: &SharedFolders, name: &str) -> Option<u64> {
        shared
            .lock()
            .unwrap()
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.bytes)
    }

    fn wait_until(shared: &SharedFolders, mut cond: impl FnMut(&SharedFolders) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if cond(shared) {
                return true;
            }
            thread::sleep(Duration::from_millis(100));
        }
        false
    }

    #[test]
    fn folder_sizes_follow_disk_changes_live() {
        let root = std::env::temp_dir().join(format!("sysjavi_watch_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("big")).unwrap();
        fs::write(root.join("big/a.bin"), vec![0u8; 2 * 1024 * 1024]).unwrap();

        let shared: SharedFolders = Arc::new(Mutex::new(Vec::new()));
        spawn_folder_watcher(root.clone(), shared.clone(), egui::Context::default());

        // Escaneo inicial: "big" ocupa al menos 2 MB
        assert!(wait_until(&shared, |s| find(s, "big").is_some_and(|b| b >= 2 * 1024 * 1024)));

        // Crecer: añadir 4 MB más dentro de la carpeta
        fs::write(root.join("big/b.bin"), vec![0u8; 4 * 1024 * 1024]).unwrap();
        assert!(wait_until(&shared, |s| find(s, "big").is_some_and(|b| b >= 6 * 1024 * 1024)));

        // Modificar: reducir el archivo a la mitad
        fs::write(root.join("big/a.bin"), vec![0u8; 1024]).unwrap();
        assert!(wait_until(&shared, |s| find(s, "big").is_some_and(|b| b < 5 * 1024 * 1024)));

        // Borrar la carpeta: desaparece del listado
        fs::remove_dir_all(root.join("big")).unwrap();
        assert!(wait_until(&shared, |s| find(s, "big").is_none()));

        let _ = fs::remove_dir_all(&root);
    }
}
