use std::path::PathBuf;

use eframe::egui;
use spectra::gui::SpectraGuiApp;

fn main() -> eframe::Result<()> {
    let files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .filter(|arg| !arg.to_string_lossy().starts_with('-'))
        .map(PathBuf::from)
        .collect();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SPECTRA — Spectroscopy Workbench")
            .with_inner_size([1280.0, 780.0])
            .with_min_inner_size([840.0, 560.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "SPECTRA — Spectroscopy Workbench",
        native_options,
        Box::new(move |cc| Ok(Box::new(SpectraGuiApp::new(cc, files)))),
    )
}
