use eframe::egui::{
    self, Color32, ComboBox, DragValue, Grid, ProgressBar, RichText, ScrollArea, TextEdit,
};

use crate::data::{SpectrumKind, YUnit};
use crate::deconv::{
    deconvolve_window_with_context, format_deconv_csv, format_deconv_markdown, DeconvConfig,
    PeakShape,
};
use crate::export::{
    run_export, spawn_library_download_stream, ExportDeconv, ExportFormat, ExportPayload,
    ExportPeak, ExportPeakMode, ExportStyle, ExportTrace,
};
use crate::io::{
    detect_installed_packs, save_processed_csv, save_processed_jcamp, uninstall_library_pack,
    LIBRARY_PACKS,
};
use crate::matcher::{match_ftir_library, match_nmr_library, match_uvvis_library, LibraryMatch};
use crate::mixture::{analyze_mixture, format_mixture_markdown};
use crate::processing::{
    absorbance_to_transmittance, atr_critical_angle_deg, atr_penetration_depth_um,
    average_spectra, compute_spectral_math, optimal_subtraction_factor, DerivOrder, NormMode,
    OpticsMode, SpectralOp,
};

use super::{format_x_val, MatchOutcome, SpectraGuiApp};

pub fn show_all(gui: &mut SpectraGuiApp, ctx: &egui::Context) {
    show_deconv(gui, ctx);
    show_matcher(gui, ctx);
    show_integration(gui, ctx);
    show_math(gui, ctx);
    show_optics(gui, ctx);
    show_calib(gui, ctx);
    show_export(gui, ctx);
    show_libraries(gui, ctx);
}

// ============================================================================
// 1. PEAK DECONVOLUTION STUDIO
// ============================================================================

fn show_deconv(gui: &mut SpectraGuiApp, ctx: &egui::Context) {
    if !gui.studio.show_deconv {
        return;
    }
    let mut open = gui.studio.show_deconv;
    egui::Window::new("Peak Deconvolution Studio (LM Curve Fit)")
        .open(&mut open)
        .default_width(680.0)
        .default_height(520.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = true;
            let kind = gui.app.current_kind();

            ui.horizontal_wrapped(|ui| {
                ui.label("Shape:");
                ComboBox::from_id_salt("deconv_shape_cb")
                    .selected_text(gui.studio.deconv_shape.label())
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        for s in [
                            PeakShape::PseudoVoigt,
                            PeakShape::Gaussian,
                            PeakShape::Lorentzian,
                        ] {
                            ui.selectable_value(&mut gui.studio.deconv_shape, s, s.label());
                        }
                    });

                ui.label("Max Peaks:");
                ui.add(
                    DragValue::new(&mut gui.studio.deconv_max_peaks)
                        .range(1..=8)
                        .speed(0.1),
                );

                ui.checkbox(&mut gui.studio.deconv_fit_baseline, "Linear Baseline");
            });

            ui.horizontal_wrapped(|ui| {
                ui.label("X Min:");
                ui.add(TextEdit::singleline(&mut gui.studio.deconv_x_lo).desired_width(88.0));
                ui.label("X Max:");
                ui.add(TextEdit::singleline(&mut gui.studio.deconv_x_hi).desired_width(88.0));
                if ui.button("Use Current Zoom").clicked() {
                    gui.studio.deconv_x_lo = format!("{:.2}", gui.app.view_x_min);
                    gui.studio.deconv_x_hi = format!("{:.2}", gui.app.view_x_max);
                }

                let running = gui.studio.deconv_rx.is_some();
                if ui
                    .add_enabled(!running, egui::Button::new("Run LM Fit"))
                    .clicked()
                {
                    launch_deconv_worker(gui);
                }
                if running {
                    ui.spinner();
                    ui.label(RichText::new("Fitting...").color(gui.amber_color()));
                }
            });

            let lo_parsed = gui.studio.deconv_x_lo.trim().parse::<f64>().ok();
            let hi_parsed = gui.studio.deconv_x_hi.trim().parse::<f64>().ok();
            if let (Some(lo), Some(hi)) = (lo_parsed, hi_parsed) {
                let (full_lo, full_hi) = gui.app.full_bounds();
                let full_span = (full_hi - full_lo).abs().max(1.0);
                if (hi - lo).abs() > 0.40 * full_span {
                    ui.label(
                        RichText::new(format!(
                            "{} Wide window (>40% of spectrum): zoom into a specific multiplet or band cluster for accurate deconvolution.",
                            gui.glyph("⚠", "!")
                        ))
                        .small()
                        .color(gui.amber_color()),
                    );
                }
            }

            if gui.app.process_cfg.norm == NormMode::VectorSnv
                || gui.app.process_cfg.deriv != DerivOrder::Raw
            {
                ui.label(
                    RichText::new(
                        "Note: SNV / Derivative transforms are active. Fit on raw Absorbance/Intensity or MinMax for physical peak areas.",
                    )
                    .small()
                    .color(gui.amber_color()),
                );
            }

            if let Some(fb) = &gui.studio.deconv_feedback {
                ui.label(RichText::new(fb).small().color(gui.muted_color()));
            }

            if let Some(res) = gui.studio.deconv_result.clone() {
                ui.separator();
                let r2_col = if res.r_squared >= 0.98 {
                    gui.accent_color()
                } else if res.r_squared >= 0.90 {
                    gui.amber_color()
                } else {
                    Color32::from_rgb(225, 105, 105)
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("R² = {:.5}", res.r_squared))
                            .strong()
                            .color(r2_col),
                    );
                    ui.label(
                        RichText::new(format!("Adj-R² = {:.5}", res.adj_r_squared))
                            .color(r2_col),
                    );
                    ui.label(
                        RichText::new(format!("RMSE = {:.4}", res.rmse)).color(r2_col),
                    );
                    ui.label(
                        RichText::new(format!("χ²_ν = {:.4}", res.reduced_chi2)).color(r2_col),
                    );
                    ui.label(
                        RichText::new(format!(
                            "iters = {}{}",
                            res.iterations,
                            if res.converged { "" } else { " (max)" }
                        ))
                        .color(r2_col),
                    );
                });

                ui.horizontal_wrapped(|ui| {
                    if let Some(ov) = &mut gui.app.deconv_overlay {
                        ui.checkbox(&mut ov.show_residual, "Residual");
                        ui.checkbox(&mut ov.show_components, "Sub-peaks");
                    }
                    if ui.button("Copy Markdown").clicked() {
                        ctx.copy_text(format_deconv_markdown(&res));
                        gui.app.status_msg = "Copied deconvolution Markdown report".into();
                    }
                    if ui.button("Save CSV").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_title("Save Deconvolution CSV")
                            .add_filter("CSV", &["csv"])
                            .set_file_name("deconv_fit.csv")
                            .save_file()
                        {
                            match std::fs::write(&path, format_deconv_csv(&res)) {
                                Ok(_) => {
                                    gui.studio.deconv_feedback =
                                        Some(format!("Saved {}", path.display()));
                                }
                                Err(e) => {
                                    gui.studio.deconv_feedback = Some(format!("Save error: {}", e));
                                }
                            }
                        }
                    }
                    if ui.button("Clear Overlay").clicked() {
                        gui.app.deconv_overlay = None;
                        gui.studio.deconv_result = None;
                    }
                });

                ui.separator();
                ScrollArea::both()
                    .id_salt("deconv_table_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Grid::new("deconv_peaks_grid")
                            .striped(true)
                            .min_col_width(54.0)
                            .num_columns(8)
                            .show(ui, |ui| {
                                for h in [
                                    "#",
                                    "Center ± SE",
                                    "FWHM ± SE",
                                    "Height",
                                    "Area",
                                    "Area %",
                                    "η",
                                    "Assignment",
                                ] {
                                    ui.label(RichText::new(h).strong());
                                }
                                ui.end_row();

                                for (i, pk) in res.peaks.iter().enumerate() {
                                    ui.label(format!("P{}", i + 1));
                                    ui.label(format!(
                                        "{} ± {:.2}",
                                        format_x_val(pk.center, kind),
                                        pk.err_center
                                    ));
                                    ui.label(format!("{:.2} ± {:.2}", pk.fwhm, pk.err_fwhm));
                                    ui.label(format!("{:.4}", pk.height));
                                    ui.label(format!("{:.3}", pk.area));
                                    ui.label(format!("{:.1}%", pk.area_pct));
                                    ui.label(format!("{:.2}", pk.eta));
                                    ui.label(&pk.label);
                                    ui.end_row();
                                }
                            });
                    });
            }
        });
    gui.studio.show_deconv = open;
}

fn launch_deconv_worker(gui: &mut SpectraGuiApp) {
    let Some(pt) = gui.app.processed.get(gui.app.active_trace).cloned() else {
        gui.studio.deconv_feedback = Some("No active spectrum to deconvolve".into());
        return;
    };
    let Ok(x_lo) = gui.studio.deconv_x_lo.trim().parse::<f64>() else {
        gui.studio.deconv_feedback = Some("Invalid X Min value".into());
        return;
    };
    let Ok(x_hi) = gui.studio.deconv_x_hi.trim().parse::<f64>() else {
        gui.studio.deconv_feedback = Some("Invalid X Max value".into());
        return;
    };

    let kind = gui.app.current_kind();
    let solvent = gui.app.nmr_solvent;
    let context_peaks: Vec<f64> = gui.app.auto_peaks.iter().map(|p| p.x).collect();
    let cfg = DeconvConfig {
        shape: gui.studio.deconv_shape,
        max_peaks: gui.studio.deconv_max_peaks.clamp(1, 8),
        fit_baseline: gui.studio.deconv_fit_baseline,
        manual_centers: Vec::new(),
        max_iter: 150,
    };

    let (tx, rx) = std::sync::mpsc::channel();
    gui.studio.deconv_rx = Some(rx);
    gui.studio.deconv_feedback = Some("Running Levenberg-Marquardt fit...".into());
    std::thread::spawn(move || {
        let res = deconvolve_window_with_context(
            kind,
            &pt.x,
            &pt.y,
            pt.y_unit,
            x_lo.min(x_hi),
            x_lo.max(x_hi),
            &cfg,
            solvent,
            &context_peaks,
        )
        .map_err(|e| e.to_string());
        let _ = tx.send(res);
    });
}

// ============================================================================
// 2. LIBRARY MATCHER & MIXTURE NNLS STUDIO
// ============================================================================

fn show_matcher(gui: &mut SpectraGuiApp, ctx: &egui::Context) {
    if !gui.studio.show_matcher {
        return;
    }
    let mut open = gui.studio.show_matcher;
    egui::Window::new("Library Matcher & Mixture NNLS Studio")
        .open(&mut open)
        .default_width(720.0)
        .default_height(500.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = true;
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut gui.studio.match_mixture_mode, false, "Single HQI");
                ui.selectable_value(
                    &mut gui.studio.match_mixture_mode,
                    true,
                    "Mixture NNLS (1–3)",
                );
                ui.separator();
                ui.selectable_value(&mut gui.studio.match_use_r2, false, "r (Linear)");
                ui.selectable_value(&mut gui.studio.match_use_r2, true, "r² (OMNIC)");
                ui.separator();

                let running = gui.studio.match_rx.is_some();
                if ui
                    .add_enabled(!running, egui::Button::new("Run Search"))
                    .clicked()
                {
                    launch_matcher_worker(gui);
                }

                if ui.button("Copy Report").clicked() {
                    let report = if gui.studio.match_mixture_mode {
                        format_mixture_markdown(
                            &gui.studio.match_mixture_results,
                            gui.app.current_kind(),
                        )
                    } else {
                        format_single_matches_markdown(
                            &gui.studio.match_results,
                            gui.app.current_kind(),
                        )
                    };
                    ctx.copy_text(report);
                    gui.app.status_msg = "Copied library match report to clipboard".into();
                }
            });

            if gui.studio.match_rx.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Searching reference library...").color(gui.amber_color()));
                });
            }

            if let Some(fb) = &gui.studio.match_feedback {
                ui.label(RichText::new(fb).small().color(gui.muted_color()));
            }
            ui.separator();

            let use_r2 = gui.studio.match_use_r2;
            let mixture_mode = gui.studio.match_mixture_mode;
            let mut apply_single: Option<LibraryMatch> = None;
            let mut apply_mix: Option<crate::mixture::MixtureMatch> = None;

            ScrollArea::vertical()
                .id_salt("matcher_results_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if mixture_mode {
                        if gui.studio.match_mixture_results.is_empty() {
                            ui.label(
                                RichText::new("Click Run Search to decompose the active spectrum into 1–3 library components.")
                                    .color(gui.muted_color()),
                            );
                        } else {
                            Grid::new("mixture_grid")
                                .striped(true)
                                .num_columns(6)
                                .show(ui, |ui| {
                                    for h in ["#", "HQI", "ΔHQI", "r_abs / r_der", "Components", "Action"] {
                                        ui.label(RichText::new(h).strong());
                                    }
                                    ui.end_row();
                                    for (i, m) in gui.studio.match_mixture_results.iter().enumerate() {
                                        let score = if use_r2 {
                                            m.composite_r2_pct
                                        } else {
                                            m.composite_hqi_pct
                                        };
                                        let comps = m
                                            .components
                                            .iter()
                                            .map(|c| format!("{:.1}% {}", c.weight_pct, c.short))
                                            .collect::<Vec<_>>()
                                            .join(" + ");
                                        ui.label(format!("{}", i + 1));
                                        ui.add(
                                            ProgressBar::new((score / 100.0).clamp(0.0, 1.0) as f32)
                                                .desired_width(110.0)
                                                .text(format!("{:.1}%", score)),
                                        );
                                        ui.label(format!("{:+.1}%", m.improvement_pct));
                                        ui.label(format!("{:.3} / {:.3}", m.r_abs, m.r_deriv));
                                        ui.label(comps);
                                        if ui.button("Overlay").clicked() {
                                            apply_mix = Some(m.clone());
                                        }
                                        ui.end_row();
                                    }
                                });
                        }
                    } else if gui.studio.match_results.is_empty() {
                        ui.label(
                            RichText::new("Click Run Search to rank built-in and downloaded library references by HQI.")
                                .color(gui.muted_color()),
                        );
                    } else {
                        Grid::new("single_match_grid")
                            .striped(true)
                            .num_columns(6)
                            .show(ui, |ui| {
                                for h in ["#", "HQI", "r_abs / r_der", "Reference", "Source", "Action"] {
                                    ui.label(RichText::new(h).strong());
                                }
                                ui.end_row();
                                for (i, m) in gui.studio.match_results.iter().enumerate() {
                                    let score = if use_r2 { m.hqi_r2_pct } else { m.hqi_pct };
                                    ui.label(format!("{}", i + 1));
                                    ui.add(
                                        ProgressBar::new((score / 100.0).clamp(0.0, 1.0) as f32)
                                            .desired_width(110.0)
                                            .text(format!("{:.1}%", score)),
                                    );
                                    ui.label(format!("{:.3} / {:.3}", m.r_abs, m.r_deriv));
                                    ui.label(&m.name);
                                    ui.label(RichText::new(&m.source).small().color(gui.muted_color()));
                                    if ui.button("Overlay").clicked() {
                                        apply_single = Some(m.clone());
                                    }
                                    ui.end_row();
                                }
                            });
                    }
                });

            if let Some(m) = apply_single {
                gui.app.apply_library_match(&m);
                gui.reset_zoom_pending = true;
            }
            if let Some(m) = apply_mix {
                gui.app.overlay_mixture_match(&m);
                gui.reset_zoom_pending = true;
            }
        });
    gui.studio.show_matcher = open;
}

fn launch_matcher_worker(gui: &mut SpectraGuiApp) {
    let Some(spec) = gui.app.traces.get(gui.app.active_trace).cloned() else {
        gui.studio.match_feedback = Some("No active spectrum to search".into());
        return;
    };
    let cfg = gui.app.process_cfg;
    let solvent = gui.app.nmr_solvent;
    let mixture_mode = gui.studio.match_mixture_mode;
    let (tx, rx) = std::sync::mpsc::channel();
    gui.studio.match_rx = Some(rx);
    gui.studio.match_feedback = Some("Searching reference library...".into());

    std::thread::spawn(move || {
        let out = if mixture_mode {
            MatchOutcome::Mixture(analyze_mixture(&spec, cfg, solvent, 3))
        } else {
            let res = match spec.kind {
                SpectrumKind::Ftir => match_ftir_library(&spec, cfg),
                SpectrumKind::UvVis => match_uvvis_library(&spec, cfg),
                SpectrumKind::Hnmr | SpectrumKind::Cnmr => match_nmr_library(&spec, cfg, solvent),
            };
            MatchOutcome::Single(res)
        };
        let _ = tx.send(out);
    });
}

fn format_single_matches_markdown(results: &[LibraryMatch], kind: SpectrumKind) -> String {
    let mut out = format!("# SPECTRA Library Match Report — {}\n\n", kind.display_name());
    out.push_str("| Rank | HQI (r) | HQI (r²) | r_abs | r_deriv | Reference | Source |\n");
    out.push_str("|-----:|--------:|---------:|------:|--------:|:----------|:-------|\n");
    for (i, m) in results.iter().enumerate() {
        out.push_str(&format!(
            "| {} | {:.2}% | {:.2}% | {:.4} | {:.4} | {} | {} |\n",
            i + 1,
            m.hqi_pct,
            m.hqi_r2_pct,
            m.r_abs,
            m.r_deriv,
            m.name,
            m.source
        ));
    }
    out
}

// ============================================================================
// 3. QUANTITATIVE INTEGRATION STUDIO
// ============================================================================

fn show_integration(gui: &mut SpectraGuiApp, ctx: &egui::Context) {
    if !gui.studio.show_integration {
        return;
    }
    let mut open = gui.studio.show_integration;
    egui::Window::new("Quantitative Integration Studio")
        .open(&mut open)
        .default_width(720.0)
        .default_height(430.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = true;
            let kind = gui.app.current_kind();

            ui.horizontal_wrapped(|ui| {
                if ui.button("Auto-All Peaks").clicked() {
                    let n = gui.app.auto_integrate_detected_peaks();
                    gui.app.status_msg = format!("Auto-integrated {} peak region(s)", n);
                }
                if ui.button("+ Zoom Window").clicked() {
                    if gui
                        .app
                        .add_integration_region(gui.app.view_x_min, gui.app.view_x_max)
                        .is_some()
                    {
                        gui.app.status_msg = "Added zoom window integration region".into();
                    }
                }
                if ui.button("+ At Cursor").clicked() {
                    let hw = match kind {
                        SpectrumKind::Ftir => 22.0,
                        SpectrumKind::Hnmr => 0.12,
                        SpectrumKind::Cnmr => 1.5,
                        SpectrumKind::UvVis => 18.0,
                    };
                    let cx = gui.app.cursor_x;
                    if gui.app.add_integration_region(cx - hw, cx + hw).is_some() {
                        gui.app.status_msg = format!(
                            "Added integration region around {}",
                            format_x_val(cx, kind)
                        );
                    }
                }
                if ui.button("Clear All").clicked() {
                    gui.app.clear_integrations();
                }
                if ui.button("Copy Table").clicked() {
                    ctx.copy_text(gui.app.integration_table_text());
                    gui.app.status_msg = "Copied integration table to clipboard".into();
                }
                if ui.button("Push to Polymer Lab").clicked() {
                    if let Some(msg) = gui.app.push_integrations_to_polymer_lab() {
                        gui.app.status_msg = msg;
                    } else {
                        gui.app.status_msg =
                            "Add at least 2 integration regions on an FTIR or ¹H NMR trace".into();
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.label("Ref Value:");
                ui.add(
                    DragValue::new(&mut gui.app.integration_ref_val)
                        .range(0.1..=10000.0)
                        .speed(0.5),
                );
                ui.label(
                    RichText::new("(Click Ref radio in table to normalize all integrals to this value)")
                        .small()
                        .color(gui.muted_color()),
                );
            });
            ui.separator();

            let total_area: f64 = gui
                .app
                .integration_regions
                .iter()
                .map(|r| r.area.max(0.0))
                .sum();
            let mut delete_idx: Option<usize> = None;

            if gui.app.integration_regions.is_empty() {
                ui.label(
                    RichText::new("No integration regions yet. Click Auto-All Peaks or + At Cursor.")
                        .color(gui.muted_color()),
                );
            } else {
                ScrollArea::both()
                    .id_salt("int_studio_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Grid::new("int_studio_grid")
                            .striped(true)
                            .num_columns(9)
                            .show(ui, |ui| {
                                for h in [
                                    "#",
                                    "Range",
                                    "Center",
                                    "Abs Area",
                                    "Area %",
                                    "Rel Int",
                                    "Ref",
                                    "Assignment",
                                    "",
                                ] {
                                    ui.label(RichText::new(h).strong());
                                }
                                ui.end_row();

                                for i in 0..gui.app.integration_regions.len() {
                                    let rel = gui.app.integration_relative(i);
                                    let r = &gui.app.integration_regions[i];
                                    let pct = if total_area > 1e-12 {
                                        r.area.max(0.0) / total_area * 100.0
                                    } else {
                                        0.0
                                    };
                                    let center = 0.5 * (r.x_lo + r.x_hi);
                                    ui.label(format!("{}", i + 1));
                                    ui.label(format!("{:.2} – {:.2}", r.x_lo, r.x_hi));
                                    ui.label(format_x_val(center, kind));
                                    ui.label(format!("{:.4}", r.area));
                                    ui.label(format!("{:.1}%", pct));
                                    ui.label(
                                        rel.map(|v| format!("{:.2}", v))
                                            .unwrap_or_else(|| "—".into()),
                                    );
                                    let is_ref = i == gui.app.integration_ref_idx;
                                    if ui.radio(is_ref, "").clicked() {
                                        gui.app.integration_ref_idx = i;
                                    }
                                    ui.label(&r.label);
                                    if ui.small_button("Del").clicked() {
                                        delete_idx = Some(i);
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }

            if let Some(i) = delete_idx {
                gui.app.integration_regions.remove(i);
                if gui.app.integration_ref_idx >= gui.app.integration_regions.len() {
                    gui.app.integration_ref_idx = 0;
                }
            }
        });
    gui.studio.show_integration = open;
}

// ============================================================================
// 4. INTERACTIVE SPECTRAL MATH STUDIO
// ============================================================================

fn show_math(gui: &mut SpectraGuiApp, ctx: &egui::Context) {
    if !gui.studio.show_math {
        return;
    }
    let mut open = gui.studio.show_math;
    egui::Window::new("Interactive Spectral Math")
        .open(&mut open)
        .default_width(470.0)
        .resizable(true)
        .show(ctx, |ui| {
            let n = gui.app.traces.len();
            if n == 0 {
                ui.label("No traces loaded.");
                return;
            }
            if gui.studio.math_trace_a >= n {
                gui.studio.math_trace_a = 0;
            }
            if gui.studio.math_trace_b >= n {
                gui.studio.math_trace_b = (n - 1).min(1);
            }

            Grid::new("math_form_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Operation:");
                    ComboBox::from_id_salt("math_op_cb")
                        .selected_text(gui.studio.math_op.label())
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for op in [
                                SpectralOp::Subtract,
                                SpectralOp::Add,
                                SpectralOp::Ratio,
                                SpectralOp::Average,
                            ] {
                                ui.selectable_value(&mut gui.studio.math_op, op, op.label());
                            }
                        });
                    ui.end_row();

                    ui.label("Trace A:");
                    let name_a = gui.app.traces[gui.studio.math_trace_a].name.clone();
                    ComboBox::from_id_salt("math_a_cb")
                        .selected_text(format!("#{} {}", gui.studio.math_trace_a + 1, name_a))
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for (i, t) in gui.app.traces.iter().enumerate() {
                                ui.selectable_value(
                                    &mut gui.studio.math_trace_a,
                                    i,
                                    format!("#{} {}", i + 1, t.name),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("Trace B:");
                    let name_b = gui.app.traces[gui.studio.math_trace_b].name.clone();
                    ComboBox::from_id_salt("math_b_cb")
                        .selected_text(format!("#{} {}", gui.studio.math_trace_b + 1, name_b))
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for (i, t) in gui.app.traces.iter().enumerate() {
                                ui.selectable_value(
                                    &mut gui.studio.math_trace_b,
                                    i,
                                    format!("#{} {}", i + 1, t.name),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("Scale Factor k:");
                    ui.horizontal(|ui| {
                        ui.add(
                            DragValue::new(&mut gui.studio.math_k)
                                .range(0.0..=20.0)
                                .speed(0.01),
                        );
                        if ui.button("Auto Optimal k*").clicked() {
                            let a = &gui.app.traces[gui.studio.math_trace_a];
                            let b = &gui.app.traces[gui.studio.math_trace_b];
                            if let Some(k_star) = optimal_subtraction_factor(
                                a,
                                b,
                                gui.app.view_x_min,
                                gui.app.view_x_max,
                            ) {
                                gui.studio.math_k = k_star;
                                gui.studio.math_feedback =
                                    Some(format!("Optimal k* = {:.4}", k_star));
                            } else {
                                gui.studio.math_feedback =
                                    Some("Need 2 compatible overlapping traces for k*".into());
                            }
                        }
                    });
                    ui.end_row();
                });

            ui.add_space(6.0);
            if ui.button("Add Result Trace").clicked() {
                let res = if gui.studio.math_op == SpectralOp::Average {
                    let visible: Vec<&crate::data::Spectrum> =
                        gui.app.traces.iter().filter(|t| t.visible).collect();
                    average_spectra(&visible)
                } else {
                    let a = &gui.app.traces[gui.studio.math_trace_a];
                    let b = &gui.app.traces[gui.studio.math_trace_b];
                    compute_spectral_math(a, b, gui.studio.math_op, gui.studio.math_k)
                };
                if let Some(spec) = res {
                    let name = spec.name.clone();
                    gui.app.traces.push(spec);
                    gui.app.active_trace = gui.app.traces.len() - 1;
                    gui.app.recompute_processing();
                    gui.studio.math_feedback = Some(format!("Added trace: {}", name));
                    gui.app.status_msg = format!("Spectral Math: added {}", name);
                } else {
                    gui.studio.math_feedback =
                        Some("Traces must have the same modality and overlapping X range".into());
                }
            }

            if let Some(fb) = &gui.studio.math_feedback {
                ui.add_space(4.0);
                ui.label(RichText::new(fb).small().color(gui.accent_color()));
            }
        });
    gui.studio.show_math = open;
}

// ============================================================================
// 5. ATR / OPTICS & BASELINE PHYSICS STUDIO
// ============================================================================

fn show_optics(gui: &mut SpectraGuiApp, ctx: &egui::Context) {
    if !gui.studio.show_optics {
        return;
    }
    let mut open = gui.studio.show_optics;
    egui::Window::new("ATR / Optics & Baseline Physics")
        .open(&mut open)
        .default_width(470.0)
        .resizable(true)
        .show(ctx, |ui| {
            let mut changed = false;

            ui.horizontal(|ui| {
                ui.label("Crystal / Optics:");
                let cur = gui.app.process_cfg.optics;
                ComboBox::from_id_salt("optics_studio_cb")
                    .selected_text(cur.label())
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for m in [
                            OpticsMode::Off,
                            OpticsMode::AtrDiamond,
                            OpticsMode::AtrZnSe,
                            OpticsMode::AtrGe,
                            OpticsMode::AtrSi,
                            OpticsMode::KubelkaMunk,
                        ] {
                            if ui
                                .selectable_value(&mut gui.app.process_cfg.optics, m, m.label())
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });

            ui.add_space(4.0);
            let mut n2 = gui.app.process_cfg.atr_n_sample();
            ui.horizontal_wrapped(|ui| {
                ui.label("Sample n₂:");
                if ui
                    .add(DragValue::new(&mut n2).range(1.10..=2.50).speed(0.005))
                    .changed()
                {
                    gui.app.process_cfg.atr_n_sample_milli = (n2 * 1000.0).round() as u16;
                    changed = true;
                }
                for (lbl, val) in [
                    ("PTFE 1.35", 1350u16),
                    ("PVDF 1.42", 1420),
                    ("PE/PMMA 1.50", 1500),
                    ("PS/PET 1.59", 1590),
                    ("H2O 1.33", 1330),
                ] {
                    if ui.small_button(lbl).clicked() {
                        gui.app.process_cfg.atr_n_sample_milli = val;
                        changed = true;
                    }
                }
            });

            let mut theta = gui.app.process_cfg.atr_angle_deg();
            ui.horizontal_wrapped(|ui| {
                ui.label("Incidence θ (°):");
                if ui
                    .add(DragValue::new(&mut theta).range(20.0..=80.0).speed(0.5))
                    .changed()
                {
                    gui.app.process_cfg.atr_angle_deci_deg = (theta * 10.0).round() as u16;
                    changed = true;
                }
                for (lbl, val) in [("45°", 450u16), ("60°", 600), ("30°", 300)] {
                    if ui.small_button(lbl).clicked() {
                        gui.app.process_cfg.atr_angle_deci_deg = val;
                        changed = true;
                    }
                }
            });

            ui.separator();
            let n2 = gui.app.process_cfg.atr_n_sample();
            let theta = gui.app.process_cfg.atr_angle_deg();
            if let Some(n1) = gui.app.process_cfg.optics.atr_n1() {
                let crit = atr_critical_angle_deg(n1, n2);
                let dp = atr_penetration_depth_um(1000.0, n1, n2, theta);
                ui.label(format!(
                    "Crystal n₁ = {:.3}  ·  Sample n₂ = {:.3}  ·  θ = {:.1}°",
                    n1, n2, theta
                ));
                if let Some(tc) = crit {
                    ui.label(format!("Critical angle θ_c = {:.2}°", tc));
                    if theta <= tc {
                        ui.label(
                            RichText::new(format!(
                                "{} θ <= θ_c: Total Internal Reflection lost — ATR dispersion distortion!",
                                gui.glyph("⚠", "!")
                            ))
                            .color(Color32::from_rgb(225, 105, 105)),
                        );
                    }
                }
                if let Some(dp_um) = dp {
                    ui.label(
                        RichText::new(format!(
                            "Penetration depth d_p @ 1000 cm⁻¹ = {:.2} µm",
                            dp_um
                        ))
                        .color(gui.accent_color()),
                    );
                }
            } else {
                ui.label(
                    RichText::new("Select an ATR crystal (Diamond, ZnSe, Ge, Si) for live θ_c & d_p physics.")
                        .small()
                        .color(gui.muted_color()),
                );
            }

            ui.separator();
            if ui
                .checkbox(
                    &mut gui.app.process_cfg.clamp_non_negative,
                    "Baseline Zero-Clamp (clip negative residuals >= 0)",
                )
                .changed()
            {
                changed = true;
            }

            if changed {
                gui.app.recompute_processing();
            }
        });
    gui.studio.show_optics = open;
}

// ============================================================================
// 6. X-AXIS CALIBRATION STUDIO
// ============================================================================

fn show_calib(gui: &mut SpectraGuiApp, ctx: &egui::Context) {
    if !gui.studio.show_calib {
        return;
    }
    let mut open = gui.studio.show_calib;
    egui::Window::new("X-Axis Calibration Studio")
        .open(&mut open)
        .default_width(440.0)
        .resizable(true)
        .show(ctx, |ui| {
            let kind = gui.app.current_kind();
            let observed = gui.app.cursor_x;
            ui.label(format!(
                "Observed Cursor X: {}",
                format_x_val(observed, kind)
            ));

            ui.horizontal(|ui| {
                ui.label("Target True X:");
                ui.add(TextEdit::singleline(&mut gui.studio.calib_target).desired_width(120.0));
                if let Ok(target) = gui.studio.calib_target.trim().parse::<f64>() {
                    let delta = target - observed;
                    ui.label(
                        RichText::new(format!("ΔX = {:+.4} {}", delta, kind.x_unit()))
                            .color(gui.accent_color()),
                    );
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Standards:").small().color(gui.muted_color()));
                if ui.small_button("TMS 0.00").clicked() {
                    gui.studio.calib_target = "0.00".into();
                }
                let solv_shift = match kind {
                    SpectrumKind::Cnmr => gui.app.nmr_solvent.residual_c().first().copied(),
                    _ => gui.app.nmr_solvent.residual_h().first().copied(),
                };
                if let Some(s) = solv_shift {
                    if ui
                        .small_button(format!("{} {:.2}", gui.app.nmr_solvent.label(), s))
                        .clicked()
                    {
                        gui.studio.calib_target = format!("{:.4}", s);
                    }
                }
                if ui
                    .small_button(format!("H2O {:.2}", gui.app.nmr_solvent.water_h()))
                    .clicked()
                {
                    gui.studio.calib_target = format!("{:.4}", gui.app.nmr_solvent.water_h());
                }
                if ui.small_button("PS 1601.4").clicked() {
                    gui.studio.calib_target = "1601.4".into();
                }
                if ui.small_button("Ho 361.5").clicked() {
                    gui.studio.calib_target = "361.5".into();
                }
            });

            ui.add_space(6.0);
            if ui.button("Apply Calibration").clicked() {
                if let Ok(target) = gui.studio.calib_target.trim().parse::<f64>() {
                    let msg = gui.app.apply_calibration_target(observed, target);
                    gui.studio.calib_feedback = Some(msg.clone());
                    gui.app.status_msg = msg;
                    gui.reset_zoom_pending = true;
                } else {
                    gui.studio.calib_feedback = Some("Enter a valid numeric target X".into());
                }
            }

            if let Some(fb) = &gui.studio.calib_feedback {
                ui.label(RichText::new(fb).small().color(gui.accent_color()));
            }
        });
    gui.studio.show_calib = open;
}

// ============================================================================
// 7. SAVE & PUBLICATION EXPORT STUDIO
// ============================================================================

fn show_export(gui: &mut SpectraGuiApp, ctx: &egui::Context) {
    if !gui.studio.show_export {
        return;
    }
    let mut open = gui.studio.show_export;
    egui::Window::new("Save & Publication Export Studio")
        .open(&mut open)
        .default_width(520.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.heading("A. Save Processed Data & Analytical Report");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Save CSV...").clicked() {
                    if let (Some(spec), Some(pt)) = (
                        gui.app.traces.get(gui.app.active_trace),
                        gui.app.processed.get(gui.app.active_trace),
                    ) {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_title("Save Processed CSV")
                            .add_filter("CSV", &["csv"])
                            .set_file_name("processed_spectrum.csv")
                            .save_file()
                        {
                            let note = format!(
                                "Baseline={} Smooth={} Norm={}",
                                gui.app.process_cfg.baseline.label(),
                                gui.app.process_cfg.smooth.label(),
                                gui.app.process_cfg.norm.label()
                            );
                            match save_processed_csv(&path, spec, &pt.x, &pt.y, pt.y_unit, &note) {
                                Ok(_) => {
                                    gui.studio.export_feedback =
                                        Some(format!("Saved CSV: {}", path.display()));
                                }
                                Err(e) => {
                                    gui.studio.export_feedback = Some(format!("CSV error: {}", e));
                                }
                            }
                        }
                    }
                }

                if ui.button("Save JCAMP-DX...").clicked() {
                    if let (Some(spec), Some(pt)) = (
                        gui.app.traces.get(gui.app.active_trace),
                        gui.app.processed.get(gui.app.active_trace),
                    ) {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_title("Save Processed JCAMP-DX")
                            .add_filter("JCAMP-DX", &["jdx", "dx"])
                            .set_file_name("processed_spectrum.jdx")
                            .save_file()
                        {
                            match save_processed_jcamp(
                                &path,
                                &spec.name,
                                spec.kind,
                                &pt.x,
                                &pt.y,
                                pt.y_unit,
                            ) {
                                Ok(_) => {
                                    gui.studio.export_feedback =
                                        Some(format!("Saved JCAMP-DX: {}", path.display()));
                                }
                                Err(e) => {
                                    gui.studio.export_feedback = Some(format!("JDX error: {}", e));
                                }
                            }
                        }
                    }
                }

                if ui.button("Save Markdown Report...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Save Analytical Report")
                        .add_filter("Markdown", &["md"])
                        .set_file_name("spectra_report.md")
                        .save_file()
                    {
                        let md = gui.app.build_analytical_report_markdown();
                        match std::fs::write(&path, md) {
                            Ok(_) => {
                                gui.studio.export_feedback =
                                    Some(format!("Saved Report: {}", path.display()));
                            }
                            Err(e) => {
                                gui.studio.export_feedback = Some(format!("Report error: {}", e));
                            }
                        }
                    }
                }

                if ui.button("Copy Markdown Report").clicked() {
                    ctx.copy_text(gui.app.build_analytical_report_markdown());
                    gui.app.status_msg = "Copied analytical Markdown report to clipboard".into();
                }
            });

            ui.separator();
            ui.heading("B. Publication Figure Export (600 DPI)");
            Grid::new("export_fig_grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Format:");
                    ComboBox::from_id_salt("exp_fmt_cb")
                        .selected_text(gui.studio.export_format.label())
                        .width(210.0)
                        .show_ui(ui, |ui| {
                            for f in [ExportFormat::Svg, ExportFormat::Png, ExportFormat::Pdf] {
                                ui.selectable_value(&mut gui.studio.export_format, f, f.label());
                            }
                        });
                    ui.end_row();

                    ui.label("Journal Style:");
                    ComboBox::from_id_salt("exp_style_cb")
                        .selected_text(gui.studio.export_style.label())
                        .width(210.0)
                        .show_ui(ui, |ui| {
                            for s in [ExportStyle::Acs, ExportStyle::Rsc, ExportStyle::Everforest] {
                                ui.selectable_value(&mut gui.studio.export_style, s, s.label());
                            }
                        });
                    ui.end_row();

                    ui.label("Peak Labels:");
                    ComboBox::from_id_salt("exp_peaks_cb")
                        .selected_text(gui.studio.export_peaks.label())
                        .width(210.0)
                        .show_ui(ui, |ui| {
                            for p in [
                                ExportPeakMode::PinnedAndAuto,
                                ExportPeakMode::PinnedOnly,
                                ExportPeakMode::None,
                            ] {
                                ui.selectable_value(&mut gui.studio.export_peaks, p, p.label());
                            }
                        });
                    ui.end_row();

                    ui.label("Title:");
                    ui.add(
                        TextEdit::singleline(&mut gui.studio.export_title)
                            .hint_text("Optional figure title")
                            .desired_width(210.0),
                    );
                    ui.end_row();
                });

            ui.horizontal(|ui| {
                ui.checkbox(&mut gui.studio.export_stacked, "Stacked traces");
                ui.checkbox(&mut gui.studio.export_zoom, "Use current zoom window");
            });

            ui.add_space(6.0);
            if ui.button("Export Figure...").clicked() {
                let ext = gui.studio.export_format.ext();
                if let Some(mut path) = rfd::FileDialog::new()
                    .set_title("Export Publication Figure")
                    .add_filter(gui.studio.export_format.label(), &[ext])
                    .set_file_name(format!("spectra_figure.{}", ext))
                    .save_file()
                {
                    path.set_extension(ext);
                    if let Some(payload) = build_gui_export_payload(gui) {
                        match run_export(&payload, &path) {
                            Ok(saved) => {
                                gui.studio.export_feedback =
                                    Some(format!("Exported figure: {}", saved.display()));
                                gui.app.status_msg = format!("Exported {}", saved.display());
                            }
                            Err(e) => {
                                gui.studio.export_feedback = Some(format!("Export failed: {}", e));
                            }
                        }
                    } else {
                        gui.studio.export_feedback = Some("No visible traces to export".into());
                    }
                }
            }

            if let Some(fb) = &gui.studio.export_feedback {
                ui.add_space(4.0);
                ui.label(RichText::new(fb).small().color(gui.accent_color()));
            }
        });
    gui.studio.show_export = open;
}

fn build_gui_export_payload(gui: &SpectraGuiApp) -> Option<ExportPayload> {
    let mut traces_out = Vec::new();
    let mut y_unit = YUnit::Transmittance;
    let mut exported_active = 0usize;

    for (idx, spec) in gui.app.traces.iter().enumerate() {
        if !spec.visible {
            continue;
        }
        if let Some(pt) = gui.app.processed.get(idx) {
            if traces_out.is_empty() {
                y_unit = pt.y_unit;
            }
            if idx == gui.app.active_trace {
                exported_active = traces_out.len();
            }
            traces_out.push(ExportTrace {
                name: spec.name.clone(),
                x: pt.x.clone(),
                y: pt.y.clone(),
            });
        }
    }
    if traces_out.is_empty() {
        return None;
    }

    let bounds = if gui.studio.export_zoom {
        [gui.app.view_x_min, gui.app.view_x_max]
    } else {
        let (lo, hi) = gui.app.full_bounds();
        [lo, hi]
    };

    let mut peaks_out: Vec<ExportPeak> = Vec::new();
    let peak_min_dx = if gui.app.current_kind() == SpectrumKind::UvVis {
        10.0
    } else {
        15.0
    };
    match gui.studio.export_peaks {
        ExportPeakMode::None => {}
        ExportPeakMode::PinnedOnly => {
            for p in &gui.app.pinned_peaks {
                peaks_out.push(ExportPeak {
                    x: p.x,
                    y: p.y,
                    label: p.label.clone(),
                    pinned: true,
                });
            }
        }
        ExportPeakMode::PinnedAndAuto => {
            for p in &gui.app.pinned_peaks {
                peaks_out.push(ExportPeak {
                    x: p.x,
                    y: p.y,
                    label: p.label.clone(),
                    pinned: true,
                });
            }
            for p in gui.app.auto_peaks.iter().take(8) {
                if peaks_out.iter().all(|q| (q.x - p.x).abs() > peak_min_dx) {
                    peaks_out.push(ExportPeak {
                        x: p.x,
                        y: p.y,
                        label: p.label.clone(),
                        pinned: false,
                    });
                }
            }
        }
    }

    let deconv = gui
        .app
        .deconv_overlay
        .as_ref()
        .filter(|ov| {
            ov.trace_idx == gui.app.active_trace
                && gui
                    .app
                    .traces
                    .get(ov.trace_idx)
                    .map(|t| t.visible)
                    .unwrap_or(false)
        })
        .map(|ov| {
            let to_export_y = |v: f64| {
                if y_unit == YUnit::Transmittance {
                    absorbance_to_transmittance(v)
                } else {
                    v
                }
            };
            ExportDeconv {
                x: ov.result.x.clone(),
                y_fit: ov.result.y_fit.iter().copied().map(to_export_y).collect(),
                components: ov
                    .result
                    .components
                    .iter()
                    .map(|c| c.iter().copied().map(to_export_y).collect())
                    .collect(),
            }
        });

    Some(ExportPayload {
        mode: gui.app.current_kind().as_str().to_string(),
        y_unit: y_unit.as_str().to_string(),
        style: gui.studio.export_style.as_str().to_string(),
        stacked: gui.studio.export_stacked,
        dpi: 600,
        title: gui.studio.export_title.clone(),
        x_bounds: bounds,
        active_trace: exported_active.min(traces_out.len().saturating_sub(1)),
        traces: traces_out,
        peaks: peaks_out,
        deconv,
    })
}

// ============================================================================
// 8. REFERENCE LIBRARY MANAGER STUDIO
// ============================================================================

fn show_libraries(gui: &mut SpectraGuiApp, ctx: &egui::Context) {
    if !gui.studio.show_libraries {
        return;
    }
    if !gui.studio.lib_status_loaded {
        gui.studio.lib_statuses = detect_installed_packs();
        gui.studio.lib_status_loaded = true;
    }
    let downloading_now = gui.app.download_rx.is_some();
    if gui.studio.lib_download_active && !downloading_now {
        gui.studio.lib_statuses = detect_installed_packs();
        gui.studio.lib_feedback = Some(gui.app.status_msg.clone());
    }
    gui.studio.lib_download_active = downloading_now;

    let mut open = gui.studio.show_libraries;
    let mut refresh_needed = false;

    egui::Window::new("Reference Library Manager")
        .open(&mut open)
        .default_width(760.0)
        .default_height(460.0)
        .resizable(true)
        .show(ctx, |ui| {
            let total_files: usize = gui.studio.lib_statuses.iter().map(|s| s.count).sum();
            let total_bytes: u64 = gui.studio.lib_statuses.iter().map(|s| s.bytes).sum();
            let installed_packs = gui
                .studio
                .lib_statuses
                .iter()
                .filter(|s| s.count > 0)
                .count();

            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Installed: {} spectra ({:.1} MB) across {}/{} packs",
                        total_files,
                        total_bytes as f64 / (1024.0 * 1024.0),
                        installed_packs,
                        LIBRARY_PACKS.len()
                    ))
                    .strong(),
                );
                if ui.button("Refresh").clicked() {
                    refresh_needed = true;
                }
            });

            ui.horizontal_wrapped(|ui| {
                if ui.button("Select Missing").clicked() {
                    for (i, st) in gui.studio.lib_statuses.iter().enumerate() {
                        if let Some(chk) = gui.studio.lib_checks.get_mut(i) {
                            *chk = st.count == 0;
                        }
                    }
                }
                let busy = gui.app.download_rx.is_some();
                if ui
                    .add_enabled(!busy, egui::Button::new("Download Checked"))
                    .clicked()
                {
                    let ids: Vec<String> = LIBRARY_PACKS
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| gui.studio.lib_checks.get(*i).copied().unwrap_or(false))
                        .map(|(_, p)| p.id.to_string())
                        .collect();
                    if ids.is_empty() {
                        gui.studio.lib_feedback = Some("Check at least one pack to download".into());
                    } else {
                        gui.app.download_rx = Some(spawn_library_download_stream(ids));
                        gui.studio.lib_feedback = Some("Starting library download...".into());
                    }
                }
            });

            if let Some(prog) = &gui.app.download_progress {
                ui.add_space(4.0);
                ui.add(
                    ProgressBar::new((prog.pct / 100.0).clamp(0.0, 1.0) as f32).text(format!(
                        "[{}/{}] {} — {:.1}%",
                        prog.pack_idx, prog.total_packs, prog.pack_id, prog.pct
                    )),
                );
                ui.label(RichText::new(&prog.detail).small().color(gui.muted_color()));
            }

            if let Some(fb) = &gui.studio.lib_feedback {
                let is_err = fb.contains("failed") || fb.contains("Error") || fb.contains("error");
                let color = if is_err {
                    Color32::from_rgb(240, 100, 100)
                } else {
                    gui.accent_color()
                };
                ui.label(RichText::new(fb).small().color(color));
            }
            ui.separator();

            ScrollArea::both()
                .id_salt("lib_mgr_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Grid::new("lib_mgr_grid")
                        .striped(true)
                        .num_columns(8)
                        .show(ui, |ui| {
                            for h in [
                                "Pick",
                                "Pack",
                                "Modality",
                                "Status",
                                "Spectra",
                                "Size",
                                "Institution",
                                "Action",
                            ] {
                                ui.label(RichText::new(h).strong());
                            }
                            ui.end_row();

                            for (i, pack) in LIBRARY_PACKS.iter().enumerate() {
                                let status = gui
                                    .studio
                                    .lib_statuses
                                    .get(i)
                                    .cloned()
                                    .unwrap_or_default();
                                if let Some(chk) = gui.studio.lib_checks.get_mut(i) {
                                    ui.checkbox(chk, "");
                                } else {
                                    ui.label("");
                                }
                                ui.label(pack.name);
                                ui.label(pack.modality);
                                if status.count > 0 {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} {} files",
                                            gui.glyph("✓", "OK"),
                                            status.count
                                        ))
                                        .color(gui.accent_color()),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new("Not installed").color(gui.muted_color()),
                                    );
                                }
                                ui.label(pack.spectra_est);
                                ui.label(pack.size_est);
                                ui.label(pack.institution);
                                if status.count > 0 {
                                    if ui.small_button("Uninstall").clicked() {
                                        match uninstall_library_pack(pack.id) {
                                            Ok(n) => {
                                                gui.studio.lib_feedback = Some(format!(
                                                    "Removed {} file(s) from {}",
                                                    n, pack.name
                                                ));
                                                refresh_needed = true;
                                            }
                                            Err(e) => {
                                                gui.studio.lib_feedback =
                                                    Some(format!("Uninstall error: {}", e));
                                            }
                                        }
                                    }
                                } else {
                                    ui.label("—");
                                }
                                ui.end_row();
                            }
                        });
                });
        });

    if refresh_needed {
        gui.studio.lib_statuses = detect_installed_packs();
    }
    gui.studio.show_libraries = open;
}
