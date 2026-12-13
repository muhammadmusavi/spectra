#!/usr/bin/env python3
"""SPECTRA — Optional Python Scientific Bridge.

Provides optional interoperability with Python scientific libraries
(numpy, scipy, matplotlib, pybaselines, lmfit, scikit-learn) using
clean JSON-file I/O.

Usage:
    python3 sci_bridge.py --mode check
    python3 sci_bridge.py --mode baseline --input payload.json --output result.json
    python3 sci_bridge.py --mode fit --input payload.json --output result.json
    python3 sci_bridge.py --mode dsc_tga --input payload.json --output result.json
"""

from __future__ import annotations

import argparse
import importlib.metadata
import json
import sys
from typing import Any


PACKAGES = [
    "numpy",
    "scipy",
    "matplotlib",
    "pybaselines",
    "lmfit",
    "scikit-learn",
]


def get_installed_versions() -> dict[str, str | None]:
    versions: dict[str, str | None] = {}
    for pkg in PACKAGES:
        try:
            versions[pkg] = importlib.metadata.version(pkg)
        except importlib.metadata.PackageNotFoundError:
            versions[pkg] = None
    return versions


def write_result(result: dict[str, Any], output_path: str | None) -> None:
    text = json.dumps(result, indent=2)
    if output_path:
        with open(output_path, "w", encoding="utf-8") as f:
            f.write(text)
    else:
        print(text)


def load_payload(input_path: str | None) -> dict[str, Any]:
    if not input_path:
        raise ValueError("--input payload.json is required for this mode")
    with open(input_path, "r", encoding="utf-8") as f:
        return json.load(f)


def run_check() -> dict[str, Any]:
    versions = get_installed_versions()
    return {
        "ok": True,
        "mode": "check",
        "python": sys.version.split()[0],
        "packages": versions,
    }


def run_baseline(payload: dict[str, Any]) -> dict[str, Any]:
    try:
        import numpy as np
        from pybaselines import Baseline  # type: ignore
    except ImportError:
        return {
            "ok": False,
            "mode": "baseline",
            "error": "Optional package 'pybaselines' is not installed. Run: pip install pybaselines",
        }

    x = np.asarray(payload.get("x", []), dtype=float)
    y = np.asarray(payload.get("y", []), dtype=float)
    method = str(payload.get("method", "airpls")).lower()
    if len(x) < 5 or len(x) != len(y):
        return {
            "ok": False,
            "mode": "baseline",
            "error": "x and y must be non-empty arrays of equal length (>= 5).",
        }

    fitter = Baseline(x_data=x)
    if method == "airpls":
        lam = float(payload.get("lam", 1e6))
        baseline, _ = fitter.airpls(y, lam=lam)
    elif method == "asls":
        lam = float(payload.get("lam", 1e6))
        p = float(payload.get("p", 0.001))
        baseline, _ = fitter.asls(y, lam=lam, p=p)
    elif method == "modpoly":
        poly_order = int(payload.get("poly_order", 3))
        baseline, _ = fitter.modpoly(y, poly_order=poly_order)
    elif method == "snip":
        max_half_window = int(payload.get("max_half_window", 40))
        baseline, _ = fitter.snip(y, max_half_window=max_half_window)
    else:
        return {
            "ok": False,
            "mode": "baseline",
            "error": f"Unsupported baseline method '{method}'. Use airpls, asls, modpoly, or snip.",
        }

    corrected = y - baseline
    return {
        "ok": True,
        "mode": "baseline",
        "method": method,
        "baseline": baseline.tolist(),
        "corrected": corrected.tolist(),
    }


def run_fit(payload: dict[str, Any]) -> dict[str, Any]:
    try:
        import numpy as np
        from scipy.optimize import curve_fit
    except ImportError:
        return {
            "ok": False,
            "mode": "fit",
            "error": "Optional packages 'numpy' and 'scipy' are required. Run: pip install numpy scipy",
        }

    x = np.asarray(payload.get("x", []), dtype=float)
    y = np.asarray(payload.get("y", []), dtype=float)
    shape = str(payload.get("shape", "pseudo_voigt")).lower()
    centers_init = payload.get("centers", [])
    if len(x) < 6 or len(x) != len(y):
        return {
            "ok": False,
            "mode": "fit",
            "error": "x and y must be non-empty arrays of equal length (>= 6).",
        }
    if not centers_init:
        centers_init = [float(x[int(np.argmax(y))])]

    n_peaks = len(centers_init)
    x_span = float(np.max(x) - np.min(x))
    y_min = float(np.min(y))
    y_max = float(np.max(y))
    y_amp = max(y_max - y_min, 1e-6)
    default_fwhm = max(x_span * 0.08, 1e-3)

    is_voigt = shape not in ("gaussian", "lorentzian")
    stride = 4 if is_voigt else 3

    def single_peak(xv: Any, center: float, height: float, fwhm: float, eta: float) -> Any:
        dx = xv - center
        half = max(0.5 * fwhm, 1e-6)
        if shape == "gaussian":
            return height * np.exp(-4.0 * np.log(2.0) * (dx / max(fwhm, 1e-6)) ** 2)
        if shape == "lorentzian":
            return height / (1.0 + (dx / half) ** 2)
        lor = 1.0 / (1.0 + (dx / half) ** 2)
        gau = np.exp(-4.0 * np.log(2.0) * (dx / max(fwhm, 1e-6)) ** 2)
        return height * (eta * lor + (1.0 - eta) * gau)

    def model(xv: Any, *params: float) -> Any:
        b0 = params[0]
        b1 = params[1]
        res = b0 + b1 * (xv - x[0])
        for k in range(n_peaks):
            off = 2 + k * stride
            c, h, w = params[off : off + 3]
            eta = params[off + 3] if is_voigt else (0.0 if shape == "gaussian" else 1.0)
            res = res + single_peak(xv, c, h, w, eta)
        return res

    p0: list[float] = [y_min, 0.0]
    lb: list[float] = [-np.inf, -np.inf]
    ub: list[float] = [np.inf, np.inf]
    for c0 in centers_init:
        c0_f = float(c0)
        if is_voigt:
            p0.extend([c0_f, y_amp / max(n_peaks, 1), default_fwhm, 0.3])
            lb.extend([float(np.min(x)), 0.0, 1e-4, 0.0])
            ub.extend([float(np.max(x)), y_amp * 3.0, x_span * 2.0, 1.0])
        else:
            p0.extend([c0_f, y_amp / max(n_peaks, 1), default_fwhm])
            lb.extend([float(np.min(x)), 0.0, 1e-4])
            ub.extend([float(np.max(x)), y_amp * 3.0, x_span * 2.0])

    popt, _ = curve_fit(model, x, y, p0=p0, bounds=(lb, ub), maxfev=10000)
    y_fit = model(x, *popt)
    ss_res = float(np.sum((y - y_fit) ** 2))
    ss_tot = float(np.sum((y - np.mean(y)) ** 2))
    r2 = 1.0 - ss_res / ss_tot if ss_tot > 1e-15 else 1.0

    peaks = []
    for k in range(n_peaks):
        off = 2 + k * stride
        c, h, w = [float(v) for v in popt[off : off + 3]]
        eta = float(popt[off + 3]) if is_voigt else (0.0 if shape == "gaussian" else 1.0)
        peaks.append(
            {
                "center": c,
                "height": h,
                "fwhm": w,
                "eta": eta,
            }
        )

    return {
        "ok": True,
        "mode": "fit",
        "shape": shape,
        "baseline_b0": float(popt[0]),
        "baseline_b1": float(popt[1]),
        "peaks": peaks,
        "y_fit": y_fit.tolist(),
        "r2": r2,
    }


def run_dsc_tga(payload: dict[str, Any]) -> dict[str, Any]:
    try:
        import numpy as np
        from scipy.integrate import trapezoid
        from scipy.signal import savgol_filter
    except ImportError:
        return {
            "ok": False,
            "mode": "dsc_tga",
            "error": "Optional packages 'numpy' and 'scipy' are required. Run: pip install numpy scipy",
        }

    x = np.asarray(payload.get("x", []), dtype=float)
    y = np.asarray(payload.get("y", []), dtype=float)
    if len(x) < 7 or len(x) != len(y):
        return {
            "ok": False,
            "mode": "dsc_tga",
            "error": "x and y must be non-empty arrays of equal length (>= 7).",
        }

    window = int(payload.get("window", 9))
    if window % 2 == 0:
        window += 1
    window = min(window, len(x) if len(x) % 2 == 1 else len(x) - 1)
    window = max(window, 5)
    polyorder = min(int(payload.get("polyorder", 2)), window - 1)

    dx = float(np.median(np.diff(x)))
    if abs(dx) < 1e-12:
        dx = 1.0
    dtg = savgol_filter(y, window_length=window, polyorder=polyorder, deriv=1, delta=dx)
    area = float(trapezoid(y, x))

    return {
        "ok": True,
        "mode": "dsc_tga",
        "dtg": dtg.tolist(),
        "area": area,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="SPECTRA optional Python scientific bridge")
    parser.add_argument(
        "--mode",
        required=True,
        choices=["check", "baseline", "fit", "dsc_tga"],
        help="Bridge operation mode",
    )
    parser.add_argument("--input", default=None, help="Input JSON payload path")
    parser.add_argument("--output", default=None, help="Output JSON result path")
    args = parser.parse_args()

    try:
        if args.mode == "check":
            res = run_check()
        else:
            payload = load_payload(args.input)
            if args.mode == "baseline":
                res = run_baseline(payload)
            elif args.mode == "fit":
                res = run_fit(payload)
            else:
                res = run_dsc_tga(payload)
        write_result(res, args.output)
        return 0 if res.get("ok", False) else 1
    except Exception as exc:
        err = {"ok": False, "mode": args.mode, "error": str(exc)}
        write_result(err, args.output)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
