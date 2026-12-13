use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use eframe::egui::{
    self, Align, Color32, ComboBox, FontId, Key, Layout, RichText, ScrollArea, Stroke, Ui, Vec2,
};
use egui_plot::{Line, LineStyle, MarkerShape, Plot, PlotPoint, PlotPoints, Points, Polygon, Text, VLine};

use crate::app::{ActiveTab, App, Modal};
use crate::data::{
    best_peak_label_in_context, match_cnmr, match_ftir_with_context, match_hnmr,
    match_solvent_impurities, match_uvvis, photon_energy_ev, spectral_zone_name, uvvis_color_info,
    DemoPreset, SolventId, SpectrumKind, YUnit,
};
use crate::deconv::{DeconvResult, PeakShape};
use crate::digitize::digitize_spectrum_image;
use crate::export::{ExportFormat, ExportPeakMode, ExportStyle};
use crate::kitty_plot::wavelength_to_rgb;
use crate::matcher::LibraryMatch;
use crate::mixture::MixtureMatch;
use crate::processing::{
    absorbance_to_transmittance, analyze_hnmr_multiplet, interpolate_y, BaselineMode, DerivOrder,
    NormMode, OpticsMode, SmoothLevel, SpectralOp, YAxisPreference,
};
use crate::ui::format_y_val;

mod studios;
mod tabs;

const TRACE_PALETTE_DARK: [Color32; 6] = [
    Color32::from_rgb(138, 242, 162), // luminous mint-green
    Color32::from_rgb(250, 200, 92),  // bright gold-yellow
    Color32::from_rgb(94, 224, 212),  // vivid aqua-cyan
    Color32::from_rgb(206, 152, 240), // luminous lavender
    Color32::from_rgb(245, 124, 124), // bright coral
    Color32::from_rgb(244, 232, 122), // electric lemon
];

const TRACE_PALETTE_LIGHT: [Color32; 6] = [
    Color32::from_rgb(36, 128, 60),
    Color32::from_rgb(184, 104, 16),
    Color32::from_rgb(20, 116, 112),
    Color32::from_rgb(124, 58, 148),
    Color32::from_rgb(176, 48, 48),
    Color32::from_rgb(144, 116, 16),
];

const SPECTRUM_EXTENSIONS: &[&str] = &[
    "csv", "tsv", "txt", "dpt", "asc", "xy", "jdx", "dx", "jcamp", "spc", "spa", "opus", "0", "1",
    "2", "png", "jpg", "jpeg", "webp", "bmp",
];

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];

pub enum MatchOutcome {
    Single(Vec<LibraryMatch>),
    Mixture(Vec<MixtureMatch>),
}

/// State for every desktop "Studio" window plus its background workers.
pub struct StudioState {
    pub show_deconv: bool,
    pub show_matcher: bool,
    pub show_integration: bool,
    pub show_math: bool,
    pub show_optics: bool,
    pub show_calib: bool,
    pub show_export: bool,
    pub show_libraries: bool,

    // Deconvolution
    pub deconv_shape: PeakShape,
    pub deconv_max_peaks: usize,
    pub deconv_fit_baseline: bool,
    pub deconv_x_lo: String,
    pub deconv_x_hi: String,
    pub deconv_result: Option<DeconvResult>,
    pub deconv_feedback: Option<String>,
    pub deconv_rx: Option<Receiver<std::result::Result<DeconvResult, String>>>,

    // Library matcher / NNLS mixture
    pub match_mixture_mode: bool,
    pub match_use_r2: bool,
    pub match_results: Vec<LibraryMatch>,
    pub match_mixture_results: Vec<MixtureMatch>,
    pub match_selected: usize,
    pub match_feedback: Option<String>,
    pub match_rx: Option<Receiver<MatchOutcome>>,

    // Spectral math
    pub math_op: SpectralOp,
    pub math_trace_a: usize,
    pub math_trace_b: usize,
    pub math_k: f64,
    pub math_feedback: Option<String>,

    // ATR / optics
    pub optics_feedback: Option<String>,

    // Calibration
    pub calib_target: String,
    pub calib_feedback: Option<String>,

    // Export
    pub export_format: ExportFormat,
    pub export_style: ExportStyle,
    pub export_stacked: bool,
    pub export_zoom: bool,
    pub export_peaks: ExportPeakMode,
    pub export_title: String,
    pub export_feedback: Option<String>,

    // Library manager
    pub lib_checks: Vec<bool>,
    pub lib_feedback: Option<String>,
    pub lib_statuses: Vec<crate::io::InstalledPackStatus>,
    pub lib_status_loaded: bool,
    pub lib_download_active: bool,

    // Integration selection
    pub int_selected: usize,

    // Help filter
    pub help_filter: String,
}

impl Default for StudioState {
    fn default() -> Self {
        Self {
            show_deconv: false,
            show_matcher: false,
            show_integration: false,
            show_math: false,
            show_optics: false,
            show_calib: false,
            show_export: false,
            show_libraries: false,
            deconv_shape: PeakShape::PseudoVoigt,
            deconv_max_peaks: 3,
            deconv_fit_baseline: true,
            deconv_x_lo: String::new(),
            deconv_x_hi: String::new(),
            deconv_result: None,
            deconv_feedback: None,
            deconv_rx: None,
            match_mixture_mode: false,
            match_use_r2: false,
            match_results: Vec::new(),
            match_mixture_results: Vec::new(),
            match_selected: 0,
            match_feedback: None,
            match_rx: None,
            math_op: SpectralOp::Subtract,
            math_trace_a: 0,
            math_trace_b: 1,
            math_k: 1.0,
            math_feedback: None,
            optics_feedback: None,
            calib_target: String::new(),
            calib_feedback: None,
            export_format: ExportFormat::Svg,
            export_style: ExportStyle::Acs,
            export_stacked: false,
            export_zoom: false,
            export_peaks: ExportPeakMode::PinnedAndAuto,
            export_title: String::new(),
            export_feedback: None,
            lib_checks: vec![false; crate::io::LIBRARY_PACKS.len()],
            lib_feedback: None,
            lib_statuses: Vec::new(),
            lib_status_loaded: false,
            lib_download_active: false,
            int_selected: 0,
            help_filter: String::new(),
        }
    }
}

pub struct SpectraGuiApp {
    pub app: App,
    dark_mode: bool,
    theme_applied: bool,
    show_help: bool,
    show_grid: bool,
    unicode_ok: bool,
    reset_zoom_pending: bool,
    clamp_bounds_pending: Option<([f64; 2], [f64; 2])>,
    bottom_height: f32,
    show_bottom: bool,
    pub studio: StudioState,
}

impl SpectraGuiApp {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> Self {
        let unicode_ok = install_unicode_fallback_fonts(&cc.egui_ctx);
        let app = App::new(files, None);
        let mut gui = Self {
            app,
            dark_mode: true,
            theme_applied: false,
            show_help: false,
            show_grid: true,
            unicode_ok,
            reset_zoom_pending: false,
            clamp_bounds_pending: None,
            bottom_height: 115.0,
            show_bottom: true,
            studio: StudioState::default(),
        };
        gui.apply_theme(&cc.egui_ctx);
        gui
    }

    fn glyph(&self, fancy: &'static str, plain: &'static str) -> &'static str {
        if self.unicode_ok {
            fancy
        } else {
            plain
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.dark_mode {
            let mut v = egui::Visuals::dark();
            v.panel_fill = Color32::from_rgb(22, 27, 30);
            v.window_fill = Color32::from_rgb(30, 36, 40);
            v.extreme_bg_color = Color32::from_rgb(7, 10, 9);
            v.faint_bg_color = Color32::from_rgb(16, 22, 18);
            v.override_text_color = Some(Color32::from_rgb(230, 234, 224));
            v.widgets.noninteractive.bg_fill = Color32::from_rgb(30, 36, 40);
            v.widgets.noninteractive.fg_stroke =
                Stroke::new(1.0_f32, Color32::from_rgb(210, 218, 206));
            v.widgets.noninteractive.bg_stroke =
                Stroke::new(0.7_f32, Color32::from_rgba_unmultiplied(72, 86, 78, 70));
            v.widgets.inactive.bg_fill = Color32::from_rgb(42, 50, 56);
            v.widgets.hovered.bg_fill = Color32::from_rgb(56, 68, 74);
            v.widgets.active.bg_fill = Color32::from_rgb(68, 86, 76);
            v.selection.bg_fill = Color32::from_rgb(66, 110, 82);
            ctx.set_visuals(v);
        } else {
            let mut v = egui::Visuals::light();
            v.panel_fill = Color32::from_rgb(244, 246, 243);
            v.window_fill = Color32::from_rgb(252, 253, 251);
            v.extreme_bg_color = Color32::from_rgb(255, 255, 255);
            v.widgets.noninteractive.bg_stroke =
                Stroke::new(0.7_f32, Color32::from_rgb(218, 224, 220));
            ctx.set_visuals(v);
        }
        self.theme_applied = true;
    }

    fn trace_color(&self, idx: usize) -> Color32 {
        let palette = if self.dark_mode {
            &TRACE_PALETTE_DARK
        } else {
            &TRACE_PALETTE_LIGHT
        };
        palette[idx % palette.len()]
    }

    fn accent_color(&self) -> Color32 {
        if self.dark_mode {
            Color32::from_rgb(132, 204, 122)
        } else {
            Color32::from_rgb(32, 122, 56)
        }
    }

    fn amber_color(&self) -> Color32 {
        if self.dark_mode {
            Color32::from_rgb(232, 176, 96)
        } else {
            Color32::from_rgb(176, 102, 16)
        }
    }

    fn muted_color(&self) -> Color32 {
        if self.dark_mode {
            Color32::from_rgb(142, 156, 144)
        } else {
            Color32::from_rgb(96, 106, 98)
        }
    }

    fn open_file_dialog(&mut self, append: bool) {
        let dialog = rfd::FileDialog::new()
            .set_title(if append {
                "Overlay Spectrum File(s)"
            } else {
                "Open Spectrum File(s)"
            })
            .add_filter("Spectra & Images", SPECTRUM_EXTENSIONS);
        if let Some(paths) = dialog.pick_files() {
            self.load_mixed_paths(paths, append);
        }
    }

    fn is_image_path(path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
            .unwrap_or(false)
    }

    fn load_mixed_paths(&mut self, paths: Vec<PathBuf>, append: bool) {
        let mut spectrum_paths = Vec::new();
        let mut image_paths = Vec::new();
        for p in paths {
            if Self::is_image_path(&p) {
                image_paths.push(p);
            } else {
                spectrum_paths.push(p);
            }
        }

        if !spectrum_paths.is_empty() {
            self.app
                .load_paths(spectrum_paths, None, append, "Loading spectrum...");
            self.reset_zoom_pending = true;
        }

        for (i, img_path) in image_paths.into_iter().enumerate() {
            let kind = self.app.current_kind();
            let (y_unit, x_left, x_right) = match kind {
                SpectrumKind::Ftir => (YUnit::Transmittance, 4000.0, 400.0),
                SpectrumKind::Hnmr => (YUnit::Intensity, 12.0, 0.0),
                SpectrumKind::Cnmr => (YUnit::Intensity, 220.0, 0.0),
                SpectrumKind::UvVis => (YUnit::Absorbance, 190.0, 900.0),
            };
            match digitize_spectrum_image(&img_path, kind, y_unit, x_left, x_right, "auto") {
                Ok(mut spec) => {
                    let should_append = append || !self.app.traces.is_empty() && i > 0;
                    if !should_append {
                        self.app.traces.clear();
                        self.app.pinned_peaks.clear();
                        self.app.deconv_overlay = None;
                        self.app.integration_regions.clear();
                    }
                    spec.color_idx = self.app.traces.len();
                    let name = spec.name.clone();
                    self.app.traces.push(spec);
                    self.app.active_trace = self.app.traces.len().saturating_sub(1);
                    self.app.recompute_processing();
                    self.app.reset_zoom();
                    self.reset_zoom_pending = true;
                    self.app.status_msg = format!("Digitized image: {}", name);
                }
                Err(e) => {
                    self.app.status_msg = format!("Image digitize failed: {}", e);
                }
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = dropped.into_iter().filter_map(|f| f.path).collect();
        if !paths.is_empty() {
            self.load_mixed_paths(paths, false);
        }
    }

    fn render_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("spectra_top_bar").show(ctx, |ui| {
            ui.add_space(3.0);
            // Row 1: File Actions, Mode Tabs, Theme & Help
            ui.horizontal_wrapped(|ui| {
                if ui.button("Open").on_hover_text("Open spectrum file(s) (replaces workspace)").clicked() {
                    self.open_file_dialog(false);
                }
                if ui.button("+ Overlay").on_hover_text("Overlay additional spectrum file(s)").clicked() {
                    self.open_file_dialog(true);
                }

                ui.menu_button("Demos v", |ui| {
                    ui.set_min_width(320.0);
                    for preset in DemoPreset::ALL {
                        if ui.button(preset.label()).clicked() {
                            self.app.load_demo(preset);
                            self.reset_zoom_pending = true;
                            ui.close_menu();
                        }
                    }
                });

                ui.separator();

                let tabs = [
                    (ActiveTab::Ftir, "FTIR"),
                    (ActiveTab::Hnmr, "¹H NMR"),
                    (ActiveTab::Cnmr, "¹³C NMR"),
                    (ActiveTab::UvVis, "UV-Vis"),
                    (ActiveTab::Solvents, "Solvents"),
                    (ActiveTab::PolymerLab, "Polymer Lab"),
                ];
                for (tab, label) in tabs {
                    let selected = self.app.tab == tab;
                    if ui.selectable_label(selected, label).clicked() && !selected {
                        self.app.switch_tab(tab);
                        self.reset_zoom_pending = true;
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Help").on_hover_text("Beginner's guide & lab workflows (?)").clicked() {
                        self.show_help = !self.show_help;
                    }
                    let theme_lbl = if self.dark_mode { "Light" } else { "Dark" };
                    if ui.button(theme_lbl).on_hover_text("Toggle Dark / Light theme").clicked() {
                        self.dark_mode = !self.dark_mode;
                        self.apply_theme(ctx);
                    }
                    ui.label(
                        RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .small()
                            .color(self.muted_color()),
                    );
                });
            });

            ui.separator();

            // Row 2: Signal Processing & Optics Toolbar
            ui.horizontal_wrapped(|ui| {
                let kind = self.app.current_kind();
                let mut changed = false;
                // Any of these controls can rescale the trace envelope, so they
                // must also re-fit the viewport (see the `scale_changed` guard below).
                let mut scale_changed = false;

                let km_active = self.app.process_cfg.optics == OpticsMode::KubelkaMunk;
                let y_toggle_enabled =
                    matches!(kind, SpectrumKind::Ftir | SpectrumKind::UvVis) && !km_active;
                let y_label = match (kind, self.app.process_cfg.y_pref) {
                    (SpectrumKind::Ftir, YAxisPreference::Native) => self.glyph("%T ↔ Abs (%T)", "%T <-> Abs (%T)"),
                    (SpectrumKind::Ftir, YAxisPreference::Swapped) => self.glyph("%T ↔ Abs (Abs)", "%T <-> Abs (Abs)"),
                    (SpectrumKind::UvVis, YAxisPreference::Native) => self.glyph("%T ↔ Abs (Abs)", "%T <-> Abs (Abs)"),
                    (SpectrumKind::UvVis, YAxisPreference::Swapped) => self.glyph("%T ↔ Abs (%T)", "%T <-> Abs (%T)"),
                    _ => "Intensity",
                };
                let y_resp = ui.add_enabled(y_toggle_enabled, egui::Button::new(y_label));
                let y_resp = if km_active {
                    y_resp.on_disabled_hover_text(
                        "Kubelka–Munk F(R) outputs reflectance-transformed units (switch Optics to OFF to toggle %T/Abs)",
                    )
                } else {
                    y_resp.on_hover_text("Toggle transmittance / absorbance display")
                };
                if y_resp.clicked() {
                    self.app.process_cfg.y_pref = match self.app.process_cfg.y_pref {
                        YAxisPreference::Native => YAxisPreference::Swapped,
                        YAxisPreference::Swapped => YAxisPreference::Native,
                    };
                    changed = true;
                    scale_changed = true;
                }

                ui.label("Base:");
                let mut base = self.app.process_cfg.baseline;
                ComboBox::from_id_salt("cb_baseline")
                    .selected_text(base.label())
                    .width(92.0)
                    .show_ui(ui, |ui| {
                        for m in [
                            BaselineMode::Off,
                            BaselineMode::Rubberband,
                            BaselineMode::Asls,
                            BaselineMode::Arpls,
                        ] {
                            if ui.selectable_value(&mut base, m, m.label()).clicked() {
                                self.app.process_cfg.baseline = base;
                                changed = true;
                            }
                        }
                    });

                let optics_enabled = !matches!(kind, SpectrumKind::Hnmr | SpectrumKind::Cnmr);
                let optics_resp = ui.add_enabled_ui(optics_enabled, |ui| {
                    ui.label("Optics:");
                    let mut optics = self.app.process_cfg.optics;
                    ComboBox::from_id_salt("cb_optics")
                        .selected_text(optics.label())
                        .width(88.0)
                        .show_ui(ui, |ui| {
                            for m in [
                                OpticsMode::Off,
                                OpticsMode::AtrDiamond,
                                OpticsMode::AtrZnSe,
                                OpticsMode::AtrGe,
                                OpticsMode::AtrSi,
                                OpticsMode::KubelkaMunk,
                            ] {
                                if ui.selectable_value(&mut optics, m, m.label()).clicked() {
                                    self.app.process_cfg.optics = optics;
                                    changed = true;
                                    scale_changed = true;
                                }
                            }
                        });
                });
                if !optics_enabled {
                    optics_resp.response.on_disabled_hover_text(
                        "Optical ATR / Kubelka–Munk transforms do not apply to NMR spectra",
                    );
                }

                ui.label("Smooth:");
                let mut smooth = self.app.process_cfg.smooth;
                ComboBox::from_id_salt("cb_smooth")
                    .selected_text(smooth.label())
                    .width(68.0)
                    .show_ui(ui, |ui| {
                        for m in [
                            SmoothLevel::Off,
                            SmoothLevel::Win5,
                            SmoothLevel::Win9,
                            SmoothLevel::Win15,
                        ] {
                            if ui.selectable_value(&mut smooth, m, m.label()).clicked() {
                                self.app.process_cfg.smooth = smooth;
                                changed = true;
                            }
                        }
                    });

                ui.label("Norm:");
                let mut norm = self.app.process_cfg.norm;
                ComboBox::from_id_salt("cb_norm")
                    .selected_text(norm.label())
                    .width(74.0)
                    .show_ui(ui, |ui| {
                        for m in [
                            NormMode::Off,
                            NormMode::MinMax,
                            NormMode::VectorSnv,
                            NormMode::Area,
                        ] {
                            if ui.selectable_value(&mut norm, m, m.label()).clicked() {
                                self.app.process_cfg.norm = norm;
                                changed = true;
                                scale_changed = true;
                            }
                        }
                    });

                ui.label("Deriv:");
                let mut deriv = self.app.process_cfg.deriv;
                ComboBox::from_id_salt("cb_deriv")
                    .selected_text(deriv.label())
                    .width(74.0)
                    .show_ui(ui, |ui| {
                        for m in [DerivOrder::Raw, DerivOrder::First, DerivOrder::Second] {
                            if ui.selectable_value(&mut deriv, m, m.label()).clicked() {
                                self.app.process_cfg.deriv = deriv;
                                changed = true;
                                scale_changed = true;
                            }
                        }
                    });

                let co2_label = self.glyph("CO₂ Cut", "CO2 Cut");
                if kind == SpectrumKind::Ftir
                    && ui
                        .checkbox(&mut self.app.process_cfg.atm_co2, co2_label)
                        .changed()
                {
                    changed = true;
                }

                if ui.checkbox(&mut self.app.stacked, "Stack").changed() {
                    scale_changed = true;
                }
                ui.checkbox(&mut self.app.show_peaks, "Peaks");
                ui.checkbox(&mut self.show_grid, "Grid");

                if matches!(kind, SpectrumKind::Hnmr | SpectrumKind::Cnmr) {
                    ui.checkbox(&mut self.app.show_solvent_markers, "Solvent");
                    let mut solv = self.app.nmr_solvent;
                    ComboBox::from_id_salt("cb_nmr_solvent")
                        .selected_text(solv.label())
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            for s in SolventId::ALL {
                                if ui.selectable_value(&mut solv, s, s.label()).clicked() {
                                    self.app.nmr_solvent = solv;
                                }
                            }
                        });
                }

                let mut thresh_pct = (self.app.peak_threshold * 100.0).clamp(2.0, 60.0);
                ui.label("Thresh:");
                if ui
                    .add(
                        egui::Slider::new(&mut thresh_pct, 2.0..=60.0)
                            .suffix("%")
                            .max_decimals(0),
                    )
                    .changed()
                {
                    self.app.peak_threshold = thresh_pct / 100.0;
                    self.app.recompute_peaks();
                }

                if ui.button("Reset Zoom").clicked() {
                    self.app.reset_zoom();
                    self.reset_zoom_pending = true;
                }

                if changed {
                    self.app.recompute_processing();
                }
                if scale_changed {
                    // Re-fit the viewport next frame so traces never jump off-screen.
                    self.reset_zoom_pending = true;
                }
            });

            ui.separator();

            // Row 3: Interactive Studios
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Studios:").small().color(self.muted_color()));
                if ui.button("Deconvolve").on_hover_text("Peak Deconvolution Studio (P)").clicked() {
                    if self.studio.deconv_x_lo.is_empty() {
                        self.studio.deconv_x_lo = format!("{:.2}", self.app.view_x_min);
                        self.studio.deconv_x_hi = format!("{:.2}", self.app.view_x_max);
                    }
                    self.studio.show_deconv = true;
                }
                if ui.button("Match / Mix").on_hover_text("Library HQI matcher & NNLS mixture (M)").clicked() {
                    self.studio.show_matcher = true;
                }
                if ui.button("Integrate").on_hover_text("Quantitative Integration Studio (I)").clicked() {
                    self.studio.show_integration = true;
                }
                if ui.button("Math").on_hover_text("Interactive Spectral Math (o)").clicked() {
                    self.studio.show_math = true;
                }
                let nmr_tab = matches!(self.app.current_kind(), SpectrumKind::Hnmr | SpectrumKind::Cnmr);
                let atr_resp = ui.add_enabled_ui(!nmr_tab, |ui| {
                    ui.button("ATR Config")
                        .on_hover_text("ATR / Optics & baseline parameters (O)")
                });
                if atr_resp.inner.clicked() {
                    self.studio.show_optics = true;
                }
                if nmr_tab {
                    atr_resp.response.on_disabled_hover_text(
                        "ATR / Kubelka–Munk optics do not apply to NMR spectra",
                    );
                }
                if ui.button("Calibrate X").on_hover_text("X-Axis Calibration (X)").clicked() {
                    self.studio.calib_target = format!("{:.4}", self.app.cursor_x);
                    self.studio.show_calib = true;
                }
                if ui.button("Save / Export").on_hover_text("Save data, reports & publication figures (W)").clicked() {
                    self.studio.show_export = true;
                }
                if ui.button("Libraries").on_hover_text("Reference Library Manager (D)").clicked() {
                    self.studio.show_libraries = true;
                }
            });

            ui.add_space(2.0);
        });
    }

    fn render_inspector_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("spectra_inspector")
            .default_width(340.0)
            .min_width(270.0)
            .max_width(480.0)
            .show(ctx, |ui| {
                ui.style_mut().interaction.selectable_labels = true;
                ui.add_space(4.0);
                ui.heading("Inspector");

                ui.horizontal_wrapped(|ui| {
                    if ui.button("Copy Inspector").clicked() {
                        let text = self.app.format_inspector_text();
                        ctx.copy_text(text);
                        self.app.status_msg = "Copied Inspector readout to clipboard".into();
                    }
                    if ui.button(format!("{} Pin Peak", self.glyph("★", "*"))).clicked() {
                        self.app.toggle_pin_at_cursor();
                    }
                    if ui.button("< Prev Peak").clicked() {
                        self.jump_adjacent_peak(-1);
                    }
                    if ui.button("Next Peak >").clicked() {
                        self.jump_adjacent_peak(1);
                    }
                });

                ui.separator();

                let kind = self.app.current_kind();
                let x_str = match kind {
                    SpectrumKind::Ftir => format!("{:.1} cm⁻¹", self.app.cursor_x),
                    SpectrumKind::Hnmr => format!("{:.2} ppm", self.app.cursor_x),
                    SpectrumKind::Cnmr => format!("{:.1} ppm", self.app.cursor_x),
                    SpectrumKind::UvVis => format!("{:.1} nm", self.app.cursor_x),
                };
                let y_str = self
                    .app
                    .processed
                    .get(self.app.active_trace)
                    .and_then(|pt| {
                        interpolate_y(&pt.x, &pt.y, self.app.cursor_x)
                            .map(|v| format!("{} {}", format_y_val(v), pt.y_unit.label()))
                    })
                    .unwrap_or_else(|| "—".into());

                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} = {}", kind.symbol(), x_str)).strong().color(self.accent_color()));
                    ui.separator();
                    ui.label(RichText::new(format!("Y: {}", y_str)).strong());
                });
                ui.label(
                    RichText::new(format!("Zone: {}", spectral_zone_name(kind, self.app.cursor_x)))
                        .color(self.muted_color()),
                );

                if kind == SpectrumKind::UvVis {
                    let ev = photon_energy_ev(self.app.cursor_x);
                    let (abs_region, sol_color) = uvvis_color_info(self.app.cursor_x);
                    ui.label(format!("Photon Energy: {:.2} eV", ev));
                    ui.label(format!("Absorbed: {} · Solution: {}", abs_region, sol_color));
                }

                if kind == SpectrumKind::Hnmr {
                    if let Some(m) = analyze_hnmr_multiplet(
                        &self.app.auto_peaks,
                        self.app.cursor_x,
                        400.0,
                    ) {
                        let j_str = if m.j_hz.is_empty() {
                            String::new()
                        } else {
                            let vals: Vec<String> =
                                m.j_hz.iter().map(|j| format!("{:.1}", j)).collect();
                            format!(" (J = {} Hz @ {:.0} MHz)", vals.join(", "), m.freq_mhz)
                        };
                        ui.label(
                            RichText::new(format!("Multiplet: {}{}", m.multiplicity, j_str))
                                .color(self.amber_color()),
                        );
                    }
                }

                ui.separator();

                ScrollArea::vertical().show(ui, |ui| {
                    // NMR Solvent / Impurity Alerts
                    if matches!(kind, SpectrumKind::Hnmr | SpectrumKind::Cnmr) {
                        let is_c = kind == SpectrumKind::Cnmr;
                        let tol = if is_c { 1.5 } else { 0.08 };
                        let imps = match_solvent_impurities(
                            self.app.nmr_solvent,
                            is_c,
                            self.app.cursor_x,
                            tol,
                        );
                        if !imps.is_empty() {
                            ui.label(RichText::new("Solvent & Impurity Alerts").strong().color(self.amber_color()));
                            for (imp, shift_val, _delta) in imps.into_iter().take(5) {
                                let shift = if is_c {
                                    format!("{:.1} ppm", shift_val)
                                } else {
                                    format!("{:.2} ppm", shift_val)
                                };
                                ui.group(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} {} ({})",
                                            self.glyph("⚠", "!"),
                                            imp.name,
                                            shift
                                        ))
                                        .strong(),
                                    );
                                    if !imp.note.is_empty() {
                                        ui.label(RichText::new(imp.note).small().color(self.muted_color()));
                                    }
                                });
                            }
                            ui.add_space(6.0);
                        }
                    }

                    // Functional Group Assignments
                    ui.label(RichText::new("Functional Group Assignments").strong());
                    let peak_xs: Vec<f64> = self.app.auto_peaks.iter().map(|p| p.x).collect();
                    match kind {
                        SpectrumKind::Ftir => {
                            let hits = match_ftir_with_context(self.app.cursor_x, &peak_xs);
                            if hits.is_empty() {
                                ui.label(RichText::new("No functional group bands at cursor.").color(self.muted_color()));
                            } else {
                                for h in hits.iter().take(6) {
                                    let b = h.band;
                                    ui.group(|ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(RichText::new(b.group).strong());
                                            if h.confirmed {
                                                ui.label(
                                                    RichText::new(self.glyph("✓ confirmed", "OK confirmed"))
                                                        .small()
                                                        .color(self.accent_color()),
                                                );
                                            }
                                        });
                                        ui.label(
                                            RichText::new(format!(
                                                "{:.0}–{:.0} cm⁻¹ · {} · {}",
                                                b.min, b.max, b.mode, b.intensity
                                            ))
                                            .small(),
                                        );
                                        ui.label(RichText::new(b.note).small().color(self.muted_color()));
                                        if !b.confirm.is_empty() {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} {}",
                                                    self.glyph("↳", "->"),
                                                    b.confirm
                                                ))
                                                .small()
                                                .color(self.amber_color()),
                                            );
                                        }
                                    });
                                }
                            }
                        }
                        SpectrumKind::Hnmr => {
                            let hits = match_hnmr(self.app.cursor_x);
                            if hits.is_empty() {
                                ui.label(RichText::new("No ¹H NMR assignments at cursor.").color(self.muted_color()));
                            } else {
                                for b in hits.iter().take(6) {
                                    ui.group(|ui| {
                                        ui.label(RichText::new(b.group).strong());
                                        ui.label(RichText::new(format!("{:.2}–{:.2} ppm · {}", b.min, b.max, b.example)).small());
                                        ui.label(RichText::new(b.note).small().color(self.muted_color()));
                                    });
                                }
                            }
                        }
                        SpectrumKind::Cnmr => {
                            let hits = match_cnmr(self.app.cursor_x);
                            if hits.is_empty() {
                                ui.label(RichText::new("No ¹³C NMR assignments at cursor.").color(self.muted_color()));
                            } else {
                                for b in hits.iter().take(6) {
                                    ui.group(|ui| {
                                        ui.label(RichText::new(b.group).strong());
                                        ui.label(RichText::new(format!("{:.0}–{:.0} ppm · {}", b.min, b.max, b.example)).small());
                                        ui.label(RichText::new(b.note).small().color(self.muted_color()));
                                    });
                                }
                            }
                        }
                        SpectrumKind::UvVis => {
                            let hits = match_uvvis(self.app.cursor_x);
                            if hits.is_empty() {
                                ui.label(RichText::new("No UV-Vis chromophores at cursor.").color(self.muted_color()));
                            } else {
                                for b in hits.iter().take(6) {
                                    ui.group(|ui| {
                                        ui.label(RichText::new(b.group).strong());
                                        ui.label(RichText::new(format!("{:.0}–{:.0} nm · {} · ε {}", b.min, b.max, b.transition, b.epsilon)).small());
                                        ui.label(RichText::new(b.note).small().color(self.muted_color()));
                                    });
                                }
                            }
                        }
                    }

                    // Active trace polymer signature / context label
                    if !peak_xs.is_empty() {
                        let ctx_lbl = best_peak_label_in_context(
                            kind,
                            self.app.cursor_x,
                            &peak_xs,
                            self.app.nmr_solvent,
                        );
                        if !ctx_lbl.is_empty() {
                            ui.add_space(6.0);
                            ui.label(RichText::new("Context / Polymer Signature").strong());
                            ui.group(|ui| {
                                ui.label(ctx_lbl);
                            });
                        }
                    }
                });
            });
    }

    fn jump_adjacent_peak(&mut self, dir: isize) {
        if self.app.auto_peaks.is_empty() {
            return;
        }
        let len = self.app.auto_peaks.len() as isize;
        let next = (self.app.selected_peak as isize + dir).rem_euclid(len) as usize;
        self.app.selected_peak = next;
        let x = self.app.auto_peaks[next].x;
        self.app.jump_to_x(x);
    }

    fn render_bottom_panel(&mut self, ctx: &egui::Context) {
        // Slim, always-visible status bar pinned to the very bottom of the window.
        egui::TopBottomPanel::bottom("spectra_status_bar")
            .exact_height(24.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&self.app.status_msg)
                            .small()
                            .color(self.muted_color()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if self.show_bottom {
                            "v Hide Traces/Peaks"
                        } else {
                            "^ Show Traces/Peaks"
                        };
                        if ui.button(label).clicked() {
                            self.show_bottom = !self.show_bottom;
                        }
                    });
                });
            });

        if !self.show_bottom {
            return;
        }

        egui::TopBottomPanel::bottom("spectra_bottom_panel")
            .exact_height(self.bottom_height)
            .show(ctx, |ui| {
                // Subtle 5px full-width drag handle for resizing the panel.
                let (handle_rect, resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 5.0),
                    egui::Sense::drag(),
                );
                let resp = resp.on_hover_cursor(egui::CursorIcon::ResizeVertical);
                let handle_col = if resp.hovered() || resp.dragged() {
                    self.accent_color()
                } else {
                    self.muted_color()
                };
                ui.painter().rect_filled(handle_rect, 2.0, handle_col);
                if resp.dragged() {
                    self.bottom_height =
                        (self.bottom_height - resp.drag_delta().y).clamp(64.0, 300.0);
                }

                let list_h = (self.bottom_height - 32.0).max(34.0);
                ui.columns(2, |cols| {
                    // Left: Loaded Traces
                    cols[0].label(RichText::new(format!("Loaded Traces ({})", self.app.traces.len())).strong());
                    ScrollArea::vertical()
                        .id_salt("traces_scroll")
                        .max_height(list_h)
                        .min_scrolled_height(list_h)
                        .auto_shrink([false, false])
                        .show(&mut cols[0], |ui| {
                            let mut remove_idx: Option<usize> = None;
                            let mut select_idx: Option<usize> = None;
                            for idx in 0..self.app.traces.len() {
                                let color = self.trace_color(self.app.traces[idx].color_idx);
                                let is_active = idx == self.app.active_trace;
                                let pt_count = self.app.traces[idx].x.len();
                                let y_cursor = self
                                    .app
                                    .processed
                                    .get(idx)
                                    .and_then(|pt| interpolate_y(&pt.x, &pt.y, self.app.cursor_x))
                                    .map(format_y_val)
                                    .unwrap_or_else(|| "—".into());

                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut self.app.traces[idx].visible, "");
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), egui::Sense::hover());
                                    ui.painter().rect_filled(rect, 2.0, color);
                                    let name = &self.app.traces[idx].name;
                                    if ui.selectable_label(is_active, name).clicked() {
                                        select_idx = Some(idx);
                                    }
                                    ui.label(RichText::new(format!("({} pts · Y={})", pt_count, y_cursor)).small().color(self.muted_color()));
                                    if self.app.traces.len() > 1 && ui.small_button("x").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                });
                            }
                            if let Some(idx) = select_idx {
                                self.app.active_trace = idx;
                                self.app.recompute_peaks();
                                self.app.recompute_integrations();
                            }
                            if let Some(idx) = remove_idx {
                                self.app.active_trace = idx;
                                self.app.remove_active_trace();
                            }
                        });

                    // Right: Detected & Pinned Peaks
                    cols[1].label(
                        RichText::new(format!(
                            "Peaks ({} {} pinned · {} auto)",
                            self.glyph("★", "*"),
                            self.app.pinned_peaks.len(),
                            self.app.auto_peaks.len()
                        ))
                        .strong(),
                    );
                    ScrollArea::vertical()
                        .id_salt("peaks_scroll")
                        .max_height(list_h)
                        .min_scrolled_height(list_h)
                        .auto_shrink([false, false])
                        .show(&mut cols[1], |ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            let kind = self.app.current_kind();
                            let freq_mhz = self
                                .app
                                .traces
                                .get(self.app.active_trace)
                                .map(crate::processing::spectrum_nmr_freq_mhz)
                                .unwrap_or(400.0);
                            let mut unpin_idx: Option<usize> = None;
                            let mut jump_x: Option<f64> = None;

                            for (i, p) in self.app.pinned_peaks.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    let lbl = p.label.replace("[solvent/imp]", "[solv]");
                                    let txt = format!("{} {}  {}", self.glyph("★", "*"), format_x_val(p.x, kind), lbl);
                                    if ui.selectable_label(false, RichText::new(txt).color(self.amber_color())).clicked() {
                                        jump_x = Some(p.x);
                                    }
                                    if ui.small_button("x").clicked() {
                                        unpin_idx = Some(i);
                                    }
                                });
                            }
                            if let Some(i) = unpin_idx {
                                self.app.pinned_peaks.remove(i);
                            }

                            for (i, p) in self.app.auto_peaks.iter().enumerate() {
                                let selected = i == self.app.selected_peak;
                                let fwhm_str = p
                                    .fwhm
                                    .map(|w| match kind {
                                        SpectrumKind::Hnmr => {
                                            format!(" · FWHM {:.3} ({:.1} Hz)", w, w * freq_mhz)
                                        }
                                        SpectrumKind::Cnmr => format!(" · FWHM {:.2}", w),
                                        SpectrumKind::Ftir | SpectrumKind::UvVis => {
                                            format!(" · FWHM {:.0}", w)
                                        }
                                    })
                                    .unwrap_or_default();
                                let lbl = p.label.replace("[solvent/imp]", "[solv]");
                                let txt = format!(
                                    "{} · prom {:.0}%{}  {}",
                                    format_x_val(p.x, kind),
                                    p.prominence * 100.0,
                                    fwhm_str,
                                    lbl
                                );
                                if ui.selectable_label(selected, txt).clicked() {
                                    self.app.selected_peak = i;
                                    jump_x = Some(p.x);
                                }
                            }

                            if let Some(x) = jump_x {
                                self.app.jump_to_x(x);
                            }
                        });
                });
            });
    }

    fn render_center_panel(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| match self.app.tab {
            ActiveTab::Solvents => tabs::show_solvents(self, ui),
            ActiveTab::PolymerLab => tabs::show_polymer_lab(self, ui),
            _ => self.render_spectrum_plot(ui),
        });
    }

    fn render_spectrum_plot(&mut self, ui: &mut Ui) {
        let kind = self.app.current_kind();
        let reversed = kind.is_x_reversed();
        let plot_x = |x: f64| if reversed { -x } else { x };
        let real_x = |px: f64| if reversed { -px } else { px };

        let y_unit = self
            .app
            .processed
            .get(self.app.active_trace)
            .map(|pt| pt.y_unit)
            .unwrap_or(YUnit::Absorbance);

        let y_axis_lbl = if self.app.process_cfg.optics == OpticsMode::KubelkaMunk
            && y_unit == YUnit::Absorbance
        {
            "K-M F(R)"
        } else {
            y_unit.label()
        };

        let (full_lo, full_hi) = self.app.full_bounds();
        let full_span = (full_hi - full_lo).abs().max(1.0);
        let x_pad = 0.02 * full_span;
        let valid_px_lo = plot_x(full_lo).min(plot_x(full_hi));
        let valid_px_hi = plot_x(full_lo).max(plot_x(full_hi));
        let padded_px_lo = valid_px_lo - x_pad;
        let padded_px_hi = valid_px_hi + x_pad;

        let mut plot = Plot::new("spectra_main_plot")
            .set_margin_fraction(Vec2::new(0.0, 0.06))
            .include_x(padded_px_lo)
            .include_x(padded_px_hi)
            .x_axis_label(format!("{} ({})", kind.symbol(), kind.x_unit()))
            .y_axis_label(y_axis_lbl)
            .show_grid(self.show_grid)
            .x_grid_spacer(egui_plot::uniform_grid_spacer(|input| {
                let span = (input.bounds.1 - input.bounds.0).abs().max(1e-6);
                let raw = span / 8.0;
                let mag = 10f64.powf(raw.log10().floor());
                let norm = raw / mag;
                let step = if norm < 1.5 {
                    1.0
                } else if norm < 3.5 {
                    2.0
                } else if norm < 7.5 {
                    5.0
                } else {
                    10.0
                } * mag;
                [step * 2.0, step, step * 0.5]
            }))
            .x_axis_formatter(move |mark, _range| format_x_tick(real_x(mark.value), kind))
            .label_formatter(move |name, value| {
                let rx = real_x(value.x);
                if name.is_empty() {
                    format!("{}\nY = {}", format_x_val(rx, kind), format_y_val(value.y))
                } else {
                    format!("{}\n{}\nY = {}", name, format_x_val(rx, kind), format_y_val(value.y))
                }
            });

        if self.reset_zoom_pending {
            plot = plot.reset();
            self.reset_zoom_pending = false;
        }

        // Compute stack spacing if stacked
        let stack_step = if self.app.stacked {
            let mut max_span = 0.0_f64;
            for (idx, tr) in self.app.traces.iter().enumerate() {
                if !tr.visible {
                    continue;
                }
                if let Some(pt) = self.app.processed.get(idx) {
                    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                    for &y in &pt.y {
                        if y.is_finite() {
                            lo = lo.min(y);
                            hi = hi.max(y);
                        }
                    }
                    if lo.is_finite() && hi.is_finite() {
                        max_span = max_span.max(hi - lo);
                    }
                }
            }
            if max_span > 0.0 {
                max_span * 1.1
            } else {
                1.0
            }
        } else {
            0.0
        };

        // True vertical envelope across all visible traces (including stack offsets).
        let mut data_y_lo = f64::INFINITY;
        let mut data_y_hi = f64::NEG_INFINITY;
        let mut vis_ord = 0usize;
        for (idx, tr) in self.app.traces.iter().enumerate() {
            if !tr.visible {
                continue;
            }
            let Some(pt) = self.app.processed.get(idx) else {
                continue;
            };
            let offset = if self.app.stacked {
                vis_ord as f64 * stack_step
            } else {
                0.0
            };
            vis_ord += 1;
            for &y in &pt.y {
                if y.is_finite() {
                    data_y_lo = data_y_lo.min(y + offset);
                    data_y_hi = data_y_hi.max(y + offset);
                }
            }
        }
        if !data_y_lo.is_finite() || !data_y_hi.is_finite() {
            data_y_lo = 0.0;
            data_y_hi = 1.0;
        }

        let (valid_y_lo, valid_y_hi) = if y_unit == YUnit::Transmittance && !self.app.stacked {
            let lo = (data_y_lo - 10.0).min(-4.0).max(-12.0);
            (lo, 106.0_f64)
        } else {
            let y_span = (data_y_hi - data_y_lo).max(1e-6);
            (data_y_lo - 0.14 * y_span, data_y_hi + 0.18 * y_span)
        };

        // Gridlines in egui_plot 0.29 are painted from `visuals.text_color()`, so
        // dim it only inside the plot scope to keep toolbars/Inspector crisp.
        let grid_text = if self.dark_mode {
            Color32::from_rgb(104, 120, 106)
        } else {
            Color32::from_rgb(150, 160, 152)
        };
        let prev_plot_text = ui.visuals().override_text_color;
        ui.visuals_mut().override_text_color = Some(grid_text);
        let plot_resp = plot.show(ui, |plot_ui| {
            // Apply a pending clamp for BOTH axes (set on the previous frame).
            if let Some(([x0, y0], [x1, y1])) = self.clamp_bounds_pending.take() {
                plot_ui.set_plot_bounds(egui_plot::PlotBounds::from_min_max([x0, y0], [x1, y1]));
            }

            // 1. Integration regions (translucent teal polygons)
            let mut y_min_global = f64::INFINITY;
            let mut y_max_global = f64::NEG_INFINITY;
            if let Some(active_pt) = self.app.processed.get(self.app.active_trace) {
                for &y in &active_pt.y {
                    if y.is_finite() {
                        y_min_global = y_min_global.min(y);
                        y_max_global = y_max_global.max(y);
                    }
                }
            }
            if !y_min_global.is_finite() {
                y_min_global = 0.0;
                y_max_global = 1.0;
            }
            // For %T the band fills from the deepest absorption up to the 100% line;
            // for absorbance it fills from the floor up to the global maximum.
            let (poly_y_lo, poly_y_hi) = if y_unit == YUnit::Transmittance {
                (y_min_global, 100.0_f64)
            } else {
                (y_min_global, y_max_global)
            };

            // Track placed integral labels so close resonances never overlap.
            let mut placed_int: Vec<(f64, f64)> = Vec::new();
            let int_bounds = plot_ui.plot_bounds();
            let vis_x_span = (int_bounds.max()[0] - int_bounds.min()[0]).abs().max(1e-9);
            let y_span = (y_max_global - y_min_global).max(1e-9);

            for (reg_idx, reg) in self.app.integration_regions.iter().enumerate() {
                let x0 = plot_x(reg.x_lo);
                let x1 = plot_x(reg.x_hi);
                let poly = Polygon::new(PlotPoints::from(vec![
                    [x0, poly_y_lo],
                    [x0, poly_y_hi],
                    [x1, poly_y_hi],
                    [x1, poly_y_lo],
                ]))
                .name(format!("Int {}", reg.label))
                .fill_color(Color32::from_rgba_unmultiplied(64, 180, 160, 42))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(64, 180, 160, 140)));
                plot_ui.polygon(poly);

                if let Some(rel) = self.app.integration_relative(reg_idx) {
                    let is_ref = reg_idx == self.app.integration_ref_idx;
                    let label = if is_ref {
                        format!("*{:.2}", rel)
                    } else {
                        format!("{:.2}", rel)
                    };
                    let cx = plot_x(0.5 * (reg.x_lo + reg.x_hi));
                    // Stagger into up to three vertical tiers when labels collide.
                    let mut label_y = y_max_global - 0.045 * y_span;
                    for tier in 0..3 {
                        let candidate = if y_unit == YUnit::Transmittance {
                            100.0 - (0.045 + 0.075 * tier as f64)
                                * (100.0 - y_min_global).max(1e-6)
                        } else {
                            y_max_global - (0.045 + 0.075 * tier as f64) * y_span
                        };
                        label_y = candidate;
                        let collides = placed_int.iter().any(|&(ox, oy)| {
                            (cx - ox).abs() < vis_x_span * 0.055
                                && (candidate - oy).abs() < y_span * 0.055
                        });
                        if !collides {
                            break;
                        }
                    }
                    placed_int.push((cx, label_y));
                    plot_ui.text(
                        Text::new(
                            PlotPoint::new(cx, label_y),
                            RichText::new(label).font(FontId::proportional(12.0)).strong(),
                        )
                        .color(Color32::from_rgb(120, 220, 190))
                        .anchor(egui::Align2::CENTER_TOP),
                    );
                }
            }

            // 2. Visible traces
            let mut visible_ord = 0usize;
            for (idx, tr) in self.app.traces.iter().enumerate() {
                if !tr.visible {
                    continue;
                }
                let Some(pt) = self.app.processed.get(idx) else {
                    continue;
                };
                let offset = if self.app.stacked {
                    visible_ord as f64 * stack_step
                } else {
                    0.0
                };
                visible_ord += 1;

                let pts: Vec<[f64; 2]> = pt
                    .x
                    .iter()
                    .zip(pt.y.iter())
                    .map(|(&x, &y)| [plot_x(x), y + offset])
                    .collect();
                let color = self.trace_color(tr.color_idx);
                let width = if idx == self.app.active_trace { 2.2_f32 } else { 1.3_f32 };
                plot_ui.line(
                    Line::new(PlotPoints::from(pts))
                        .name(&tr.name)
                        .color(color)
                        .width(width),
                );
            }

            // 3. Deconvolution overlay
            if let Some(ref ov) = self.app.deconv_overlay {
                let to_y = |abs_y: f64| {
                    if y_unit == YUnit::Transmittance {
                        absorbance_to_transmittance(abs_y)
                    } else {
                        abs_y
                    }
                };
                for (ci, comp) in ov.result.components.iter().enumerate() {
                    let pts: Vec<[f64; 2]> = ov
                        .result
                        .x
                        .iter()
                        .zip(comp.iter())
                        .map(|(&x, &y)| [plot_x(x), to_y(y)])
                        .collect();
                    plot_ui.line(
                        Line::new(PlotPoints::from(pts))
                            .name(format!("Comp {}", ci + 1))
                            .color(Color32::from_rgb(130, 185, 225))
                            .style(LineStyle::dashed_dense())
                            .width(1.2_f32),
                    );
                }
                let fit_pts: Vec<[f64; 2]> = ov
                    .result
                    .x
                    .iter()
                    .zip(ov.result.y_fit.iter())
                    .map(|(&x, &y)| [plot_x(x), to_y(y)])
                    .collect();
                plot_ui.line(
                    Line::new(PlotPoints::from(fit_pts))
                        .name("Deconv Fit")
                        .color(Color32::from_rgb(240, 196, 80))
                        .width(2.0_f32),
                );
                if ov.show_residual {
                    let res_pts: Vec<[f64; 2]> = ov
                        .result
                        .x
                        .iter()
                        .zip(ov.result.y_residual.iter())
                        .map(|(&x, &r)| [plot_x(x), r])
                        .collect();
                    plot_ui.line(
                        Line::new(PlotPoints::from(res_pts))
                            .name("Deconv Residual")
                            .color(Color32::from_rgb(220, 115, 115))
                            .style(LineStyle::dotted_dense())
                            .width(1.3_f32),
                    );
                }
            }

            // 4. NMR solvent / water markers
            if self.app.show_solvent_markers && matches!(kind, SpectrumKind::Hnmr | SpectrumKind::Cnmr) {
                let solv_color = Color32::from_rgba_unmultiplied(210, 140, 80, 170);
                if kind == SpectrumKind::Hnmr {
                    for &ppm in self.app.nmr_solvent.residual_h() {
                        plot_ui.vline(
                            VLine::new(plot_x(ppm))
                                .name(format!("{} ({:.2})", self.app.nmr_solvent.label(), ppm))
                                .color(solv_color)
                                .style(LineStyle::dashed_loose()),
                        );
                    }
                    let h2o = self.app.nmr_solvent.water_h();
                    plot_ui.vline(
                        VLine::new(plot_x(h2o))
                            .name(format!("H₂O ({:.2})", h2o))
                            .color(Color32::from_rgba_unmultiplied(110, 175, 230, 170))
                            .style(LineStyle::dashed_loose()),
                    );
                } else {
                    for &ppm in self.app.nmr_solvent.residual_c() {
                        plot_ui.vline(
                            VLine::new(plot_x(ppm))
                                .name(format!("{} ({:.1})", self.app.nmr_solvent.label(), ppm))
                                .color(solv_color)
                                .style(LineStyle::dashed_loose()),
                        );
                    }
                }
            }

            // 5. Auto-detected & pinned peak markers
            if self.app.show_peaks && !self.app.auto_peaks.is_empty() {
                let pts: Vec<[f64; 2]> = self
                    .app
                    .auto_peaks
                    .iter()
                    .map(|p| [plot_x(p.x), p.y])
                    .collect();
                plot_ui.points(
                    Points::new(PlotPoints::from(pts))
                        .name("Auto Peaks")
                        .color(self.accent_color())
                        .radius(3.5_f32)
                        .shape(MarkerShape::Diamond),
                );
            }

            if !self.app.pinned_peaks.is_empty() {
                let pts: Vec<[f64; 2]> = self
                    .app
                    .pinned_peaks
                    .iter()
                    .map(|p| [plot_x(p.x), p.y])
                    .collect();
                plot_ui.points(
                    Points::new(PlotPoints::from(pts))
                        .name("Pinned Peaks")
                        .color(self.amber_color())
                        .radius(5.0_f32)
                        .shape(MarkerShape::Asterisk),
                );
            }

            // 5b. Direction-aware, collision-free peak labels.
            {
                let pb = plot_ui.plot_bounds();
                let vis_x_span = (pb.max()[0] - pb.min()[0]).abs().max(1e-6);
                let vis_y_span = (pb.max()[1] - pb.min()[1]).abs().max(1e-6);
                let (base_dy, step_dy, anchor) = if y_unit == YUnit::Transmittance {
                    (
                        -0.045 * vis_y_span,
                        -0.055 * vis_y_span,
                        egui::Align2::CENTER_TOP,
                    )
                } else {
                    (
                        0.045 * vis_y_span,
                        0.055 * vis_y_span,
                        egui::Align2::CENTER_BOTTOM,
                    )
                };
                let plain_label = if self.dark_mode {
                    Color32::from_rgb(222, 245, 228)
                } else {
                    Color32::from_rgb(24, 34, 28)
                };

                let mut items: Vec<(f64, f64, String, Color32)> = Vec::new();
                for p in &self.app.pinned_peaks {
                    items.push((
                        plot_x(p.x),
                        p.y,
                        format!("{} {}", self.glyph("★", "*"), format_x_tick(p.x, kind)),
                        self.amber_color(),
                    ));
                }
                if self.app.show_peaks {
                    for p in self.app.auto_peaks.iter().take(14) {
                        items.push((plot_x(p.x), p.y, format_x_tick(p.x, kind), plain_label));
                    }
                }

                let mut ref_lines: Vec<f64> = vec![plot_x(self.app.cursor_x)];
                if self.app.show_solvent_markers
                    && matches!(kind, SpectrumKind::Hnmr | SpectrumKind::Cnmr)
                {
                    if kind == SpectrumKind::Hnmr {
                        for &ppm in self.app.nmr_solvent.residual_h() {
                            ref_lines.push(plot_x(ppm));
                        }
                        ref_lines.push(plot_x(self.app.nmr_solvent.water_h()));
                    } else {
                        for &ppm in self.app.nmr_solvent.residual_c() {
                            ref_lines.push(plot_x(ppm));
                        }
                    }
                }
                let top_anchor = y_unit == YUnit::Transmittance;
                let center_x = 0.5 * (pb.min()[0] + pb.max()[0]);
                let left_edge = pb.min()[0] + vis_x_span * 0.06;
                let right_edge = pb.max()[0] - vis_x_span * 0.06;

                let mut placed: Vec<(f64, f64)> = Vec::new();
                for (ox, oy, text, color) in items {
                    let mut y = oy + base_dy;
                    for tier in 0..3 {
                        let collides = placed.iter().any(|&(px, py)| {
                            (px - ox).abs() < vis_x_span * 0.048
                                && (y - py).abs() < vis_y_span * 0.052
                        });
                        if !collides {
                            break;
                        }
                        if tier < 2 {
                            y = oy + base_dy + step_dy * (tier as f64 + 1.0);
                        }
                    }

                    // Keep numbers off the cursor/solvent lines and away from
                    // the plot borders by nudging horizontally when needed.
                    let near_line = ref_lines
                        .iter()
                        .any(|&lx| (lx - ox).abs() < vis_x_span * 0.025);
                    let near_edge = ox < left_edge || ox > right_edge;
                    let mut label_x = ox;
                    let mut label_anchor = anchor;
                    if near_line || near_edge {
                        let go_right = if near_edge {
                            ox < center_x
                        } else {
                            ox <= center_x
                        };
                        let nudge = vis_x_span * 0.012;
                        label_x = if go_right { ox + nudge } else { ox - nudge };
                        label_anchor = match (go_right, top_anchor) {
                            (true, true) => egui::Align2::LEFT_TOP,
                            (true, false) => egui::Align2::LEFT_BOTTOM,
                            (false, true) => egui::Align2::RIGHT_TOP,
                            (false, false) => egui::Align2::RIGHT_BOTTOM,
                        };
                    }

                    placed.push((label_x, y));
                    plot_ui.text(
                        Text::new(
                            PlotPoint::new(label_x, y),
                            RichText::new(text).font(FontId::proportional(10.5)),
                        )
                        .color(color)
                        .anchor(label_anchor),
                    );
                }
            }

            // 6. Vertical cursor crosshair
            let cursor_col = if self.dark_mode {
                Color32::from_rgba_unmultiplied(235, 235, 235, 190)
            } else {
                Color32::from_rgba_unmultiplied(32, 36, 42, 190)
            };
            plot_ui.vline(
                VLine::new(plot_x(self.app.cursor_x))
                    .name("Cursor")
                    .color(cursor_col)
                    .width(1.2_f32),
            );
        });
        ui.visuals_mut().override_text_color = prev_plot_text;

        // Sync zoom bounds back to App & clamp BOTH axes to the true data envelope.
        let bounds = plot_resp.transform.bounds();
        let px_min = bounds.min()[0];
        let px_max = bounds.max()[0];
        let py_min = bounds.min()[1];
        let py_max = bounds.max()[1];
        // `full_lo`/`full_hi` and the padded X limits were resolved above.
        // Preserve the current zoom width, but never let either axis drift past the data.
        let x_width = (px_max - px_min).clamp(1e-9, full_span);
        let y_width = (py_max - py_min).clamp(1e-9, valid_y_hi - valid_y_lo);
        let x_overflow = px_min < padded_px_lo || px_max > padded_px_hi;
        let y_overflow = py_min < valid_y_lo || py_max > valid_y_hi;
        if x_overflow || y_overflow {
            let new_x0 = px_min.clamp(padded_px_lo, (padded_px_hi - x_width).max(padded_px_lo));
            let new_y0 = py_min.clamp(valid_y_lo, (valid_y_hi - y_width).max(valid_y_lo));
            self.clamp_bounds_pending =
                Some(([new_x0, new_y0], [new_x0 + x_width, new_y0 + y_width]));
        }

        let x_a = real_x(px_min);
        let x_b = real_x(px_max);
        self.app.view_x_min = x_a.min(x_b).max(full_lo);
        self.app.view_x_max = x_a.max(x_b).min(full_hi);

        // Click on plot updates cursor_x
        if plot_resp.response.clicked() {
            if let Some(pos) = plot_resp.response.interact_pointer_pos() {
                let val = plot_resp.transform.value_from_position(pos);
                let clicked_x = real_x(val.x);
                if clicked_x.is_finite() {
                    self.app.cursor_x = clicked_x;
                }
            }
        }

        // UV-Vis visible-light rainbow strip (380-750 nm) along bottom edge of plot
        if kind == SpectrumKind::UvVis {
            let rect = plot_resp.response.rect;
            let strip_h = 6.0;
            let y_top = rect.bottom() - strip_h - 2.0;
            let y_bot = rect.bottom() - 2.0;
            let painter = ui.painter_at(rect);
            let nm_lo = 380.0_f64.max(self.app.view_x_min);
            let nm_hi = 750.0_f64.min(self.app.view_x_max);
            if nm_hi > nm_lo {
                let steps = 74;
                for i in 0..steps {
                    let a = nm_lo + (nm_hi - nm_lo) * (i as f64 / steps as f64);
                    let b = nm_lo + (nm_hi - nm_lo) * ((i + 1) as f64 / steps as f64);
                    let pa = plot_resp.transform.position_from_point(&PlotPoint::new(a, 0.0));
                    let pb = plot_resp.transform.position_from_point(&PlotPoint::new(b, 0.0));
                    let (r, g, bl) = wavelength_to_rgb((a + b) * 0.5);
                    let seg = egui::Rect::from_min_max(
                        egui::pos2(pa.x.min(pb.x), y_top),
                        egui::pos2(pa.x.max(pb.x) + 0.5, y_bot),
                    );
                    painter.rect_filled(seg, 0.0, Color32::from_rgb(r, g, bl));
                }
            }
        }
    }

    fn render_help_window(&mut self, ctx: &egui::Context) {
        if !self.show_help {
            return;
        }
        let mut open = self.show_help;
        egui::Window::new(format!(
            "SPECTRA v{} — Beginner & Lab Guide",
            env!("CARGO_PKG_VERSION")
        ))
            .open(&mut open)
            .default_width(640.0)
            .default_height(520.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.style_mut().interaction.selectable_labels = true;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Filter:").strong());
                    ui.add(
                        egui::TextEdit::singleline(&mut self.studio.help_filter)
                            .hint_text("e.g. baseline, integrate, Mn, shortcut")
                            .desired_width(280.0),
                    );
                    if ui.button("Clear").clicked() {
                        self.studio.help_filter.clear();
                    }
                });
                ui.separator();
                let filter = self.studio.help_filter.trim().to_ascii_lowercase();
                let guide = crate::ui::help_guide_text();
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut shown = 0usize;
                        for line in guide.lines() {
                            if !filter.is_empty()
                                && !line.to_ascii_lowercase().contains(&filter)
                            {
                                continue;
                            }
                            shown += 1;
                            if line.trim().is_empty() {
                                ui.add_space(3.0);
                            } else {
                                ui.label(
                                    RichText::new(line)
                                        .monospace()
                                        .size(12.0)
                                        .color(
                                            if line.starts_with("  ") && !line.starts_with("   ") {
                                                self.accent_color()
                                            } else if self.dark_mode {
                                                Color32::from_rgb(208, 216, 204)
                                            } else {
                                                Color32::from_rgb(44, 50, 46)
                                            },
                                        ),
                                );
                            }
                        }
                        if shown == 0 {
                            ui.label(
                                RichText::new("No guide lines match that filter.")
                                    .color(self.amber_color()),
                            );
                        }
                    });
            });
        self.show_help = open;
    }
}

impl eframe::App for SpectraGuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.theme_applied {
            self.apply_theme(ctx);
        }

        self.app.poll_background();
        self.poll_studio_workers();

        // The desktop UI owns its own Studio windows; harvest export feedback that
        // `App` stores on the (TUI-only) modal, then keep that slot clear.
        if let Modal::Export(st) = &self.app.modal {
            if st.feedback.is_some() {
                self.studio.export_feedback = st.feedback.clone();
            }
            self.app.modal = Modal::None;
        } else if !matches!(self.app.modal, Modal::None) {
            self.app.modal = Modal::None;
        }

        if self.app.pending.is_some()
            || self.app.download_rx.is_some()
            || self.studio.deconv_rx.is_some()
            || self.studio.match_rx.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        self.handle_keyboard(ctx);
        self.handle_dropped_files(ctx);
        self.render_top_bar(ctx);
        self.render_inspector_panel(ctx);
        self.render_bottom_panel(ctx);
        self.render_center_panel(ctx);
        self.render_help_window(ctx);
        studios::show_all(self, ctx);
    }
}

impl SpectraGuiApp {
    fn poll_studio_workers(&mut self) {
        if let Some(rx) = &self.studio.deconv_rx {
            match rx.try_recv() {
                Ok(Ok(res)) => {
                    let summary = format!(
                        "Fitted {} peak(s) · R² = {:.5} · RMSE = {:.4}",
                        res.peaks.len(),
                        res.r_squared,
                        res.rmse
                    );
                    self.app.deconv_overlay = Some(crate::app::DeconvOverlay {
                        trace_idx: self.app.active_trace,
                        result: res.clone(),
                        show_components: true,
                        show_residual: false,
                        proc_sig: crate::app::DeconvProcSig::from_cfg(self.app.process_cfg),
                    });
                    self.studio.deconv_result = Some(res);
                    self.studio.deconv_feedback = Some(summary.clone());
                    self.app.status_msg = format!("Deconvolution: {}", summary);
                    self.studio.deconv_rx = None;
                }
                Ok(Err(e)) => {
                    self.studio.deconv_feedback = Some(format!("Fit error: {}", e));
                    self.app.status_msg = format!("Deconvolution failed: {}", e);
                    self.studio.deconv_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.studio.deconv_feedback =
                        Some("Deconvolution worker stopped unexpectedly".into());
                    self.studio.deconv_rx = None;
                }
            }
        }

        if let Some(rx) = &self.studio.match_rx {
            match rx.try_recv() {
                Ok(MatchOutcome::Single(results)) => {
                    self.studio.match_feedback = Some(if results.is_empty() {
                        "No library matches — check that the active trace has data".into()
                    } else {
                        format!("{} candidate(s) ranked by HQI", results.len())
                    });
                    self.studio.match_results = results;
                    self.studio.match_selected = 0;
                    self.studio.match_rx = None;
                }
                Ok(MatchOutcome::Mixture(results)) => {
                    self.studio.match_feedback = Some(if results.is_empty() {
                        "No multi-component fit — try a wider spectral window".into()
                    } else {
                        format!(
                            "{} candidate blend(s) — top {:.1}% composite HQI",
                            results.len(),
                            results[0].composite_hqi_pct
                        )
                    });
                    self.studio.match_mixture_results = results;
                    self.studio.match_selected = 0;
                    self.studio.match_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.studio.match_feedback =
                        Some("Library matcher worker stopped unexpectedly".into());
                    self.studio.match_rx = None;
                }
            }
        }
    }

    fn handle_keyboard(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Text(text) => {
                    for ch in text.chars() {
                        if ch.is_control() {
                            continue;
                        }
                        let shift = ch.is_uppercase() || ctx.input(|i| i.modifiers.shift);
                        let mapped = normalize_gui_char(ch, shift);
                        self.handle_shortcut_char(mapped, shift, ctx);
                    }
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } => match key {
                    Key::ArrowLeft => {
                        self.app.move_cursor(-1.0, modifiers.shift);
                        ctx.request_repaint();
                    }
                    Key::ArrowRight => {
                        self.app.move_cursor(1.0, modifiers.shift);
                        ctx.request_repaint();
                    }
                    Key::Escape => {
                        if !self.close_top_studio() && self.show_help {
                            self.show_help = false;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn close_top_studio(&mut self) -> bool {
        let s = &mut self.studio;
        for flag in [
            &mut s.show_deconv,
            &mut s.show_matcher,
            &mut s.show_integration,
            &mut s.show_math,
            &mut s.show_optics,
            &mut s.show_calib,
            &mut s.show_export,
            &mut s.show_libraries,
        ] {
            if *flag {
                *flag = false;
                return true;
            }
        }
        false
    }

    fn handle_shortcut_char(&mut self, ch: char, shift: bool, ctx: &egui::Context) {
        match ch {
            '1' => self.switch_tab_from_key(ActiveTab::Ftir),
            '2' => self.switch_tab_from_key(ActiveTab::Hnmr),
            '3' => self.switch_tab_from_key(ActiveTab::Cnmr),
            '4' => self.switch_tab_from_key(ActiveTab::UvVis),
            '5' => self.switch_tab_from_key(ActiveTab::Solvents),
            '6' => self.switch_tab_from_key(ActiveTab::PolymerLab),
            'a' => {
                if matches!(
                    self.app.current_kind(),
                    SpectrumKind::Ftir | SpectrumKind::UvVis
                ) {
                    self.app.process_cfg.y_pref = match self.app.process_cfg.y_pref {
                        YAxisPreference::Native => YAxisPreference::Swapped,
                        YAxisPreference::Swapped => YAxisPreference::Native,
                    };
                    self.app.recompute_processing();
                }
            }
            'A' => {
                self.app.process_cfg.optics = self.app.process_cfg.optics.next();
                self.app.recompute_processing();
                self.app.status_msg =
                    format!("Optical Physics Correction: {}", self.app.process_cfg.optics.label());
            }
            'b' => {
                self.app.process_cfg.baseline = match self.app.process_cfg.baseline {
                    BaselineMode::Off => BaselineMode::Rubberband,
                    BaselineMode::Rubberband => BaselineMode::Asls,
                    BaselineMode::Asls => BaselineMode::Arpls,
                    BaselineMode::Arpls => BaselineMode::Off,
                };
                self.app.recompute_processing();
            }
            'm' => {
                self.app.process_cfg.smooth = match self.app.process_cfg.smooth {
                    SmoothLevel::Off => SmoothLevel::Win5,
                    SmoothLevel::Win5 => SmoothLevel::Win9,
                    SmoothLevel::Win9 => SmoothLevel::Win15,
                    SmoothLevel::Win15 => SmoothLevel::Off,
                };
                self.app.recompute_processing();
            }
            'w' => {
                self.app.process_cfg.norm = match self.app.process_cfg.norm {
                    NormMode::Off => NormMode::MinMax,
                    NormMode::MinMax => NormMode::VectorSnv,
                    NormMode::VectorSnv => NormMode::Area,
                    NormMode::Area => NormMode::Off,
                };
                self.app.recompute_processing();
            }
            't' => {
                self.app.process_cfg.deriv = match self.app.process_cfg.deriv {
                    DerivOrder::Raw => DerivOrder::First,
                    DerivOrder::First => DerivOrder::Second,
                    DerivOrder::Second => DerivOrder::Raw,
                };
                self.app.recompute_processing();
            }
            'C' => {
                if self.app.current_kind() == SpectrumKind::Ftir {
                    self.app.process_cfg.atm_co2 = !self.app.process_cfg.atm_co2;
                    self.app.recompute_processing();
                }
            }
            's' => {
                self.app.stacked = !self.app.stacked;
                ctx.request_repaint();
            }
            'p' => {
                self.app.show_peaks = !self.app.show_peaks;
                ctx.request_repaint();
            }
            'n' => self.jump_adjacent_peak(1),
            'N' => self.jump_adjacent_peak(-1),
            'x' => self.app.toggle_pin_at_cursor(),
            'r' | '0' => {
                self.app.reset_zoom();
                self.reset_zoom_pending = true;
                self.app.status_msg = "Reset zoom to full spectrum".into();
            }
            'h' => {
                self.app.move_cursor(-1.0, shift);
                ctx.request_repaint();
            }
            'l' => {
                self.app.move_cursor(1.0, shift);
                ctx.request_repaint();
            }
            'c' => {
                let text = self.app.format_inspector_text();
                ctx.copy_text(text);
                self.app.status_msg = "Copied Inspector readout to clipboard".into();
            }
            'P' => {
                if self.studio.deconv_x_lo.is_empty() {
                    self.studio.deconv_x_lo = format!("{:.2}", self.app.view_x_min);
                    self.studio.deconv_x_hi = format!("{:.2}", self.app.view_x_max);
                }
                self.studio.show_deconv = true;
            }
            'M' => self.studio.show_matcher = true,
            'o' => self.studio.show_math = true,
            'O' => self.studio.show_optics = true,
            'I' => self.studio.show_integration = true,
            'X' => {
                self.studio.calib_target = format!("{:.4}", self.app.cursor_x);
                self.studio.show_calib = true;
            }
            'W' | 'e' => self.studio.show_export = true,
            'D' => self.studio.show_libraries = true,
            '?' => self.show_help = !self.show_help,
            _ => {}
        }
    }

    fn switch_tab_from_key(&mut self, tab: ActiveTab) {
        if self.app.tab != tab {
            self.app.switch_tab(tab);
            self.reset_zoom_pending = true;
        }
    }
}

/// Try common cross-platform system fonts that cover superscripts, subscripts,
/// Greek letters and scientific symbols missing from egui's built-in font.
fn install_unicode_fallback_fonts(ctx: &egui::Context) -> bool {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        // Linux
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Regular.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
        // Windows
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        // macOS
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/Library/Fonts/Arial.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let name = "sys_unicode".to_owned();
            fonts
                .font_data
                .insert(name.clone(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push(name.clone());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push(name);
            ctx.set_fonts(fonts);
            return true;
        }
    }
    false
}

fn normalize_gui_char(c: char, shift: bool) -> char {
    // Linux ISIRI 9147 emits ']' + SHIFT for Shift+O and '[' + SHIFT for
    // Shift+P, so those ASCII punctuation keys must also be normalized.
    if c.is_ascii() && !(shift && matches!(c, '[' | ']')) {
        return c;
    }
    let mods = if shift {
        crossterm::event::KeyModifiers::SHIFT
    } else {
        crossterm::event::KeyModifiers::empty()
    };
    let key = crossterm::event::KeyEvent::new(crossterm::event::KeyCode::Char(c), mods);
    match crate::app::normalize_shortcut_key(key).code {
        crossterm::event::KeyCode::Char(mapped) => mapped,
        _ => c,
    }
}

fn format_x_tick(x: f64, kind: SpectrumKind) -> String {
    let x = if x.abs() < 1e-6 { 0.0 } else { x };
    match kind {
        SpectrumKind::Ftir => format!("{:.0}", x),
        SpectrumKind::Hnmr => format!("{:.2}", x),
        SpectrumKind::Cnmr => format!("{:.1}", x),
        SpectrumKind::UvVis => format!("{:.0}", x),
    }
}

fn format_x_val(x: f64, kind: SpectrumKind) -> String {
    let x = if x.abs() < 1e-6 { 0.0 } else { x };
    match kind {
        SpectrumKind::Ftir => format!("{:.1} cm⁻¹", x),
        SpectrumKind::Hnmr => format!("{:.2} ppm", x),
        SpectrumKind::Cnmr => format!("{:.1} ppm", x),
        SpectrumKind::UvVis => format!("{:.1} nm", x),
    }
}
