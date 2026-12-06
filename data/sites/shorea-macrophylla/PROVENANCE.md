# Shorea macrophylla Progeny Trial (Central Kalimantan, Indonesia)

- **Tree growth (`pheno_raw.csv`):** Tani et al. (2023), Dryad doi:10.5061/dryad.kkwh70s8d / Zenodo `10048943` (companion article in *Frontiers in Plant Science*, 2023). **License:** CC0 1.0 Universal.
- **Meteorology (`nasa-power-daily.csv`):** NASA POWER Agroclimatology Daily API (MERRA-2 + CERES SYN1deg), 2006–2019 at `-0.678° S, 112.205° E` (US Government public domain).
- **Site & units:** PT. Sari Bumi Kusuma concession, Central Kalimantan (UTM 49S `X ≈ 634,139 m`, `Y ≈ 9,924,991 m`, ~316 m elev.), planted 2006 on a 3 × 6 m grid (940 trees, `Tree.code` 1..940). Columns: `X, Y` UTM 49S (m); `D1..D_12.5` DBH (cm); `H1..H_12.5` height (m); missing encoded as `n/a`.
- **Splits:**
  - `shorea-growth` (age 7→9, 2013–2014): deterministic parity split by `Tree.code` (even = development, odd = held-out; frozen before scoring held-out).
  - `shorea-spatial` (age 4→7, 2010–2012): southern block (`N = 368`), unseen spatial test.
