# Forest of Seu Nico Dynamics Plot (Viçosa, Minas Gerais)

- **Source:** Gastauer, Leyh & Meira-Neto (2015), *Biodiversity Data Journal* 3:e5425, doi:10.3897/BDJ.3.e5425 (**CC BY 4.0**); dataset doi:10.15468/4ckfsb (**CC0 1.0**). Retrieved 7 Dec 2026 from GBIF (`https://orphans.gbif.org/BR/3e95aa8e-a40c-4d34-ad11-7560484f1ff9.zip`, SHA-256 `d4b8e95f57b32f07056c9347646dbe43b41d3daca3e0761d5dc8503f30b1681b`) via `node scripts/data/fetch-seu-nico.mjs`.
- **Site:** Bom Sucesso Farm, Viçosa, MG (`20.795–20.798° S, 42.845–42.849° W`, old-growth seasonal semideciduous forest, 100 × 100 m north-facing slope, 100 subplots of 10 × 10 m, ~1,200 mm yr⁻¹ rain, 19.4 °C mean).
- **Files & SHA-256:**
  - `trees.csv` (2,868 trees ≥ 10 cm CBH across 2000/2001 and 2009/2010 censuses; 2,143 measured in both, 220 taxa): `6f92705e05d45f32676b6abf422df11e1894c7cdd6b106d3222bf5934773b612`
  - `subplots.csv` (100 subplots in 2010: hemispherical photo openness, effective LAI, Gap Light Analyzer radiation, 15 soil chemistry fields): `59ff347c4379046aa9cc28cc5ed9ccfed06816c78e5f4ae4badc6b68406f578c`
- **Field & measurement caveats:**
  - First census date in archive is `2001-11-01` vs. Oct 2000–Mar 2001 in paper (8.2 vs. ~9 yr interval); individual tree dates are unrecorded.
  - Trees have subplot IDs only, no within-subplot coordinates; supplement 1 (`biodiversity_data_journal-3-e5425-s001.txt`, SHA-256 `1a4597cbc8ad3b2c098358b9e608a1a77b91c2bf3eaad5676438457ad9a1d9e9c`) gives grid vertices without a subplot-ID key.
  - Two trees have swapped subplot light/soil metadata (`FSN_3696` in 075 carries 074 values; `FSN_3697` the reverse).
  - Heights are visual estimates; hemispherical photos at 1 m (0–60° zenith) sample neighboring crowns up to ~35 m away and include woody occlusion/clumping, whereas effective LAI is optical rather than true one-sided LAI.
- **Split log:** Subplots `001–050` = development (scored 7 Dec 2026 under `seu-nico-light`), `051–100` = held-out (left unread for future 3D multi-cell crown optics). Tree growth census remains untouched.
