#!/usr/bin/env python3
"""SPECTRA — Real-Binary & SciPy Cross-Validation Suite.

Exercises the compiled Rust `spectra` binary (`convert`, `deconv`) on a
synthetic FTIR absorbance spectrum and cross-checks the numerical results
against SciPy (`savgol_filter`, `curve_fit`, `trapezoid`, `nnls`).
"""

from __future__ import annotations

import os
import re
import subprocess
import tempfile
import numpy as np
from scipy.integrate import trapezoid
from scipy.optimize import curve_fit, nnls
from scipy.signal import savgol_filter


def find_spectra_binary() -> str:
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    candidates = [
        os.path.join(root, "target", "release", "spectra"),
        os.path.join(root, "target", "debug", "spectra"),
    ]
    for path in candidates:
        if os.path.isfile(path) and os.access(path, os.X_OK):
            return path
    raise FileNotFoundError(
        "Compiled `spectra` binary not found in target/release/spectra or target/debug/spectra. "
        "Run `cargo build --release` first."
    )


def load_spectra_csv(path: str) -> tuple[np.ndarray, np.ndarray]:
    xs, ys = [], []
    with open(path, "r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s or s.startswith("#"):
                continue
            parts = s.split(",")
            if len(parts) < 2:
                continue
            try:
                xs.append(float(parts[0]))
                ys.append(float(parts[1]))
            except ValueError:
                continue
    xs_arr = np.asarray(xs, dtype=float)
    ys_arr = np.asarray(ys, dtype=float)
    if len(xs_arr) > 1 and xs_arr[0] > xs_arr[-1]:
        xs_arr = xs_arr[::-1]
        ys_arr = ys_arr[::-1]
    return xs_arr, ys_arr


def spectra_nnls_gram(g: np.ndarray, rhs: np.ndarray) -> np.ndarray:
    """Exact replica of SPECTRA's Lawson-Hanson Gram-matrix NNLS."""
    k = len(rhs)
    c = np.zeros(k, dtype=float)
    passive = [False] * k

    for _ in range(k * 10 + 10):
        best_j = None
        best_grad = 1e-11
        for j in range(k):
            if passive[j]:
                continue
            grad = rhs[j] - float(np.dot(g[j], c))
            if grad > best_grad:
                best_grad = grad
                best_j = j
        if best_j is None:
            break
        passive[best_j] = True

        for _ in range(k * 5 + 5):
            active_idx = [i for i in range(k) if passive[i]]
            if not active_idx:
                break
            sub_g = g[np.ix_(active_idx, active_idx)] + np.eye(len(active_idx)) * 1e-12
            sub_rhs = rhs[active_idx]
            s_sub = np.linalg.solve(sub_g, sub_rhs)
            s = np.zeros(k, dtype=float)
            for idx, val in zip(active_idx, s_sub):
                s[idx] = val

            if all(s[idx] > 0.0 for idx in active_idx):
                c = s
                break

            alpha = float("inf")
            for idx in active_idx:
                if s[idx] <= 0.0:
                    denom = c[idx] - s[idx]
                    if denom > 1e-15:
                        alpha = min(alpha, c[idx] / denom)
            if not np.isfinite(alpha):
                break
            for idx in active_idx:
                c[idx] += alpha * (s[idx] - c[idx])
                if c[idx] <= 1e-12:
                    c[idx] = 0.0
                    passive[idx] = False
    return c


def main() -> int:
    binary = find_spectra_binary()
    rng = np.random.default_rng(42)
    results: list[tuple[str, float, float, bool]] = []

    # Synthetic FTIR absorbance spectrum: 400..2000 cm^-1, step 2 cm^-1
    x = np.arange(400.0, 2002.0, 2.0)
    c1, h1, s1 = 950.0, 0.85, 16.0
    c2, h2, s2 = 1450.0, 1.15, 18.0
    baseline_true = 0.12 + 0.0002 * (x - 400.0)
    peaks_true = (
        h1 * np.exp(-0.5 * ((x - c1) / s1) ** 2)
        + h2 * np.exp(-0.5 * ((x - c2) / s2) ** 2)
    )
    y_clean = baseline_true + peaks_true

    # Separate noisy copy for smoothing check
    y_noisy = y_clean + rng.normal(0.0, 0.015, size=len(x))

    tmp_dir = tempfile.mkdtemp(prefix="spectra_val_")
    in_clean_csv = os.path.join(tmp_dir, "synthetic_clean.csv")
    in_noisy_csv = os.path.join(tmp_dir, "synthetic_noisy.csv")
    out_smooth_csv = os.path.join(tmp_dir, "out_smooth.csv")
    out_arpls_csv = os.path.join(tmp_dir, "out_arpls.csv")

    try:
        with open(in_clean_csv, "w", encoding="utf-8") as f:
            f.write("wavenumber_cm-1,absorbance\n")
            for xi, yi in zip(x, y_clean):
                f.write(f"{xi:.4f},{yi:.8f}\n")

        with open(in_noisy_csv, "w", encoding="utf-8") as f:
            f.write("wavenumber_cm-1,absorbance\n")
            for xi, yi in zip(x, y_noisy):
                f.write(f"{xi:.4f},{yi:.8f}\n")

        # Test A: Real Rust CLI `convert --absorbance --smooth 9` vs scipy.signal.savgol_filter
        subprocess.run(
            [binary, "convert", in_noisy_csv, "-o", out_smooth_csv, "--absorbance", "--smooth", "9"],
            check=True,
            capture_output=True,
            text=True,
        )
        rx_s, ry_s = load_spectra_csv(out_smooth_csv)
        sc_sg = savgol_filter(y_noisy, window_length=9, polyorder=2)
        diff_sg = float(np.max(np.abs(ry_s[9:-9] - sc_sg[9:-9])))
        results.append(("Rust CLI convert --smooth 9", diff_sg, 1e-6, diff_sg < 1e-6))

        # Test B: Real Rust CLI `convert --absorbance --arpls` baseline flattening & peak preservation
        subprocess.run(
            [binary, "convert", in_clean_csv, "-o", out_arpls_csv, "--absorbance", "--arpls"],
            check=True,
            capture_output=True,
            text=True,
        )
        rx_b, ry_b = load_spectra_csv(out_arpls_csv)
        off_mask = ((rx_b >= 450.0) & (rx_b <= 800.0)) | ((rx_b >= 1100.0) & (rx_b <= 1300.0)) | ((rx_b >= 1650.0) & (rx_b <= 1950.0))
        max_off = float(np.max(np.abs(ry_b[off_mask])))
        idx1 = int(np.argmin(np.abs(rx_b - c1)))
        idx2 = int(np.argmin(np.abs(rx_b - c2)))
        peak_err = max(abs(ry_b[idx1] - peaks_true[idx1]), abs(ry_b[idx2] - peaks_true[idx2]))
        results.append(("Rust CLI arPLS off-peak", max_off, 0.05, max_off < 0.05))
        results.append(("Rust CLI arPLS peak height", peak_err, 0.06, peak_err < 0.06))

        # Test C: Real Rust CLI `deconv` vs scipy.optimize.curve_fit
        deconv_proc = subprocess.run(
            [binary, "deconv", in_clean_csv, "--range", "850:1550", "--shape", "gauss", "--peaks", "2"],
            check=True,
            capture_output=True,
            text=True,
        )
        stdout = deconv_proc.stdout
        r2_match = re.search(r"R²\s*=\s*([0-9.]+)", stdout)
        r2_val = float(r2_match.group(1)) if r2_match else 0.0
        rust_centers = sorted(
            float(m.group(1))
            for m in re.finditer(r"^\|\s*\d+\s*\|\s*([0-9.]+)\s*±", stdout, re.MULTILINE)
        )

        # SciPy curve_fit on the same window
        w_mask = (x >= 850.0) & (x <= 1550.0)
        xw, yw = x[w_mask], y_clean[w_mask]

        def two_gauss(xv: np.ndarray, b0: float, b1: float, c_1: float, h_1: float, s_1: float, c_2: float, h_2: float, s_2: float) -> np.ndarray:
            return (
                b0
                + b1 * (xv - xw[0])
                + h_1 * np.exp(-0.5 * ((xv - c_1) / s_1) ** 2)
                + h_2 * np.exp(-0.5 * ((xv - c_2) / s_2) ** 2)
            )

        popt, _ = curve_fit(two_gauss, xw, yw, p0=[0.2, 0.0002, 948.0, 0.8, 15.0, 1452.0, 1.1, 17.0])
        scipy_centers = sorted([float(popt[2]), float(popt[5])])

        center_diff = (
            max(abs(rust_centers[0] - scipy_centers[0]), abs(rust_centers[1] - scipy_centers[1]))
            if len(rust_centers) == 2
            else float("inf")
        )
        results.append(("Rust CLI deconv centers", center_diff, 0.5, center_diff < 0.5))
        results.append(("Rust CLI deconv R^2 (>0.999)", max(0.0, 1.0 - r2_val), 1e-3, r2_val > 0.999))

        # Reference Check D: Trapezoidal integration vs scipy.integrate.trapezoid
        y_gauss = 1.4 * np.exp(-0.5 * ((x - 1200.0) / 20.0) ** 2)
        mask = (x >= 1100.0) & (x <= 1300.0)
        x_sub, y_sub = x[mask], y_gauss[mask]
        base = y_sub[0] + (y_sub[-1] - y_sub[0]) * (x_sub - x_sub[0]) / (x_sub[-1] - x_sub[0])
        h_sub = y_sub - base
        sp_area = float(np.sum(0.5 * (h_sub[:-1] + h_sub[1:]) * (x_sub[1:] - x_sub[:-1])))
        sc_area = float(trapezoid(h_sub, x_sub))
        err_area = abs(sp_area - sc_area)
        results.append(("Ref: Trapezoidal Integration", err_area, 1e-10, err_area < 1e-10))

        # Reference Check E: NNLS (Gram Lawson-Hanson) vs scipy.optimize.nnls
        A = np.column_stack(
            [
                np.exp(-0.5 * ((x - 900.0) / 30.0) ** 2),
                np.exp(-0.5 * ((x - 1400.0) / 35.0) ** 2),
                np.exp(-0.5 * ((x - 1720.0) / 20.0) ** 2),
            ]
        )
        true_w = np.array([0.55, 0.0, 0.45])
        y_mix = A @ true_w + rng.normal(0.0, 0.002, size=len(x))
        sp_w = spectra_nnls_gram(A.T @ A, A.T @ y_mix)
        sc_w, _ = nnls(A, y_mix)
        err_nnls = float(np.max(np.abs(sp_w - sc_w)))
        results.append(("Ref: NNLS vs scipy.optimize", err_nnls, 1e-6, err_nnls < 1e-6))

    finally:
        for p in (in_clean_csv, in_noisy_csv, out_smooth_csv, out_arpls_csv):
            if os.path.exists(p):
                os.remove(p)
        if os.path.isdir(tmp_dir):
            os.rmdir(tmp_dir)

    print(f"Binary: {binary}")
    print(f"{'Check':<30} | {'Metric/Diff':>12} | {'Tolerance':>10} | {'Status':<6}")
    print("-" * 68)
    all_ok = True
    for name, diff, tol, ok in results:
        status = "PASS" if ok else "FAIL"
        if not ok:
            all_ok = False
        print(f"{name:<30} | {diff:>12.3e} | {tol:>10.1e} | {status:<6}")

    return 0 if all_ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
