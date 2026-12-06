# Three-Region USFS FIA Single-Agent Disturbance Archive (VT/WV/SC)

- **Source:** USDA Forest Service FIA DataMart (`https://apps.fs.usda.gov/fia/datamart/CSV/`, `VT_`, `WV_`, `SC_` `PLOT`, `COND`, `TREE`, `REF_SPECIES`), retrieved 6 Dec 2026 via `node scripts/data/fetch-fia-stand-disturbances.mjs`.
- **Terms & privacy:** US federal government works are generally not subject to copyright (17 U.S.C. § 105); confirm Forest Service terms before external redistribution. Public coordinates are fuzzed/swapped under 7 U.S.C. § 2276.
- **Weather:** Reuses state NASA POWER daily records in `data/sites/fia-trees/nasa-power-{vt,wv,sc}.csv`.
- **Files & SHA-256:**
  - `events.csv` (430 strictly single-agent pairs, `INVYR` 2005–2025, `3–10 yr`: 120 fire [110 SC, 10 WV], 62 wind [54 SC, 8 WV], 248 harvest [151 SC, 44 VT, 53 WV]): `9fb41457be2722218993992e801e73db87fa2ef08b4a7072ddec41628a070bdc`
  - `cohorts.csv` (opening/closing six-guild cohorts): `2f96b665d95eae2f244066450cf53abaf073a0be8d35f7a979e9cef9a`
- **Data caveats:** FIA omits `CARBON_AG` on `STATUSCD = 3` cut stems, so `cut_agb_c_mg_ha` is zero and unused. VT has zero single-agent fire or wind plots in this archive.
- **Split log:** `FNV-1a(location_id) % 2` (even = development: 64 fire, 26 wind, 113 harvest; odd = held-out: 56 fire, 36 wind, 135 harvest). Frozen 6 Dec 2026 prior to held-out scoring; `development_ratio` baseline added on review 7 Dec 2026.
