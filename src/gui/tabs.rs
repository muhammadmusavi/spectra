use eframe::egui::{Color32, ComboBox, Grid, ProgressBar, RichText, ScrollArea, TextEdit, Ui};

use crate::app::{PolymerSubTab, MONOMER_PRESETS};
use crate::data::{SolventId, SOLVENT_IMPURITIES};

use super::SpectraGuiApp;

const CORAL: Color32 = Color32::from_rgb(225, 105, 105);

// ============================================================================
// SOLVENTS & IMPURITIES TAB (Fulmer 2010 / Gottlieb 1997)
// ============================================================================

pub fn show_solvents(gui: &mut SpectraGuiApp, ui: &mut Ui) {
    ui.heading("NMR Residual Solvents & Impurities");
    ui.label(
        RichText::new("Fulmer 2010 / Gottlieb 1997 reference shifts for all common deuterated solvents")
            .small()
            .color(gui.muted_color()),
    );
    ui.add_space(4.0);

    // Solvent pills
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Solvent:").strong());
        for s in SolventId::ALL {
            let selected = gui.app.solvents_tab.solvent == s;
            if ui.selectable_label(selected, s.label()).clicked() {
                gui.app.solvents_tab.solvent = s;
                gui.app.nmr_solvent = s;
            }
        }
    });

    ui.add_space(4.0);
    let is_carbon = gui.app.solvents_tab.is_carbon;
    let tol_idx = gui.app.solvents_tab.tol_idx.min(3);
    let tol_labels: [&str; 4] = if is_carbon {
        ["±1.0 ppm", "±2.4 ppm", "±6.0 ppm", "All"]
    } else {
        ["±0.05 ppm", "±0.12 ppm", "±0.30 ppm", "All"]
    };

    ui.horizontal_wrapped(|ui| {
        if ui.selectable_label(!is_carbon, "¹H NMR").clicked() {
            gui.app.solvents_tab.is_carbon = false;
        }
        if ui.selectable_label(is_carbon, "¹³C NMR").clicked() {
            gui.app.solvents_tab.is_carbon = true;
        }
        ui.separator();
        ui.label("Tolerance:");
        ComboBox::from_id_salt("solv_tol_cb")
            .selected_text(tol_labels[tol_idx])
            .width(100.0)
            .show_ui(ui, |ui| {
                for (i, lbl) in tol_labels.iter().enumerate() {
                    ui.selectable_value(&mut gui.app.solvents_tab.tol_idx, i, *lbl);
                }
            });
        ui.separator();
        ui.label("Search:");
        ui.add(
            TextEdit::singleline(&mut gui.app.solvents_tab.query)
                .hint_text("compound name or ppm shift")
                .desired_width(190.0),
        );
        if ui.button("Clear").clicked() {
            gui.app.solvents_tab.query.clear();
        }
    });

    ui.separator();

    // Filter rows (mirrors the TUI logic)
    let solv_idx = gui.app.solvents_tab.solvent.index();
    let is_carbon = gui.app.solvents_tab.is_carbon;
    let tol = gui.app.solvents_tab.tolerance();
    let q = gui.app.solvents_tab.query.trim().to_string();
    let q_num = q.parse::<f64>().ok();
    let q_low = q.to_ascii_lowercase();

    type Row<'a> = (&'a str, &'a str, &'a str, f64, Option<f64>, &'a str);
    let mut rows: Vec<Row> = Vec::new();
    for imp in SOLVENT_IMPURITIES {
        let Some(shift) = (if is_carbon {
            imp.c_shifts[solv_idx]
        } else {
            imp.h_shifts[solv_idx]
        }) else {
            continue;
        };
        if let Some(target) = q_num {
            let diff = (shift - target).abs();
            if diff <= tol {
                rows.push((imp.name, imp.group, imp.mult, shift, Some(diff), imp.note));
            }
        } else if q_low.is_empty()
            || imp.name.to_ascii_lowercase().contains(&q_low)
            || imp.group.to_ascii_lowercase().contains(&q_low)
            || imp.note.to_ascii_lowercase().contains(&q_low)
        {
            rows.push((imp.name, imp.group, imp.mult, shift, None, imp.note));
        }
    }
    if q_num.is_some() {
        rows.sort_by(|a, b| a.4.unwrap_or(999.0).total_cmp(&b.4.unwrap_or(999.0)));
    } else {
        rows.sort_by(|a, b| b.3.total_cmp(&a.3));
    }

    if rows.is_empty() {
        ui.label(
            RichText::new("No impurities match this solvent / filter.")
                .color(gui.amber_color()),
        );
        return;
    }

    let mut jump_x: Option<f64> = None;
    ScrollArea::both()
        .id_salt("solvents_grid_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Grid::new("solvents_grid")
                .striped(true)
                .min_col_width(70.0)
                .num_columns(6)
                .show(ui, |ui| {
                    for h in [
                        "Compound",
                        "Group",
                        "Mult",
                        "Shift (ppm)",
                        "Δppm",
                        "Lab Note",
                    ] {
                        ui.label(RichText::new(h).strong());
                    }
                    ui.end_row();

                    for (i, (name, group, mult, shift, diff, note)) in rows.iter().enumerate() {
                        let highlight = name.contains("Residual")
                            || name.contains("Water")
                            || name.contains("Grease");
                        let selected = i == gui.app.solvents_tab.selected;
                        let name_color = if selected {
                            gui.accent_color()
                        } else if highlight {
                            gui.amber_color()
                        } else if gui.dark_mode {
                            Color32::from_rgb(214, 222, 210)
                        } else {
                            Color32::from_rgb(40, 46, 42)
                        };
                        ui.label(RichText::new(*name).color(name_color).strong());
                        ui.label(*group);
                        ui.label(*mult);
                        if ui
                            .selectable_label(false, format!("{:.2}", shift))
                            .on_hover_text("Click to jump the cursor to this shift")
                            .clicked()
                        {
                            jump_x = Some(*shift);
                        }
                        ui.label(
                            diff.map(|d| format!("±{:.2}", d))
                                .unwrap_or_else(|| "—".into()),
                        );
                        ui.label(RichText::new(*note).small().color(gui.muted_color()));
                        ui.end_row();
                    }
                });
        });

    if let Some(x) = jump_x {
        gui.app.cursor_x = x;
        gui.app.status_msg = format!("Jumped to impurity shift {:.2} ppm", x);
    }
}

// ============================================================================
// POLYMER CHEMISTRY LAB TAB
// ============================================================================

pub fn show_polymer_lab(gui: &mut SpectraGuiApp, ui: &mut Ui) {
    ui.heading("Polymer Chemistry Lab");
    ui.add_space(2.0);

    ui.horizontal_wrapped(|ui| {
        for (sub, label) in [
            (PolymerSubTab::Conversion, "1 · FTIR Conversion"),
            (PolymerSubTab::NmrMn, "2 · NMR Mₙ / DPₙ"),
            (PolymerSubTab::Tacticity, "3 · Tacticity & ρ"),
            (PolymerSubTab::PhaseIndex, "4 · PVDF F(β) & PU H-Bond"),
            (PolymerSubTab::UvVisLab, "5 · UV-Vis Tauc & Beer-Lambert"),
        ] {
            let selected = gui.app.polymer_lab.sub_tab == sub;
            if ui.selectable_label(selected, label).clicked() {
                gui.app.polymer_lab.sub_tab = sub;
            }
        }
    });
    ui.separator();

    let sub = gui.app.polymer_lab.sub_tab;
    ui.columns(2, |cols| {
        let (left, right) = cols.split_at_mut(1);
        let l = &mut left[0];
        let r = &mut right[0];
        match sub {
            PolymerSubTab::Conversion => render_conversion(gui, l, r),
            PolymerSubTab::NmrMn => render_nmr_mn(gui, l, r),
            PolymerSubTab::Tacticity => render_tacticity(gui, l, r),
            PolymerSubTab::PhaseIndex => render_phase_index(gui, l, r),
            PolymerSubTab::UvVisLab => render_uvvis(gui, l, r),
        }
    });
}

fn field(ui: &mut Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(TextEdit::singleline(value).desired_width(110.0));
    });
}

fn result_header(ui: &mut Ui, gui: &mut SpectraGuiApp, copy: &str) {
    ui.horizontal(|ui| {
        ui.heading("Result");
        if ui.button("Copy Result").clicked() {
            ui.ctx().copy_text(copy.to_string());
            gui.app.status_msg = "Copied Polymer Lab result to clipboard".into();
        }
    });
}

fn big_result(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).strong());
        ui.label(RichText::new(value).strong().color(color));
    });
}

fn note(ui: &mut Ui, gui: &SpectraGuiApp, text: &str) {
    ui.label(RichText::new(text).small().color(gui.muted_color()));
}

fn render_conversion(gui: &mut SpectraGuiApp, l: &mut Ui, r: &mut Ui) {
    l.heading("FTIR Polymerization Conversion");
    note(
        l,
        gui,
        "Conv(%) = [1 − (A_rxn/A_ref)_t / (A_rxn/A_ref)_0] × 100",
    );
    l.add_space(4.0);

    l.horizontal(|ui| {
        if ui
            .selectable_label(!gui.app.polymer_lab.manual_mode, "Auto (2 FTIR traces)")
            .clicked()
        {
            gui.app.polymer_lab.manual_mode = false;
        }
        if ui
            .selectable_label(gui.app.polymer_lab.manual_mode, "Manual absorbance")
            .clicked()
        {
            gui.app.polymer_lab.manual_mode = true;
        }
    });
    l.add_space(4.0);

    if gui.app.polymer_lab.manual_mode {
        field(l, "A reactive (t=0, C=C):", &mut gui.app.polymer_lab.man_rxn_0);
        field(l, "A reference (t=0, C=O):", &mut gui.app.polymer_lab.man_ref_0);
        field(l, "A reactive (t, C=C):", &mut gui.app.polymer_lab.man_rxn_t);
        field(l, "A reference (t, C=O):", &mut gui.app.polymer_lab.man_ref_t);
    } else {
        field(l, "Reactive center (cm⁻¹):", &mut gui.app.polymer_lab.rxn_center);
        field(l, "Reactive half-width (±cm⁻¹):", &mut gui.app.polymer_lab.rxn_half);
        field(l, "Reference center (cm⁻¹):", &mut gui.app.polymer_lab.ref_center);
        field(l, "Reference half-width (±cm⁻¹):", &mut gui.app.polymer_lab.ref_half);
        note(
            l,
            gui,
            "Load monomer as Trace 1 and polymer as Trace 2 (MMA + PMMA demo works).",
        );
        note(
            l,
            gui,
            &format!("Optics: {}", gui.app.process_cfg.optics.status_label()),
        );
    }

    let manual = gui.app.polymer_lab.manual_mode;
    let (copy, area_conv, height_conv, ratios) = if manual {
        match gui.app.compute_manual_conversion() {
            Some(c) => (
                format!("FTIR Conversion: {:.2}%", c),
                Some(c),
                None,
                None,
            ),
            None => ("Invalid conversion inputs".to_string(), None, None, None),
        }
    } else {
        match gui.app.compute_live_conversion() {
            Some(res) => (
                format!(
                    "FTIR Conversion: {:.2}% (area) / {:.2}% (height)",
                    res.area_conversion_pct, res.height_conversion_pct
                ),
                Some(res.area_conversion_pct),
                Some(res.height_conversion_pct),
                Some((
                    res.ratio_0_area,
                    res.ratio_t_area,
                    res.ratio_0_height,
                    res.ratio_t_height,
                )),
            ),
            None => (
                "Load 2 FTIR traces (monomer & polymer) first".to_string(),
                None,
                None,
                None,
            ),
        }
    };

    result_header(r, gui, &copy);
    r.add_space(4.0);
    match (area_conv, height_conv) {
        (Some(area), Some(height)) => {
            big_result(r, "Area conversion:", &format!("{:.2} %", area), gui.accent_color());
            big_result(r, "Height conversion:", &format!("{:.2} %", height), gui.amber_color());
            if let Some((r0a, rta, r0h, rth)) = ratios {
                note(
                    r,
                    gui,
                    &format!("Area ratios: R₀ = {:.4} → Rₜ = {:.4}", r0a, rta),
                );
                note(
                    r,
                    gui,
                    &format!("Height ratios: R₀ = {:.4} → Rₜ = {:.4}", r0h, rth),
                );
            }
        }
        (Some(c), None) => {
            big_result(r, "Conversion:", &format!("{:.2} %", c), gui.accent_color());
        }
        _ => {
            r.label(RichText::new(&copy).color(CORAL));
        }
    }
}

fn render_nmr_mn(gui: &mut SpectraGuiApp, l: &mut Ui, r: &mut Ui) {
    l.heading("¹H NMR End-Group Mₙ / DPₙ");
    note(l, gui, "DPₙ = (I_repeat / n_repeat) / (I_end / n_end)");
    note(l, gui, "Mₙ = DPₙ · M₀ + M_end");
    l.add_space(4.0);

    let mut preset = gui.app.polymer_lab.monomer_preset;
    if preset >= MONOMER_PRESETS.len() {
        preset = 0;
    }
    l.horizontal(|ui| {
        ui.label("Monomer preset:");
        ComboBox::from_id_salt("pl_monomer_cb")
            .selected_text(MONOMER_PRESETS[preset].0)
            .width(180.0)
            .show_ui(ui, |ui| {
                for (i, (name, _, _)) in MONOMER_PRESETS.iter().enumerate() {
                    ui.selectable_value(&mut preset, i, *name);
                }
            });
    });
    if preset != gui.app.polymer_lab.monomer_preset {
        gui.app.polymer_lab.monomer_preset = preset;
        let (_, m0, nr) = MONOMER_PRESETS[preset];
        gui.app.polymer_lab.m0 = format!("{:.2}", m0);
        gui.app.polymer_lab.n_repeat = nr.to_string();
    }

    field(l, "M₀ repeat unit (g/mol):", &mut gui.app.polymer_lab.m0);
    field(l, "M_end group (g/mol):", &mut gui.app.polymer_lab.m_end);
    field(l, "n_repeat (H per repeat):", &mut gui.app.polymer_lab.n_repeat);
    field(l, "n_end (H per end-group):", &mut gui.app.polymer_lab.n_end);
    field(l, "I_repeat (integral):", &mut gui.app.polymer_lab.i_repeat);
    field(l, "I_end (integral):", &mut gui.app.polymer_lab.i_end);

    let res = gui.app.compute_nmr_mn();
    let copy = match res {
        Some((dpn, mn)) => format!(
            "¹H NMR End-Group Analysis: DPₙ = {:.1}, Mₙ = {:.0} g/mol ({:.2} kDa)",
            dpn,
            mn,
            mn / 1000.0
        ),
        None => "Invalid Mₙ inputs".to_string(),
    };

    result_header(r, gui, &copy);
    r.add_space(4.0);
    match res {
        Some((dpn, mn)) => {
            big_result(r, "DPₙ:", &format!("{:.1}", dpn), gui.amber_color());
            big_result(
                r,
                "Mₙ:",
                &format!("{:.0} g/mol  ({:.2} kDa)", mn, mn / 1000.0),
                gui.accent_color(),
            );
            note(
                r,
                gui,
                "Valid for controlled polymerization (RAFT/ATRP/ROP) up to ~25–30 kDa.",
            );
        }
        None => {
            r.label(RichText::new(&copy).color(CORAL));
        }
    }
}

fn render_tacticity(gui: &mut SpectraGuiApp, l: &mut Ui, r: &mut Ui) {
    l.heading("PMMA / Vinyl Tacticity & ρ");
    note(l, gui, "PMMA α-CH₃ triads in CDCl₃: mm ~1.21 · mr ~1.02 · rr ~0.85 ppm");
    l.add_space(4.0);

    field(l, "Integral I(mm) isotactic:", &mut gui.app.polymer_lab.i_mm);
    field(l, "Integral I(mr) heterotactic:", &mut gui.app.polymer_lab.i_mr);
    field(l, "Integral I(rr) syndiotactic:", &mut gui.app.polymer_lab.i_rr);

    let res = gui.app.compute_tacticity();
    let copy = match res {
        Some(t) => format!(
            "Tacticity: mm={:.1}%, mr={:.1}%, rr={:.1}% | m={:.3}, r={:.3}, ρ={:.2}",
            t.pct_mm, t.pct_mr, t.pct_rr, t.dyad_m, t.dyad_r, t.rho
        ),
        None => "Invalid tacticity inputs".to_string(),
    };

    result_header(r, gui, &copy);
    r.add_space(4.0);
    match res {
        Some(t) => {
            r.add(
                ProgressBar::new((t.pct_mm / 100.0) as f32)
                    .fill(CORAL)
                    .text(format!("mm {:.1}%", t.pct_mm)),
            );
            r.add(
                ProgressBar::new((t.pct_mr / 100.0) as f32)
                    .fill(gui.amber_color())
                    .text(format!("mr {:.1}%", t.pct_mr)),
            );
            r.add(
                ProgressBar::new((t.pct_rr / 100.0) as f32)
                    .fill(gui.accent_color())
                    .text(format!("rr {:.1}%", t.pct_rr)),
            );
            r.add_space(4.0);
            big_result(
                r,
                "Dyads:",
                &format!("m = {:.3}   r = {:.3}   (P_m = {:.1}%)", t.dyad_m, t.dyad_r, t.dyad_m * 100.0),
                gui.amber_color(),
            );
            big_result(r, "Bernoullian ρ:", &format!("{:.2}", t.rho), gui.accent_color());
            note(r, gui, &format!("→ {}", t.regime));
        }
        None => {
            r.label(RichText::new(&copy).color(CORAL));
        }
    }
}

fn render_phase_index(gui: &mut SpectraGuiApp, l: &mut Ui, r: &mut Ui) {
    l.heading("PVDF F(β) & PU Hydrogen Bonding");
    note(l, gui, "Gregorio: F(β) = A_840 / (1.26·A_763 + A_840)");
    note(l, gui, "PU: HBI = A_1703 / A_1732; Bonded% = HBI / (k_ε + HBI)");
    l.add_space(4.0);

    l.horizontal(|ui| {
        if ui
            .selectable_label(!gui.app.polymer_lab.phase_manual, "Auto (active FTIR)")
            .clicked()
        {
            gui.app.polymer_lab.phase_manual = false;
        }
        if ui
            .selectable_label(gui.app.polymer_lab.phase_manual, "Manual absorbance")
            .clicked()
        {
            gui.app.polymer_lab.phase_manual = true;
        }
    });
    l.add_space(4.0);

    field(l, "A_840 (β-phase, ±15 cm⁻¹):", &mut gui.app.polymer_lab.a840);
    field(l, "A_763 (α-phase, ±15 cm⁻¹):", &mut gui.app.polymer_lab.a763);
    field(l, "A_1703 (bonded C=O, ±10 cm⁻¹):", &mut gui.app.polymer_lab.a1703);
    field(l, "A_1732 (free C=O, ±10 cm⁻¹):", &mut gui.app.polymer_lab.a1732);
    field(l, "k_ε (ε_bond / ε_free):", &mut gui.app.polymer_lab.pu_eps_ratio);
    if !gui.app.polymer_lab.phase_manual {
        note(
            l,
            gui,
            &format!("Optics: {}", gui.app.process_cfg.optics.status_label()),
        );
    }

    let pvdf = gui.app.compute_pvdf_beta();
    let hbi = gui.app.compute_pu_hbi();

    let copy = match (pvdf, hbi) {
        (Some((a840, a763, f)), Some(h)) => format!(
            "PVDF F(β) = {:.1}% (A840={:.3}, A763={:.3}) | PU HBI = {:.3}, bonded = {:.1}% (k_ε={:.2})",
            f, a840, a763, h.hbi, h.bonded_pct, h.eps_ratio
        ),
        (Some((a840, a763, f)), None) => format!(
            "PVDF F(β) = {:.1}% (A840={:.3}, A763={:.3})",
            f, a840, a763
        ),
        (None, Some(h)) => format!(
            "PU HBI = {:.3}, bonded C=O = {:.1}% (k_ε={:.2})",
            h.hbi, h.bonded_pct, h.eps_ratio
        ),
        (None, None) => "Invalid phase-index inputs".to_string(),
    };

    result_header(r, gui, &copy);
    r.add_space(4.0);

    match pvdf {
        Some((a840, a763, f)) => {
            big_result(r, "PVDF β-phase F(β):", &format!("{:.1} %", f), gui.accent_color());
            r.add(
                ProgressBar::new((f / 100.0) as f32)
                    .fill(gui.accent_color())
                    .text("β phase"),
            );
            note(
                r,
                gui,
                &format!("A_840 = {:.4}   A_763 = {:.4}   (piezoelectric β)", a840, a763),
            );
        }
        None => {
            r.label(
                RichText::new("Load an FTIR trace or switch to Manual mode.")
                    .color(CORAL),
            );
        }
    }

    r.add_space(6.0);
    match hbi {
        Some(h) => {
            big_result(r, "PU H-bonding index:", &format!("{:.3}", h.hbi), gui.amber_color());
            big_result(
                r,
                "Bonded C=O:",
                &format!("{:.1} %", h.bonded_pct),
                gui.accent_color(),
            );
            r.add(
                ProgressBar::new((h.bonded_pct / 100.0) as f32)
                    .fill(gui.amber_color())
                    .text("bonded C=O"),
            );
            note(
                r,
                gui,
                &format!(
                    "A_1703 = {:.4}   A_1732 = {:.4}   k_ε = {:.2}",
                    h.a_bonded, h.a_free, h.eps_ratio
                ),
            );
        }
        None => {
            r.label(RichText::new("Enter A_1732 > 0 to compute the H-bonding index.").color(CORAL));
        }
    }
}

fn render_uvvis(gui: &mut SpectraGuiApp, l: &mut Ui, r: &mut Ui) {
    l.heading("UV-Vis Tauc & Beer-Lambert");
    note(l, gui, "Beer–Lambert: c = A / (ε · l)");
    l.add_space(4.0);

    l.horizontal(|ui| {
        if ui
            .selectable_label(gui.app.polymer_lab.tauc_direct, "Direct (αhν)²")
            .clicked()
        {
            gui.app.polymer_lab.tauc_direct = true;
        }
        if ui
            .selectable_label(!gui.app.polymer_lab.tauc_direct, "Indirect (αhν)^½")
            .clicked()
        {
            gui.app.polymer_lab.tauc_direct = false;
        }
    });
    l.horizontal(|ui| {
        if ui
            .selectable_label(gui.app.polymer_lab.uv_manual, "Manual A")
            .clicked()
        {
            gui.app.polymer_lab.uv_manual = true;
        }
        if ui
            .selectable_label(!gui.app.polymer_lab.uv_manual, "Auto A at cursor")
            .clicked()
        {
            gui.app.polymer_lab.uv_manual = false;
        }
    });
    l.add_space(4.0);

    field(l, "Absorbance (A):", &mut gui.app.polymer_lab.uv_abs);
    field(l, "Molar ε (L·mol⁻¹·cm⁻¹):", &mut gui.app.polymer_lab.uv_eps);
    field(l, "Path length b (cm):", &mut gui.app.polymer_lab.uv_path_cm);
    if !gui.app.polymer_lab.uv_manual {
        if let Some(a) = gui.app.compute_uv_absorbance() {
            note(l, gui, &format!("Auto A at cursor = {:.4}", a));
        }
    }

    let conc = gui.app.compute_beer_lambert();
    let tauc = gui.app.compute_tauc();

    let conc_txt = match conc {
        Some(c) => {
            let (unit_label, unit_val) = if c < 1e-6 {
                ("nM", c * 1e9)
            } else if c < 1e-3 {
                ("µM", c * 1e6)
            } else if c < 1.0 {
                ("mM", c * 1e3)
            } else {
                ("M", c)
            };
            format!("{:.3e} M ({:.2} {})", c, unit_val, unit_label)
        }
        None => "invalid A / ε / path".to_string(),
    };
    let tauc_txt = match tauc {
        Some(t) => format!(
            "E_g = {:.3} eV (edge ≈ {:.0} nm, R² = {:.3})",
            t.band_gap_ev, t.edge_nm, t.r_squared
        ),
        None => "load a UV-Vis spectrum on the active trace".to_string(),
    };
    let copy = format!("Beer-Lambert c = {} | Tauc {}", conc_txt, tauc_txt);

    result_header(r, gui, &copy);
    r.add_space(4.0);

    match conc {
        Some(c) => {
            let (unit_label, unit_val) = if c < 1e-6 {
                ("nM", c * 1e9)
            } else if c < 1e-3 {
                ("µM", c * 1e6)
            } else if c < 1.0 {
                ("mM", c * 1e3)
            } else {
                ("M", c)
            };
            big_result(
                r,
                "Concentration:",
                &format!("{:.2} {} ({:.3e} M)", unit_val, unit_label, c),
                gui.accent_color(),
            );
        }
        None => {
            r.label(RichText::new("Enter A, ε and path to compute concentration.").color(CORAL));
        }
    }

    r.add_space(6.0);
    match tauc {
        Some(t) => {
            big_result(
                r,
                &format!("Tauc {} band gap:", t.mode.label()),
                &format!("{:.3} eV", t.band_gap_ev),
                gui.amber_color(),
            );
            note(
                r,
                gui,
                &format!(
                    "Edge ≈ {:.0} nm · R² = {:.3} · fit {:.2}–{:.2} eV",
                    t.edge_nm, t.r_squared, t.fit_e_min, t.fit_e_max
                ),
            );
        }
        None => {
            r.label(
                RichText::new("Tauc: load a UV-Vis spectrum on the active trace.")
                    .color(gui.muted_color()),
            );
        }
    }
}
