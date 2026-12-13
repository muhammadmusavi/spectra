use spectra::data::{SolventId, SpectrumKind, YUnit};
use spectra::deconv::{deconvolve_window, DeconvConfig, PeakShape};
use spectra::mixture::nnls_gram;
use spectra::processing::{
    absorbance_to_transmittance, arpls_baseline, asls_baseline, beer_lambert_conc,
    ftir_conversion_percent, integrate_region, nmr_mn_dpn, pu_hydrogen_bond_index,
    pu_hydrogen_bond_index_with_ratio, pvdf_beta_fraction, rubberband_baseline, savitzky_golay,
    savitzky_golay_deriv1, savitzky_golay_deriv2, suppress_co2_band, tacticity_stats,
    transmittance_to_absorbance, SmoothLevel,
};

#[test]
fn test_transmittance_absorbance_roundtrip() {
    assert!((transmittance_to_absorbance(100.0) - 0.0).abs() < 1e-12);
    assert!((transmittance_to_absorbance(10.0) - 1.0).abs() < 1e-12);
    assert!((absorbance_to_transmittance(0.0) - 100.0).abs() < 1e-12);
    assert!((absorbance_to_transmittance(1.0) - 10.0).abs() < 1e-12);

    for pct_t in [0.5, 2.5, 10.0, 25.0, 50.0, 75.0, 99.9] {
        let abs = transmittance_to_absorbance(pct_t);
        let back = absorbance_to_transmittance(abs);
        assert!(
            (back - pct_t).abs() < 1e-9,
            "Roundtrip error too large for {pct_t} %T -> {abs} Abs -> {back} %T"
        );
    }
}

#[test]
fn test_savitzky_golay_polynomial_preservation() {
    let n = 81;
    let xs: Vec<f64> = (0..n).map(|i| i as f64).collect();
    // Quadratic polynomial: y = 0.02 x^2 - 0.5 x + 3.0
    let poly: Vec<f64> = xs.iter().map(|&x| 0.02 * x * x - 0.5 * x + 3.0).collect();

    for level in [SmoothLevel::Win5, SmoothLevel::Win9, SmoothLevel::Win15] {
        let smoothed = savitzky_golay(&poly, level);
        // Check interior points (away from reflected boundary)
        for i in 10..(n - 10) {
            assert!(
                (smoothed[i] - poly[i]).abs() < 1e-10,
                "Polynomial not preserved at i={i} for {level:?}: got {}, expected {}",
                smoothed[i],
                poly[i]
            );
        }
    }

    // Synthetic Gaussian peak + alternating high-frequency noise
    let clean: Vec<f64> = xs
        .iter()
        .map(|&x| 1.5 * (-((x - 40.0) / 8.0).powi(2)).exp())
        .collect();
    let noisy: Vec<f64> = clean
        .iter()
        .enumerate()
        .map(|(i, &y)| y + if i % 2 == 0 { 0.08 } else { -0.08 })
        .collect();
    let smoothed = savitzky_golay(&noisy, SmoothLevel::Win9);

    let rmse_noisy: f64 = (noisy
        .iter()
        .zip(&clean)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        / n as f64)
        .sqrt();
    let rmse_smooth: f64 = (smoothed
        .iter()
        .zip(&clean)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        / n as f64)
        .sqrt();

    assert!(
        rmse_smooth < rmse_noisy * 0.35,
        "Expected significant noise reduction: rmse_noisy={rmse_noisy}, rmse_smooth={rmse_smooth}"
    );
}

#[test]
fn test_savitzky_golay_derivatives() {
    let n = 61;
    let ys: Vec<f64> = (0..n).map(|i| (i as f64).powi(2)).collect();
    let d1 = savitzky_golay_deriv1(&ys);
    let d2_9 = savitzky_golay_deriv2(&ys, false);
    let d2_15 = savitzky_golay_deriv2(&ys, true);

    for i in 10..(n - 10) {
        let x = i as f64;
        assert!(
            (d1[i] - 2.0 * x).abs() < 1e-9,
            "1st derivative mismatch at x={x}: got {}, expected {}",
            d1[i],
            2.0 * x
        );
        assert!(
            (d2_9[i] - 2.0).abs() < 1e-9,
            "9-pt 2nd derivative mismatch at x={x}: got {}, expected 2.0",
            d2_9[i]
        );
        assert!(
            (d2_15[i] - 2.0).abs() < 1e-9,
            "15-pt 2nd derivative mismatch at x={x}: got {}, expected 2.0",
            d2_15[i]
        );
    }
}

#[test]
fn test_baseline_asls_arpls_rubberband() {
    let n = 600;
    let xs: Vec<f64> = (0..n).map(|i| 400.0 + i as f64 * 2.0).collect();
    let mut ys = Vec::with_capacity(n);
    let mut pure_peaks = Vec::with_capacity(n);

    for &x in &xs {
        let base = 0.15 + 0.00025 * (x - 400.0);
        let p1 = 0.85 * (-0.5 * ((x - 750.0) / 14.0).powi(2)).exp();
        let p2 = 1.20 * (-0.5 * ((x - 1250.0) / 18.0).powi(2)).exp();
        pure_peaks.push(p1 + p2);
        ys.push(base + p1 + p2);
    }

    let corr_asls = asls_baseline(&ys, 1e6, 0.001, 20);
    let corr_arpls = arpls_baseline(&ys, 1e6, 0.05, 30);
    let corr_rubber = rubberband_baseline(&xs, &ys, false);

    // Check off-peak regions near 0.0 and peak heights preserved
    let off_peak_indices: Vec<usize> = (20..100).chain(230..330).chain(480..580).collect();
    let idx_p1 = xs
        .iter()
        .position(|&x| (x - 750.0).abs() < 1.1)
        .expect("p1 index");
    let idx_p2 = xs
        .iter()
        .position(|&x| (x - 1250.0).abs() < 1.1)
        .expect("p2 index");

    for (name, corr) in [
        ("AsLS", &corr_asls),
        ("arPLS", &corr_arpls),
        ("Rubberband", &corr_rubber),
    ] {
        let max_off = off_peak_indices
            .iter()
            .map(|&i| corr[i].abs())
            .fold(0.0_f64, f64::max);
        assert!(
            max_off < 0.03,
            "{name} off-peak residual too large: {max_off}"
        );
        assert!(
            (corr[idx_p1] - pure_peaks[idx_p1]).abs() < 0.05,
            "{name} distorted peak 1 height: got {}, expected {}",
            corr[idx_p1],
            pure_peaks[idx_p1]
        );
        assert!(
            (corr[idx_p2] - pure_peaks[idx_p2]).abs() < 0.05,
            "{name} distorted peak 2 height: got {}, expected {}",
            corr[idx_p2],
            pure_peaks[idx_p2]
        );
    }
}

#[test]
fn test_deconv_two_synthetic_peaks() {
    let n = 220;
    let xs: Vec<f64> = (0..n).map(|i| 1650.0 + i as f64 * 0.5).collect();

    let pseudo_voigt = |x: f64, center: f64, height: f64, fwhm: f64, eta: f64| -> f64 {
        let dx = x - center;
        let half = 0.5 * fwhm;
        let lor = 1.0 / (1.0 + (dx / half).powi(2));
        let gau = (-4.0 * std::f64::consts::LN_2 * (dx / fwhm).powi(2)).exp();
        height * (eta * lor + (1.0 - eta) * gau)
    };

    let c1 = 1695.0;
    let c2 = 1722.0;
    let ys: Vec<f64> = xs
        .iter()
        .map(|&x| {
            let base = 0.05 + 0.0002 * (x - 1650.0);
            base + pseudo_voigt(x, c1, 0.75, 14.0, 0.35) + pseudo_voigt(x, c2, 1.05, 12.0, 0.25)
        })
        .collect();

    let cfg = DeconvConfig {
        shape: PeakShape::PseudoVoigt,
        max_peaks: 2,
        fit_baseline: true,
        manual_centers: vec![c1 - 1.0, c2 + 1.0],
        max_iter: 200,
    };

    let res = deconvolve_window(
        SpectrumKind::Ftir,
        &xs,
        &ys,
        YUnit::Absorbance,
        1650.0,
        1759.5,
        &cfg,
        SolventId::Cdcl3,
    )
    .expect("deconvolve_window should succeed");

    assert!(
        res.r_squared > 0.999,
        "Expected R^2 > 0.999, got {}",
        res.r_squared
    );
    assert_eq!(res.peaks.len(), 2, "Expected 2 fitted peaks");

    let mut centers: Vec<f64> = res.peaks.iter().map(|p| p.center).collect();
    centers.sort_by(|a, b| a.total_cmp(b));
    assert!(
        (centers[0] - c1).abs() < 0.5,
        "Peak 1 center mismatch: got {}, expected {c1}",
        centers[0]
    );
    assert!(
        (centers[1] - c2).abs() < 0.5,
        "Peak 2 center mismatch: got {}, expected {c2}",
        centers[1]
    );
    for p in &res.peaks {
        assert!(p.area.is_finite() && p.area > 0.0, "Invalid peak area: {}", p.area);
    }
}

#[test]
fn test_nnls_gram_exact_recovery() {
    let n = 100;
    let v1: Vec<f64> = (0..n).map(|i| (-((i as f64 - 30.0) / 8.0).powi(2)).exp()).collect();
    let v2: Vec<f64> = (0..n).map(|i| (-((i as f64 - 65.0) / 10.0).powi(2)).exp()).collect();
    let basis = [&v1, &v2];

    let dot = |a: &[f64], b: &[f64]| -> f64 { a.iter().zip(b).map(|(x, y)| x * y).sum() };
    let gram = vec![
        vec![dot(basis[0], basis[0]), dot(basis[0], basis[1])],
        vec![dot(basis[1], basis[0]), dot(basis[1], basis[1])],
    ];

    // Positive mixture: 0.6 * v1 + 0.4 * v2
    let y_pos: Vec<f64> = v1.iter().zip(&v2).map(|(a, b)| 0.6 * a + 0.4 * b).collect();
    let rhs_pos = vec![dot(basis[0], &y_pos), dot(basis[1], &y_pos)];
    let w_pos = nnls_gram(&gram, &rhs_pos);
    assert!(
        (w_pos[0] - 0.6).abs() < 1e-6 && (w_pos[1] - 0.4).abs() < 1e-6,
        "Expected [0.6, 0.4], got {:?}",
        w_pos
    );

    // Negative weight case: 0.8 * v1 - 0.5 * v2 -> must clamp v2 weight >= 0
    let y_neg: Vec<f64> = v1.iter().zip(&v2).map(|(a, b)| 0.8 * a - 0.5 * b).collect();
    let rhs_neg = vec![dot(basis[0], &y_neg), dot(basis[1], &y_neg)];
    let w_neg = nnls_gram(&gram, &rhs_neg);
    assert!(
        w_neg.iter().all(|&w| w >= 0.0 && w.is_finite()),
        "NNLS returned negative or non-finite weight: {:?}",
        w_neg
    );
    assert!(w_neg[1] <= 1e-9, "Expected second weight ~0, got {}", w_neg[1]);
}

#[test]
fn test_integrate_region_analytical() {
    // Symmetric triangle peak from x=10 to x=30, apex height=2.0 at x=20
    // Exact analytical area = 0.5 * base * height = 0.5 * 20.0 * 2.0 = 20.0
    let xs: Vec<f64> = (0..=400).map(|i| i as f64 * 0.1).collect();
    let ys: Vec<f64> = xs
        .iter()
        .map(|&x| {
            if (10.0..=30.0).contains(&x) {
                2.0 * (1.0 - (x - 20.0).abs() / 10.0)
            } else {
                0.0
            }
        })
        .collect();

    let (area, height) = integrate_region(&xs, &ys, 10.0, 30.0).expect("triangle integration");
    let exact_area = 20.0;
    let rel_err = (area - exact_area).abs() / exact_area;
    assert!(
        rel_err < 0.01,
        "Triangle area mismatch: got {area}, expected {exact_area} (rel_err={rel_err})"
    );
    assert!((height - 2.0).abs() < 1e-6, "Height mismatch: {height}");

    // Gaussian peak: A * exp(-(x - mu)^2 / (2 * sigma^2)), exact integral = A * sigma * sqrt(2*pi)
    let a = 1.5;
    let mu = 20.0;
    let sigma = 1.5;
    let ys_g: Vec<f64> = xs
        .iter()
        .map(|&x| a * (-0.5 * ((x - mu) / sigma).powi(2)).exp())
        .collect();
    let (area_g, _) = integrate_region(&xs, &ys_g, 5.0, 35.0).expect("gaussian integration");
    let exact_g = a * sigma * (2.0 * std::f64::consts::PI).sqrt();
    let rel_err_g = (area_g - exact_g).abs() / exact_g;
    assert!(
        rel_err_g < 0.01,
        "Gaussian area mismatch: got {area_g}, expected {exact_g} (rel_err={rel_err_g})"
    );
}

#[test]
fn test_polymer_calculators() {
    // 1. FTIR conversion: 1 - (0.25/1.0) / (1.0/1.0) = 0.75 -> 75%
    let conv = ftir_conversion_percent(1.0, 1.0, 0.25, 1.0).expect("ftir_conversion_percent");
    assert!((conv - 75.0).abs() < 1e-12);

    // 2. NMR Mn / DPn: m0=100, m_end=15, n_rep=2, n_end=3, i_rep=40, i_end=3
    // dpn = (40/2)/(3/3) = 20, mn = 20*100 + 15 = 2015
    let (dpn, mn) = nmr_mn_dpn(100.0, 15.0, 2.0, 3.0, 40.0, 3.0).expect("nmr_mn_dpn");
    assert!((dpn - 20.0).abs() < 1e-12);
    assert!((mn - 2015.0).abs() < 1e-12);

    // 3. Tacticity stats: Bernoullian with m=0.5 -> mm=0.25, mr=0.50, rr=0.25, rho=1.0
    let tact = tacticity_stats(25.0, 50.0, 25.0).expect("tacticity_stats");
    assert!((tact.pct_mm - 25.0).abs() < 1e-12);
    assert!((tact.pct_mr - 50.0).abs() < 1e-12);
    assert!((tact.pct_rr - 25.0).abs() < 1e-12);
    assert!((tact.dyad_m - 0.5).abs() < 1e-12);
    assert!((tact.dyad_r - 0.5).abs() < 1e-12);
    assert!((tact.rho - 1.0).abs() < 1e-12);

    // 4. PVDF beta fraction: A_840 / (1.26 * A_763 + A_840) * 100
    let a_840 = 1.26;
    let a_763 = 1.0;
    let f_beta = pvdf_beta_fraction(a_840, a_763).expect("pvdf_beta_fraction");
    assert!((f_beta - 50.0).abs() < 1e-12);

    // 5. PU hydrogen bond index (equal extinction & custom k_eps)
    let hbi_eq = pu_hydrogen_bond_index(0.6, 0.3).expect("pu_hydrogen_bond_index");
    assert!((hbi_eq.hbi - 2.0).abs() < 1e-12);
    assert!((hbi_eq.bonded_pct - (2.0 / 3.0) * 100.0).abs() < 1e-12);

    let hbi_k = pu_hydrogen_bond_index_with_ratio(0.7, 0.5, 1.4).expect("pu_hbi_with_ratio");
    assert!((hbi_k.hbi - 1.4).abs() < 1e-12);
    assert!((hbi_k.bonded_pct - 50.0).abs() < 1e-12);

    // 6. Beer-Lambert: A = 0.75, eps = 15000, b = 0.5 cm -> c = 0.75 / 7500 = 1e-4 M
    let conc = beer_lambert_conc(0.75, 15000.0, 0.5).expect("beer_lambert_conc");
    assert!((conc - 1e-4).abs() < 1e-12);
}

#[test]
fn test_nan_inf_inputs_do_not_panic() {
    let xs: Vec<f64> = (0..40).map(|i| 1600.0 + i as f64 * 2.0).collect();
    let mut ys = vec![0.1; 40];
    ys[10] = f64::NAN;
    ys[20] = f64::INFINITY;
    ys[30] = f64::NEG_INFINITY;

    let out_asls = asls_baseline(&ys, 1e5, 0.001, 10);
    assert_eq!(out_asls.len(), ys.len());

    let out_arpls = arpls_baseline(&ys, 1e5, 0.05, 20);
    assert_eq!(out_arpls.len(), ys.len());

    let cfg = DeconvConfig::default();
    let res = deconvolve_window(
        SpectrumKind::Ftir,
        &xs,
        &ys,
        YUnit::Absorbance,
        1600.0,
        1678.0,
        &cfg,
        SolventId::Cdcl3,
    );
    if let Ok(r) = res {
        assert!(r.r_squared.is_finite() || r.peaks.is_empty());
    }
}

#[test]
fn test_suppress_co2_band_ascending_and_descending() {
    let xs_asc: Vec<f64> = (400..=4000).step_by(10).map(|v| v as f64).collect();
    let ys_asc: Vec<f64> = xs_asc
        .iter()
        .map(|&x| {
            // Flat baseline 0.1 + synthetic CO2 spike centered at 2350 cm^-1
            0.1 + 1.2 * (-0.5 * ((x - 2350.0) / 15.0).powi(2)).exp()
        })
        .collect();

    let xs_desc: Vec<f64> = xs_asc.iter().copied().rev().collect();
    let ys_desc: Vec<f64> = ys_asc.iter().copied().rev().collect();

    let clean_asc = suppress_co2_band(&xs_asc, &ys_asc);
    let clean_desc = suppress_co2_band(&xs_desc, &ys_desc);

    let idx_2350_asc = xs_asc
        .iter()
        .position(|&x| (x - 2350.0).abs() < 1e-6)
        .expect("2350 index");
    assert!(
        (clean_asc[idx_2350_asc] - 0.1).abs() < 0.02,
        "CO2 spike not suppressed on ascending axis: {}",
        clean_asc[idx_2350_asc]
    );

    let clean_desc_rev: Vec<f64> = clean_desc.into_iter().rev().collect();
    for (i, (&a, &d)) in clean_asc.iter().zip(&clean_desc_rev).enumerate() {
        assert!(
            (a - d).abs() < 1e-12,
            "Ascending vs descending mismatch at i={i}: {a} vs {d}"
        );
    }
}
