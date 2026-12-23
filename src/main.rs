#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod engine;
mod media;
mod picker;
mod text;
mod theme;
mod views;
mod widgets;

use std::sync::Arc;

/// Procedurally drawn app icon: rounded gradient tile with a play triangle.
fn app_icon() -> egui::IconData {
    let size = 64usize;
    let mut rgba = vec![0u8; size * size * 4];
    let a = [86.0f32, 134.0, 255.0];
    let b = [147.0f32, 112.0, 255.0];
    let radius = 15.0f32;
    let half = size as f32 / 2.0;
    // play triangle (in pixel space)
    let tri = [(23.0f32, 15.0), (49.0, 32.0), (23.0, 49.0)];
    let sign = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| (p.0 - r.0) * (q.1 - r.1) - (q.0 - r.0) * (p.1 - r.1);
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            // rounded-rect coverage
            let qx = (fx - half).abs() - (half - radius);
            let qy = (fy - half).abs() - (half - radius);
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            let t = (x as f32 / size as f32).clamp(0.0, 1.0);
            let mut col = [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ];
            // inside triangle test
            let p = (fx, fy);
            let d1 = sign(p, tri[0], tri[1]);
            let d2 = sign(p, tri[1], tri[2]);
            let d3 = sign(p, tri[2], tri[0]);
            let inside = (d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0) || (d1 <= 0.0 && d2 <= 0.0 && d3 <= 0.0);
            if inside {
                // soft edge
                let edge = (d1.abs().min(d2.abs()).min(d3.abs()) / 1.4).clamp(0.0, 1.0);
                for k in 0..3 {
                    col[k] = col[k] + (255.0 - col[k]) * edge;
                }
            }
            let i = (y * size + x) * 4;
            rgba[i] = col[0] as u8;
            rgba[i + 1] = col[1] as u8;
            rgba[i + 2] = col[2] as u8;
            rgba[i + 3] = (cov * 255.0) as u8;
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1220.0, 820.0])
            .with_min_inner_size([980.0, 640.0])
            .with_title("TubeDock")
            .with_app_id("tubedock")
            .with_icon(Arc::new(app_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "TubeDock",
        options,
        Box::new(|cc| Ok(Box::new(app::TubeDock::new(cc)))),
    )
}
