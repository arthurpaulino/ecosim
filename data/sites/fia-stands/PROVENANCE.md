# Three-Region USFS FIA Undisturbed Stand Archive (VT/WV/SC)

- **Source:** USDA Forest Service FIA DataMart (`https://apps.fs.usda.gov/fia/datamart/CSV/`, `VT_`, `WV_`, `SC_` `PLOT`, `COND`, `TREE`, `REF_SPECIES`), retrieved 6 Dec 2026 via `node scripts/data/fetch-fia-stands.mjs`.
- **Terms & privacy:** US federal government works are generally not subject to copyright (17 U.S.C. § 105); confirm Forest Service terms before external redistribution. Public coordinates are fuzzed/swapped under 7 U.S.C. § 2276.
- **Weather:** Reuses state NASA POWER daily records in `data/sites/fia-trees/nasa-power-{vt,wv,sc}.csv`.
- **Files & SHA-256:**
  - `plots.csv` (1,188 undisturbed natural-origin plots, 3 consecutive visits 3–10 yr apart, last ≤ 2025): `df2eaa8ffca2ab7e97eb1cef735d262680c4145a18714edcae9bbc31bb24779c`
  - `cohorts.csv` (six-guild cohorts at visits 1 and 2): `21294206774da4d0e2793d64f8192e88afaf312565194f10cba4c6731b1a1ef4`
- **Split log:** `FNV-1a(plot_id) % 2`: VT 144 dev / 149 held-out (49 disjoint from `fia-trees`), WV 134 dev / 161 held-out (61 disjoint), SC 292 dev / 308 held-out (211 disjoint). Frozen 6 Dec 2026 before scoring held-out plots; 297 held-out plots overlap `fia-trees` (tree-level DBH only; stand biomass was unread).
