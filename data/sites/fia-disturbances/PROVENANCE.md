# Northeastern US FIA Single-Agent Disturbance Archive (NJ/NH/MA/CT/MD)

- **Source:** USDA Forest Service FIA DataMart (`https://apps.fs.usda.gov/fia/datamart/CSV/`, `PLOT`, `COND`, `TREE`, `REF_SPECIES` for NJ, NH, MA, CT, MD), retrieved 6 Dec 2026 via `node scripts/data/fetch-fia-disturbances.mjs`.
- **Terms & privacy:** US federal government works are generally not subject to copyright (17 U.S.C. § 105); confirm Forest Service redistribution terms before external republishing. Public plot coordinates are fuzzed/swapped under 7 U.S.C. § 2276.
- **Weather:** Reuses Central NJ NASA POWER daily meteorology (`data/sites/fia-nj/nasa-power-daily.csv`, 2004–2025, public domain).
- **Files & SHA-256:**
  - `events.csv` (232 single-agent pairs, `INVYR >= 2005`, `3–12 yr`: 30 fire, 21 wind, 181 harvest): `9fd360fa42ab172c7b4b2ee383f74db5ac4ac9f909e723536f9a4d9e10fc5830`
  - `cohorts.csv` (opening/closing six-guild cohorts): `7cedce602693a9fe21d1fb09ea50ebde48818e7d7cc3a76669b67a8a8054ace0`
- **Split log:** Location-disjoint `FNV-1a(location_id) % 2` (even = development, odd = held-out; 16 fire, 7 wind, 93 harvest held-out). Held-out events were frozen prior to scoring; FIA records disturbance presence within the interval without exact calendar date.
