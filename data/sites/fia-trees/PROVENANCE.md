# Three-Region USFS FIA Individual-Tree Archive (VT/WV/SC)

- **Source:** USDA Forest Service FIA DataMart (`https://apps.fs.usda.gov/fia/datamart/CSV/`, `VT_`, `WV_`, `SC_` `PLOT`, `COND`, `TREE`), retrieved 6 Dec 2026 via `node scripts/data/fetch-fia-trees.mjs`.
- **Terms & privacy:** US federal government works are generally not subject to copyright (17 U.S.C. § 105); confirm Forest Service terms before external redistribution. Public coordinates are fuzzed/swapped under 7 U.S.C. § 2276.
- **Weather:** NASA POWER daily records (2000–2025, public domain) at state plot-centroid points: VT (`44.14° N, 72.60° W`), WV (`38.64° N, 80.17° W`), SC (`34.03° N, 81.06° W`).
- **Files & SHA-256:**
  - `plots.csv` (600 undisturbed natural-origin plots, 3 visits 3–10 yr apart, last ≤ 2025): `203fe9c8b94f9ced2d2941691d5d17d3a859a834e226a6b9eeba465466c8d1ee`
  - `trees.csv` (17,666 live stems ≥ 12.7 cm DBH at middle visit): `5ba1d26162a978375036a31d298b6264f9efff49521b134c1aa8f33994224b04`
  - `nasa-power-vt.csv`: `90384ecc448bed4acf30933e7304d5b0b93f812d6ddae9251513fa9b3b79949c`
  - `nasa-power-wv.csv`: `718b191142269813cb2b67873ca63ac0622e809a7c4fab93e9333df072aa4e83`
  - `nasa-power-sc.csv`: `52ff30ed1f57c03ab79f7bf84c6195a4330475ee19c73ba2706affe497c6dcd6`
- **Data caveats:** Excluding disturbed plots leaves background mortality only; saplings (< 12.7 cm DBH) are excluded.
- **Split log:** `FNV-1a(plot_id) % 2` taking first 100 plots per side per state (100 dev / 100 held-out × 3 states). Frozen 6 Dec 2026; v0.1.0 canopy/physiological upgrade calibrated on development plots only. Remaining unused eligible plots: ~400 SC, 93 VT, 96 WV.
