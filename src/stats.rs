//! Lightweight runtime statistics helpers: sampling the Plex Media Server
//! process and rendering small history sparklines.
//!
//! This module is self-contained: it only depends on `egui` and `sysinfo`.

use std::collections::VecDeque;

/// A single point-in-time measurement.
#[derive(Clone, Copy, Default, Debug)]
pub struct Sample {
    pub bandwidth_mbps: f32,
    pub cpu_pct: f32,
    pub mem_mb: f32,
}

/// Timestamped history of samples.
pub struct History {
    samples: VecDeque<(f64, Sample)>,
}

impl History {
    pub fn new() -> Self {
        Self {
            samples: VecDeque::new(),
        }
    }

    pub fn push(&mut self, now: f64, sample: Sample) {
        self.samples.push_back((now, sample));
    }

    /// Drop every entry older than `now - window_secs`.
    pub fn prune(&mut self, now: f64, window_secs: f64) {
        let cutoff = now - window_secs;
        self.samples.retain(|(t, _)| *t >= cutoff);
    }

    pub fn latest(&self) -> Option<Sample> {
        self.samples.back().map(|(_, sample)| *sample)
    }

    /// Collect the values inside the window, capped at the last 240 points.
    pub fn series(
        &self,
        now: f64,
        window_secs: f64,
        pick: fn(&Sample) -> f32,
    ) -> Vec<f32> {
        let cutoff = now - window_secs;
        let mut out: Vec<f32> = self
            .samples
            .iter()
            .filter(|(t, _)| *t >= cutoff)
            .map(|(_, sample)| pick(sample))
            .collect();

        if out.len() > 240 {
            let excess = out.len() - 240;
            out.drain(..excess);
        }

        out
    }

    pub fn bandwidth(&self, now: f64, w: f64) -> Vec<f32> {
        self.series(now, w, |s| s.bandwidth_mbps)
    }

    pub fn cpu(&self, now: f64, w: f64) -> Vec<f32> {
        self.series(now, w, |s| s.cpu_pct)
    }

    pub fn mem(&self, now: f64, w: f64) -> Vec<f32> {
        self.series(now, w, |s| s.mem_mb)
    }
}

/// Samples CPU and memory usage of the local Plex Media Server process.
pub struct Monitor {
    system: sysinfo::System,
}

impl Monitor {
    pub fn new() -> Self {
        Self {
            system: sysinfo::System::new(),
        }
    }

    /// Returns `(cpu_percent, memory_mb)` for the Plex Media Server process,
    /// or `(0.0, 0.0)` when it is not running.
    pub fn sample(&mut self) -> (f32, f32) {
        // Only refresh process CPU/memory. `refresh_all()` also re-reads disks,
        // networks and every CPU, which is far more work than this needs.
        self.system
            .refresh_processes(sysinfo::ProcessesToUpdate::All, true);

        for process in self.system.processes().values() {
            let name = process.name().to_string_lossy().to_lowercase();
            if name.contains("plex media server") {
                return (
                    process.cpu_usage(),
                    process.memory() as f32 / (1024.0 * 1024.0),
                );
            }
        }

        (0.0, 0.0)
    }
}

/// Draw a small filled sparkline covering the available width.
pub fn sparkline(ui: &mut egui::Ui, values: &[f32], color: egui::Color32, height: f32) {
    let (rect, _response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );

    // Ignore degenerate rects (zero height, collapsed layout, ...).
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }

    let painter = ui.painter();

    painter.rect_filled(
        rect,
        egui::CornerRadius::same(8),
        egui::Color32::from_rgb(0x10, 0x14, 0x1B),
    );

    // Three faint horizontal grid lines at 25%, 50% and 75% height.
    let grid_color = egui::Color32::from_rgb(0x1E, 0x24, 0x2F);
    for i in 1..=3 {
        let y = rect.top() + rect.height() * (i as f32 / 4.0);
        painter.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            egui::Stroke::new(1.0_f32, grid_color),
        );
    }

    if values.len() < 2 {
        return;
    }

    let pad = 6.0;
    let inner_left = rect.left() + pad;
    let inner_right = rect.right() - pad;
    let inner_top = rect.top() + pad;
    let inner_bottom = rect.bottom() - pad;
    let inner_w = inner_right - inner_left;
    let inner_h = inner_bottom - inner_top;

    if inner_w <= 0.0 || inner_h <= 0.0 {
        return;
    }

    let max = values.iter().cloned().fold(0.0f32, f32::max).max(1.0);
    let last_index = (values.len() - 1) as f32;

    let mut points = Vec::with_capacity(values.len());
    for (i, value) in values.iter().enumerate() {
        let t = i as f32 / last_index;
        let x = inner_left + t * inner_w;
        let ratio = (value / max).clamp(0.0, 1.0);
        let y = inner_bottom - ratio * inner_h;
        points.push(egui::pos2(x, y));
    }

    // Filled area: the line plus a closing path along the bottom edge.
    let mut area = points.clone();
    area.push(egui::pos2(inner_right, inner_bottom));
    area.push(egui::pos2(inner_left, inner_bottom));
    painter.add(egui::Shape::convex_polygon(
        area,
        color.gamma_multiply(0.15),
        egui::Stroke::NONE,
    ));

    painter.add(egui::Shape::line(points, egui::Stroke::new(1.5_f32, color)));
}
