# SPECTRA v0.10.2

**Cross-Platform Native Desktop & Terminal Workbench for FTIR, ¹H NMR, ¹³C NMR & UV-Vis Spectroscopy and Polymer Chemistry**

[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Core-Pure%20Rust-orange.svg)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-blue.svg)](https://github.com/muhammadmusavi/spectra/releases)

SPECTRA is a fast, 100% offline, open-source spectroscopy workbench built in **Rust**. It ships **two native binaries from a single shared scientific core**:

| Binary | Interface | Footprint | Best For |
|--------|-----------|-----------|----------|
| **`spectra-gui`** | Native desktop app (`eframe`/`egui` + OpenGL) | ~4.6–9 MB compressed | Point-and-click lab workflows on Windows, macOS & Linux |
| **`spectra`** | Terminal TUI & scriptable CLI (`ratatui` + Kitty HD) | ~4.5 MB standalone | Keyboard-first analysis, SSH/headless servers & batch pipelines |

Optional **Python** (`numpy`, `scipy`, `matplotlib`) scripts are used only for 600 DPI Matplotlib PNG/PDF export and open-library downloading; **every numerical algorithm, binary parser, SVG exporter, and image digitizer runs natively in pure Rust with zero cloud dependencies**.

---

## Why SPECTRA? Comparison with Commercial & Open Tools

| Capability | SPECTRA v0.10 | OriginPro | Bruker OPUS / Thermo OMNIC | Mestrelab Mnova |
|------------|:------------:|:---------:|:--------------------------:|:---------------:|
| **Cost & License** | **Free / MIT Open-Source** | $$$$ Commercial | $$$$ Commercial | $$$$ Commercial |
| **Native Windows / macOS / Linux** | **All 3 (~5–9 MB archive)** | Windows only | Windows mostly | All 3 (heavy) |
| **Offline Privacy (Zero Telemetry / Dongles)** | **100% Offline** | License server/key | Hardware/license key | License server |
| **Multi-Peak Deconvolution (LM Pseudo-Voigt + SE)** | **Built-in** | Peak Analyzer Pro | Curve Fit module | GSD |
| **Kramers–Kronig ATR & Kubelka–Munk Optics** | **Built-in (configurable $n_2, \theta$)** | Manual / plugin | Advanced ATR module | — |
| **arPLS / AsLS / Rubberband + SNV + Derivatives** | **Built-in (unbiased)** | Built-in | Built-in | Built-in |
| **Single HQI ($r$ & $r^2$) + NNLS Mixture (1–3 comp.)** | **Built-in (multi-core)** | — | OMNIC Specta (add-on) | — |
| **Native `.spc`, Bruker OPUS `.0`, Thermo `.spa`, `.jdx`** | **Built-in (pure Rust)** | Partial / plugins | Vendor-specific | NMR-focused |
| **Polymer Lab (Conv., $M_n$, Tacticity, $F(\beta)$, HBI, Tauc)** | **Built-in (Tab 6)** | Custom formulas | Custom macros | Partial (NMR) |
| **NMR Fulmer 2010 Impurities + Relative Integrals** | **Built-in** | — | — | Built-in |
| **Scriptable Headless CLI + Terminal TUI** | **Built-in (`deconv`/`mix`/`convert`)** | Limited | Proprietary macros | Scripting |

### Where SPECTRA Excels — and Honest Scope Boundaries
- **Where SPECTRA stands out:** Instant startup, tiny standalone executables (<10 MB release zip), unified FTIR + ¹H/¹³C NMR + UV-Vis workflow in one app, built-in polymer chemistry calculators and Fulmer 2010 solvent/impurity tables out of the box, native reading of Bruker OPUS / Thermo SPA / Galactic SPC files without vendor conversion software, unbiased baseline & integration math, and full dual-layout (English + Persian ISIRI 9147) shortcut support.
- **Where commercial suites go further:** Commercial vendors license massive proprietary libraries (e.g., Wiley/Sadtler 300k+ IR spectra), OriginPro provides general-purpose non-spectroscopy statistics/3D plotting, and Mnova processes raw time-domain NMR FIDs (FFT, phasing, apodization) and 2D NMR (COSY/HSQC/HMBC). SPECTRA focuses on **1D processed FTIR, NMR, and UV-Vis analysis** using peer-reviewed open libraries plus your own lab's spectra.

---

## Mathematical & Physical Foundations

Every analytical engine in SPECTRA is implemented from scratch in pure Rust (`src/processing.rs`, `src/deconv.rs`, `src/matcher.rs`, `src/mixture.rs`, `src/digitize.rs`), verified by automated unit & mathematical validation tests (`cargo test`, `tests/math_validation.rs`) and SciPy cross-validation (`python3 python/validate_math.py`):

### Optional Python Scientific Bridge (`python/sci_bridge.py`)
Run `spectra py-check` (or `python3 python/sci_bridge.py --mode check`) to inspect installed optional Python scientific packages (`numpy`, `scipy`, `matplotlib`, `pybaselines`, `lmfit`, `scikit-learn`). `sci_bridge.py` also provides JSON-I/O modes (`baseline`, `fit`, `dsc_tga`) for optional external cross-checks without adding any Python runtime dependency to the core Rust binaries.

| Engine | Mathematical Method | Physical / Analytical Role |
|--------|--------------------|----------------------------|
| **Baseline Correction** | **AsLS** (Eilers & Boelens 2005) & **arPLS** (Baek et al., *Analyst* 2015) solved in $O(N)$ via symmetric pentadiagonal $LDL^T$ factorization of $(W + \lambda D_2^\top D_2)\mathbf{z} = W\mathbf{y}$; plus convex-hull **Rubberband** | Removes Mie/Christiansen scattering tilt and fluorescence drift while preserving **unbiased signed zero-mean noise** (optional `--clamp-zero` toggle) |
| **Smoothing & Derivatives** | **Savitzky–Golay** least-squares polynomial filters (5/9/15-pt smoothing; 7-pt 1st & 9/15-pt 2nd derivatives scaled by signed median $\Delta x$) | Suppresses random noise without distorting peak heights; resolves hidden overlapping shoulders via $d^2Y/dX^2$ |
| **Normalization** | Min–Max, **SNV** ($\tilde{y}=(y-\mu)/\sigma$), and trapezoidal **Area** ($\int\lvert y\rvert\,dx = 1$) | Eliminates film-thickness and path-length variation; SNV/Area report dimensionless `Intensity` |
| **ATR Optical Correction** | Unpolarized **Fresnel** reflectance ($r_s, r_p$) coupled with iterative **Kramers–Kronig** anomalous dispersion (Ohta & Ishida Maclaurin Cauchy principal value) + Harrick penetration depth $d_p(\tilde{\nu})$ | Corrects both $\lambda$-dependent ATR intensity distortion and 5–15 $\text{cm}^{-1}$ red-shift for configurable crystal ($n_1$: Diamond, ZnSe, Ge, Si), sample ($n_2$), and angle ($\theta$) with TIR critical-angle guard ($\theta_c = \arcsin(n_2/n_1)$) |
| **Diffuse Reflectance** | **Kubelka–Munk** remission transform $F(R) = \frac{(1-R)^2}{2R}$ | Converts DRIFTS and solid-powder UV-Vis diffuse reflectance (%R) into absorbance-proportional remission for Tauc analysis |
| **Peak Deconvolution** | Scale-invariant damped **Levenberg–Marquardt** nonlinear least squares with **exact analytical Jacobian** for **Pseudo-Voigt** ($H[\eta L + (1-\eta)G]$), Gaussian, and Lorentzian profiles + linear baseline | Resolves overlapping bands (e.g., PU H-bonded/free C=O, PMMA triads, Amide I) with 2nd-derivative shoulder seeding, ghost-peak pruning, exact analytical integrals, $R^2$/Adj-$R^2$/RMSE/$\chi^2_\nu$, and covariance standard errors ($\pm\text{SE}$) |
| **Library Matching (HQI)** | Zero-allocation single-pass Pearson correlation combining envelope ($r_{\text{abs}}$), 1st-derivative ($r_{\text{deriv}}$), and fingerprint region ($r_{\text{fp}}$) with CO₂ (`2280–2410 cm⁻¹`) and NMR solvent masking | Ranks built-in and local references in milliseconds with multi-core binary caching; toggles between **linear $r$** and **commercial OMNIC-style $r^2$** HQI |
| **Mixture Deconvolution** | 2-stage residual-screened **Lawson–Hanson NNLS** ($\min_{\mathbf{c}\ge 0} \|A\mathbf{c}-\mathbf{y}\|_2^2$) with L2-unbiased weight recovery and anti-overfitting gates | Identifies 2–3 component polymer blends, copolymers, and filled composites without falsely splitting pure spectra |
| **Quantitative Integration** | Local linear-baseline-corrected signed trapezoidal quadrature + Mnova-style relative reference scaling | Unbiased peak areas & proton ratios; auto-integrates non-solvent peaks and pushes ratios directly to Polymer Lab |
| **Polymer & UV-Vis Lab** | Beer–Lambert conversion $\text{Conv}=1-(A_{\text{rxn}}/A_{\text{ref}})_t/(A_{\text{rxn}}/A_{\text{ref}})_0$; end-group $DP_n/M_n$; Bernoullian persistence $\rho=2mr/[mr]$; Gregorio PVDF $F(\beta)=\frac{A_{840}}{1.26 A_{763}+A_{840}}$; PU $\text{Bonded\%}=\frac{\text{HBI}}{k_\varepsilon+\text{HBI}}$; **Tauc** $(\alpha h\nu)^{1/n}$ direct/indirect $E_g$ | Quantitative polymer microstructure, cure tracking, phase crystallinity, hydrogen bonding (with extinction ratio $k_\varepsilon$), and semiconductor band-gap determination |
| **Image Digitizer** | Pure-Rust **Viterbi dynamic programming** path tracer with median gridline suppression | Extracts calibrated 1D spectra from printed PNG/JPG/WebP plots completely offline |

*Internal X-Axis Invariant:* All parsers and generators store spectra in strictly ascending X order internally (`x[i] < x[i+1]`); IUPAC reversed display (`4000 → 400 cm⁻¹`, `14 → -0.5 ppm`) is applied strictly at render/export time.

---

## Screenshots

| Feature | Screenshot |
|---------|------------|
| FTIR HD Oscilloscope (Kitty) | ![FTIR HD](assets/ftir_hd.png) |
| UV-Vis HD (with Visible Rainbow Strip) | ![UV-Vis HD](assets/uvvis_hd.png) |
| NMR HD (`CDCl₃` & Impurity Markers) | ![NMR HD](assets/nmr_hd.png) |
| Publication Export (600 DPI ACS Style) | ![Export ACS](assets/export_acs.png) |

---

## 5-Minute Quick-Start

1. **Launch** — double-click **`spectra-gui`** (or run `spectra` in a terminal).
2. **Explore demos immediately** — click **Demos** (or press `d`). Nine labeled FTIR, ¹H NMR, ¹³C NMR, and UV-Vis reference spectra load with zero files needed. Click anywhere on the plot and read the **Inspector**.
3. **Open your own files** — click **Open** / **+ Overlay** (or `f`/`F`), or **drag & drop** `.spc`, Bruker OPUS `.0`/`.1`, Thermo `.spa`, JCAMP-DX `.jdx`/`.dx`, `.csv`/`.tsv`/`.txt`, or `.png`/`.jpg` scans directly onto the window.
4. **Process non-destructively** — toggle `%T ↔ Abs` (`a`), flatten tilted baselines with `arPLS` (`b`), apply ATR crystal or Kubelka–Munk optics (`A` / `O`), smooth (`m`), normalize (`w`), or inspect 1st/2nd derivatives (`t`).
5. **Analyze with the 8 Studios** — zoom into an overlapping band and open **Deconvolve** (`P`), identify unknowns/blends via **Match / Mix** (`M`), auto-integrate peaks via **Integrate** (`I`) and push to **Polymer Lab** (`6`), subtract matrices via **Math** (`o`), or reference shifts via **Calibrate X** (`X`).
6. **Save & Publish** — open **Save / Export** (`W` / `e`) to save processed CSV/JCAMP-DX, copy/export a full Markdown analytical report, or export a 600 DPI publication figure (native Rust SVG, PNG, or PDF — including dashed deconvolved sub-peaks!).

> All signal processing is **non-destructive**: raw instrument data remains untouched in memory until you explicitly save (`W`) or calibrate (`X`).

---

## Core Features

### 6 Interactive Tabs
| Key | Tab | Description |
|-----|-----|-------------|
| `1` | **FTIR** | `4000 → 400 cm⁻¹` (IUPAC reversed), `%T` / `Abs`, 120+ context-scored functional-group, polymer & mineral bands |
| `2` | **¹H NMR** | `14.0 → -0.5 ppm` (IUPAC reversed), automatic multiplet & $J$-coupling (Hz) readout, Fulmer solvent/impurity alerts |
| `3` | **¹³C NMR** | `220 → 0 ppm` (IUPAC reversed), residual ¹³C solvent markers & polymer backbone/tacticity shifts |
| `4` | **UV-Vis** | Ascending `190 → 900 nm` with live 380–750 nm visible rainbow strip, photon energy (eV), solution color & 67 chromophores |
| `5` | **Solvents** | Searchable Fulmer 2010 / Gottlieb 1997 ¹H & ¹³C NMR solvent/impurity database across 10 deuterated solvents |
| `6` | **Polymer Lab** | 5 specialized calculators: FTIR conversion, NMR $M_n/DP_n$, Tacticity & $\rho$, PVDF $F(\beta)$ / PU HBI ($k_\varepsilon$), UV-Vis Tauc & Beer–Lambert |

### Native Instrument Parsers (Zero External Dependencies)
- **Binary instrument formats** (auto-detected by magic bytes):
  - **Galactic / Thermo `.spc`** — SPCHDR/SUBHDR, explicit (`TXVALS`) or linear X, IEEE `f32`, scaled `i32`/`i16` Y, µm conversions.
  - **Bruker OPUS** (`.0`, `.1`, `.0000`, `.opus`) — block directory + `NPF`/`FXV`/`LXV`/`CSF`/`DXU` tags (`AB`/`TR`/`KM`/`RFC` priority over interferograms).
  - **Thermo Nicolet OMNIC `.spa`** — key-2 header + key-3 float32 spectrum extraction.
- **Text & standard formats**: Full IUPAC **JCAMP-DX** (`AFFN`, `PAC`, `SQZ`, `DIF`, `DUP`, `DIFDUP` with checkpoint dedup) and **Delimited CSV/TSV/TXT/DPT/ASC/XY** (multi-line headers, European decimal commas, Latin-1/Windows-1252).
- **Printed plot digitization**: Offline Viterbi DP tracer for `.png`/`.jpg`/`.webp`/`.bmp`.

### 8 Interactive Studios (Desktop Windows & TUI Modals)
- **Peak Deconvolution (`P`)** — Pseudo-Voigt/Gaussian/Lorentzian LM fitting, residual overlay, SEs, Markdown/CSV export.
- **Library Match & NNLS Mixture (`M`)** — Single-component HQI ($r$ and $r^2$ OMNIC toggle) + 1–3 component NNLS blend solver.
- **Quantitative Integration (`I`)** — Auto-integrate all non-solvent peaks, relative integrals, direct push to Polymer Lab.
- **Interactive Spectral Math (`o`)** — `A − k·B`, `A + k·B`, `A / (k·B)`, `Average`, baseline-invariant auto-optimal $k^*$.
- **ATR / Optics & Baseline Config (`O`)** — Crystal selection, $n_2$ presets (PTFE/PVDF/PE/PS/H₂O), $\theta$ presets, live $\theta_c$ & $d_p$, zero-clamp toggle.
- **X-Axis Calibration (`X`)** — One-click referencing to TMS, active solvent, H₂O, Polystyrene `1601.4 cm⁻¹`, or Holmium oxide.
- **Save & Publication Export (`W` / `e`)** — Processed CSV/JCAMP-DX, Markdown analytical report, and ACS/RSC/Everforest SVG/PNG/PDF figures with deconvolved sub-peaks.
- **Reference Library Manager (`D`)** — 9 verified open databases with installed-count detection, uninstall, and streaming progress bar.

---

## Installation & Quick Start

### Option 1: Prebuilt Binaries (Windows / macOS / Linux — Recommended)
Download the latest archive directly from **[GitHub Releases](https://github.com/muhammadmusavi/spectra/releases)**:
- **Windows:** `spectra-v0.9.0-x86_64-pc-windows-msvc.zip` → extract & run `spectra-gui.exe` (or `spectra.exe`)
- **macOS (Apple Silicon):** `spectra-v0.9.0-aarch64-apple-darwin.tar.gz`
- **Linux (`x86_64`):** `spectra-v0.9.0-x86_64-unknown-linux-gnu.tar.gz`

### Option 2: Build from Source
**Prerequisites:**
- **Rust** (stable, edition 2021) — [rustup.rs](https://rustup.rs)
- **Linux GUI build libraries** (only needed when building `spectra-gui` from source):
  - Arch / CachyOS: `sudo pacman -S --needed base-devel gtk3 libxkbcommon mesa wl-clipboard`
  - Debian / Ubuntu: `sudo apt install build-essential libgtk-3-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libgl1-mesa-dev pkg-config`
- **Python 3.10+** (`numpy`, `scipy`, `matplotlib`) — *optional, only for Matplotlib PNG/PDF export and `[D]` library downloads*

```bash
git clone https://github.com/muhammadmusavi/spectra.git
cd spectra

# 1) Terminal TUI & CLI (lightweight — 4 dependencies only)
cargo build --release --bin spectra

# 2) Native Desktop GUI (Windows / macOS / Linux)
cargo build --release --features gui --bin spectra-gui
```

### Quick Usage & Headless CLI Pipelines
```bash
# Desktop GUI / Terminal TUI
spectra-gui
spectra
spectra monomer.csv polymer.csv
spectra sample.spc                  # Galactic SPC, Bruker OPUS .0, Thermo .spa auto-detected
spectra ftir butane                 # Direct library lookup by compound name

# Scriptable headless pipelines
spectra deconv samples/pmma_polymer_ftir.csv --range 1650:1800 --peaks 2 -o exports/fit.csv
spectra mix polymer_blend.csv --components 3 --solvent cdcl3
spectra convert sample.0 -o clean.csv --atr diamond --atr-n 1.50 --atr-angle 45 --arpls --smooth 5
spectra export samples/mma_monomer_ftir.csv samples/pmma_polymer_ftir.csv \
  -o exports/fig1.svg --style acs --stacked --title "MMA vs PMMA"
spectra init-samples
```

---

## Open Reference Libraries (`[D]` Library Manager)

SPECTRA works completely offline out of the box with 280+ correlation bands, 63 solvent impurities, 39 polymer fingerprints, and 9 demo presets. To add ~3,500+ real experimental spectra (plus 58,000+ offline-searchable NMR compounds), open **Libraries (`D`)** or run `python/library_manager.py`:

| # | Database | Institution | Modality | Spectra | Size | License | Source / DOI |
|---|----------|-------------|----------|---------|------|---------|--------------|
| 1 | **NIST Chemistry WebBook (IR)** | NIST (USA) | FTIR | ~180 | ~5 MB | Standard Ref. Data | [webbook.nist.gov](https://webbook.nist.gov/chemistry/) |
| 2 | **FLOPP & FLOPP-e** | Univ. of Toronto | ATR-FTIR | 381 | ~11 MB | CC BY-NC 4.0 | [10.1021/acs.analchem.1c02549](https://doi.org/10.1021/acs.analchem.1c02549) · [Figshare 17070059](https://figshare.com/articles/dataset/17070059) |
| 3 | **PhotochemCAD + NIST UV-Vis** | NC State / OMLC / NIST | UV-Vis | ~189 | ~2 MB | Open Academic | [omlc.org/spectra/PhotochemCAD](https://omlc.org/spectra/PhotochemCAD/) |
| 4 | **RRUFF Infrared** | Univ. of Arizona | FTIR | ~937 | 14 MB | Open Access | [rruff.net](https://www.rruff.net/) |
| 5 | **Toffolo FTIR Library** | CENIEH (Spain) | Trans + ATR | ~150+ | 23 MB | CC BY 4.0 | [10.5281/zenodo.14170891](https://doi.org/10.5281/zenodo.14170891) |
| 6 | **INFRA-ART Reference Materials** | INOE 2000 (Romania) | ATR-FTIR | 1,085 | 39 MB | CC BY-NC 4.0 | [10.5281/zenodo.21993883](https://doi.org/10.5281/zenodo.21993883) |
| 7 | **MNHN Paris ATR-FTIR** | MNHN Paris (France) | ATR-FTIR | ~450+ | 48 MB | CC BY-NC-SA 4.0 | [10.5281/zenodo.10658337](https://doi.org/10.5281/zenodo.10658337) |
| 8 | **FTIR-Plastics** | TecNM Toluca / UAEMex | ATR-FTIR | 18 master | ~250 MB | CC BY 4.0 | [10.5281/zenodo.10736649](https://doi.org/10.5281/zenodo.10736649) |
| 9 | **nmrshiftdb2** | Univ. of Cologne | ¹H / ¹³C NMR | ~68 (+58k SDF) | 159 MB | ODbL | [nmrshiftdb2](https://nmrshiftdb.nmr.uni-koeln.de/) |

You can also index your own lab's spectra with `spectra fetch import <folder>` or query any of 58,000+ compounds offline with `spectra fetch nmr-search <name>`.

---

## Keyboard & Mouse Shortcuts (English & Persian Layouts Supported)

| Key / Mouse | Action |
|-------------|--------|
| `1`–`6` | Switch tabs (`FTIR` \| `¹H NMR` \| `¹³C NMR` \| `UV-Vis` \| `Solvents` \| `Polymer Lab`) |
| `←`/`→` or `h`/`l` | Move cursor (`Shift` = coarse jump) |
| Drag / Scroll / Right-click | Zoom / pan / reset zoom (`0` or `r`) |
| `a` / `b` / `m` / `w` / `t` | `%T↔Abs` / Baseline (`Rubberband`/`AsLS`/`arPLS`) / Smooth / Norm (`MinMax`/`SNV`/`Area`) / Derivative |
| `A` / `O` / `C` | Cycle ATR/KM optics / Optics & Baseline config / CO₂ suppression |
| `P` / `M` / `I` / `o` / `X` | Deconvolution / Library Match & NNLS / Integration / Spectral Math / X-Calibration studios |
| `W` / `e` / `D` / `?` | Save data & report / Publication Export / Library Manager / Help Guide |
| `f` / `F` / `/` / `d` | Open file / Append overlay / Global search (TUI) / Demo presets |
| `p` / `n` / `N` / `x` / `c` | Toggle peaks / Next & Prev peak / Pin peak / Copy assignment |
| `s` / `v` / `y` | Stacked layout / Kitty HD↔Braille (TUI) / Mouse Interactive↔Text-Select (TUI) |
| `S` / `i` | Cycle NMR reference solvent / Toggle NMR solvent markers |

*Persian keyboards (Linux XKB `ir` ISIRI 9147 & Windows Persian) automatically map to physical QWERTY shortcuts (`Ctrl+ز` quits cleanly), while free-text search/title boxes keep Persian input intact.*

---

## Scientific References & Disclaimer

### Key References
- **Eilers, P. H. C.; Boelens, H. F. M.** Baseline Correction with Asymmetric Least Squares Smoothing. *Leiden Univ. Med. Centre Report*, **2005**.
- **Baek, S.-J.; Park, A.; Ahn, Y.-J.; Choo, J.** Baseline correction using asymmetrically reweighted penalized least squares smoothing (arPLS). *Analyst* **2015**, *140*, 250–257.
- **Savitzky, A.; Golay, M. J. E.** Smoothing and Differentiation of Data by Simplified Least Squares Procedures. *Anal. Chem.* **1964**, *36*, 1627–1639.
- **Ohta, K.; Ishida, H.** Comparison Among Several Numerical Integration Methods for Kramers–Kronig Transformation. *Appl. Spectrosc.* **1988**, *42*, 952–957.
- **Lawson, C. L.; Hanson, R. J.** *Solving Least Squares Problems*; Prentice-Hall / SIAM, **1974** (NNLS).
- **De Frond, H.; Rubinovitz, R.; Rochman, C. M.** μATR-FTIR Spectral Libraries of Plastic Particles (FLOPP and FLOPP-e). *Anal. Chem.* **2021**, *93*, 15878–15885.
- **Fulmer, G. R. et al.** NMR Chemical Shifts of Trace Impurities. *Organometallics* **2010**, *29*, 2176–2179.
- **Gottlieb, H. E.; Kotlyar, V.; Nudelman, A.** *J. Org. Chem.* **1997**, *62*, 7512–7515.
- **Gregorio, R., Jr.; Cestari, M.** *J. Polym. Sci., Part B: Polym. Phys.* **1994**, *32*, 859–870.
- **Tauc, J.; Grigorovici, R.; Vancu, A.** *Phys. Status Solidi (b)* **1966**, *15*, 627–637.
- **Socrates, G.** *Infrared and Raman Characteristic Group Frequencies*, 3rd ed.; Wiley, **2001**.

### Scope & Scientific Limitations
- **Built-in `[Ref]` polymer spectra** are synthetic educational references generated from literature peak positions; use experimental `library/` spectra or your own instrument exports for definitive identification.
- **Image digitization** from PNG/JPG scans is for qualitative study and quick inspection; always use raw numeric instrument exports (`.spc`, `.spa`, OPUS `.0`, `.jdx`, `.csv`) for quantitative conversion, $M_n$, or band-gap analysis.
- **HQI & NNLS matching** provide ranked similarity hypotheses and spectral weight fractions (not calibrated mass percentages); always confirm structural assignments orthogonally.

---

## License

**MIT License** — Copyright (c) 2026 Muhammad Musavi. See [LICENSE](LICENSE).
