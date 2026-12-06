# New Jersey USFS FIA Repeat Inventory Archive

- **Source:** USDA Forest Service FIA DataMart (`https://apps.fs.usda.gov/fia/datamart/CSV/`, `NJ_PLOT`, `NJ_COND`, `NJ_TREE`, `REF_SPECIES`), retrieved 6 Dec 2026 via `node scripts/data/fetch-fia-inventory.mjs`.
- **Terms & privacy:** US federal government works are generally not subject to copyright (17 U.S.C. § 105); Forest Service webpage terms were unreachable on review (HTTP 403) and should be verified before external redistribution. Public coordinates are fuzzed/swapped under 7 U.S.C. § 2276.
- **Weather (`nasa-power-daily.csv`):** NASA POWER Agroclimatology Daily API (MERRA-2 + CERES SYN1deg), 2004–2025 at `39.95° N, 74.55° W` (public domain).
- **Files & SHA-256:**
  - `plots.csv` (313 single-condition pairs, `INVYR >= 2005`, `3–12 yr`: 226 undisturbed, 25 fire, 3 harvest, 59 other): `1af9bca174c276b26f3e9b6fb5a551fe0c2538c733c8b1a531a3e9d855230cef`
  - `cohorts.csv` (opening/closing six-guild summaries): `e1f619f13fb8be0a7b524045e8e972f141ce9a353a1316c49eedec5301ca2a3c`
  - `disturbances.csv` (42 fire/wind/harvest pairs): `27334a67c3bb055c5ee51e00728d94bba9ca9087ec0f46b05d91d1472ab7215f`
  - `nasa-power-daily.csv`: `98c76c6c631e346dbf1a14950d6d02d41129f78d5be240bc8351fa67ac696b68`
- **Split log:** Location-disjoint `FNV-1a(location_id) % 2` on the 226 undisturbed plots: 105 development (used in cohort clock revisions), 121 held-out (scored once under the initial clock, retained as reference under `cohort-landscape-clock`).
