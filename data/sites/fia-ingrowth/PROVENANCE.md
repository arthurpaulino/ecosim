# Six-Region USFS FIA Sapling Ingrowth Archive (VT/WV/SC/ME/MO/MS)

- **Source:** USDA Forest Service FIA DataMart (`https://apps.fs.usda.gov/fia/datamart/CSV/`, `PLOT`, `COND`, `TREE`, `SEEDLING`, `REF_SPECIES`), retrieved 6–7 Dec 2026 via `node scripts/data/fetch-fia-ingrowth.mjs`.
- **Terms & privacy:** US federal government works are generally not subject to copyright (17 U.S.C. § 105); confirm Forest Service terms before external redistribution. Public coordinates are fuzzed/swapped under 7 U.S.C. § 2276.
- **Weather:** NASA POWER daily records (2000–2025, one point per state); VT/WV/SC reuse `fia-trees`, ME (`45.47, -69.19`), MO (`37.77, -91.90`), MS (`32.57, -89.63`) retrieved 7 Dec 2026.
- **Files & SHA-256:**
  - `plots.csv` (4,555 undisturbed natural-origin plots, 3 consecutive visits): `9533f3bbb47e36e906a07a3891f56db53d1e5c8e51808a03a4a6ba050912108e`
  - `guilds.csv` (six-guild cohorts, entrants, seedlings): `6b2f0d6c2fde79ac99601b6462801702a5cde410240ee493eaf64e07fdd1b86d`
  - `nasa-power-me.csv`: `48f2fff951541bd7d8d7bc8a9c73bf564d7bc79077c8df207a71d70bd437ff8e`
  - `nasa-power-mo.csv`: `92b18836abfaaf33cacb5e0dc7f7e60b35d8e93b1af97314adac074313c23ed0`
  - `nasa-power-ms.csv`: `c0883455667491294ea53c466541f309dac75227805782313e903cecf2849811`
- **Measurement caveats:** Microplot saplings (2.54–12.69 cm DBH, 54 m² total) expand in discrete steps of ~185 stems ha⁻¹. Non-biological reconciliations (`RECONCILECD` 3, 4, 7, 8) are excluded, retaining biological ingrowth/through-growth (`1`, `2`). Seedlings (< 2.54 cm DBH; ≥ 30.5 cm hardwood, ≥ 15.2 cm conifer) have no recorded size.
- **Split log:** `FNV-1a(plot_id) % 2` (even = development, odd = held-out). VT (144/149), WV (134/161), SC (292/308) are development regions (their held-out plots were previously scored for total stem change in `fia-stands` and are not unseen). ME (876/830), MO (477/486), MS (330/368) are transfer regions frozen 7 Dec 2026 prior to inspection.
