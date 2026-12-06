# Restoration Planting Fixture (Dois Vizinhos, Paraná)

- **Site & heights:** Stolarski et al. (2018), *Ciência Florestal* 28(3):1217–1229, doi:10.5902/1980509833351 (open access). UTFPR farm, Dois Vizinhos (`25°41′37″ S, 53°06′07″ W`, ~500 m; dystroferric Red Latosol; Cfa climate, ~1,953 mm yr⁻¹ mean rainfall, frost at least every second year). Seven *Trema micranthum* mean heights in `plan.json` are Table 2 (also in `data/sites/dois-vizinhos/height.csv`).
- **Stated 12-month survival:** Gerber et al. (2023), *Ciência Rural* 53(7), doi:10.1590/0103-8478cr20220066, Table 1 (86.1% *T. micranthum* alive at 12 months; applied as a stated rate to all seven species in `plan.json`).
- **Weather (`weather.json`):** NASA POWER Agroclimatology Daily API (MERRA-2 + CERES SYN1deg), 3,653 days from 2010-12-01 (`node scripts/data/fetch-planting-weather.mjs -25.6936 -53.1019 -3 2010-12-01 10 data/restoration-planting/weather.json`, 7 Dec 2026). Grid mean rainfall is 1,581 mm yr⁻¹ (19% below the municipality gauge mean).
- **Files & SHA-256:**
  - `plan.json`: `1c602c96164fcceb3e1335e4ce6330548e54caa8a49d064f3a3c263c68aa1f8c`
  - `weather.json`: `c848b1bf3582ab5619408fe67f95e0e95d323a4fcf4c5704751f470498a7cfa3`
- **Field caveats:** Real plots received planting fertilizer, hydrogel, annual urea, mowing, herbicide, ant control, and replanting at 3, 5, 12, and 24 months (unmodeled here). The 0.6 m shallow-clay contrast and six-block design are synthetic planning contrasts; leaf curves come from Londrina nursery seedlings (Calzavara et al. 2019).
