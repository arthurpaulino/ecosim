#import "../lib/data.typ": *

#let w_meadow = find-bench("meadow_7d")
#let w_court = find-bench("courtyard_july_7d")
#let w_water = find-bench("watershed_runoff_7d")
#let w_1000 = find-bench("restoration_1000_plants_7d")
#let w_2dc = find-bench("plantation_2d_crowns_1yr")
#let w_seas = find-bench("seasonal_full")
#let w_grid32 = find-bench("grid_32x32_96steps")
#let w_grid128 = find-bench("grid_128x128_96steps")
#let w_res = find-bench("forest_reserve_50yr")
#let peak_mb = bench.peak_rss_kib / 1024.0

= Engine Architecture, Biophysical Formulation, and Performance

EcoSim represents a terrestrial site as a coupled system of physical stocks and fluxes advanced on deterministic discrete clocks. Key symbols are defined inline on first use and gathered in Appendix A (@tbl-glossary), while v0.1.0 numerical defaults and exploratory heuristics are collected in Appendix B (@tbl-defaults).

== Multi-Scale Architecture, Conservation Ledger, and Provenance

=== Two-Tier Spatial Bridge
No single spatial abstraction fits both an urban courtyard and a 10,000 ha forest reserve. EcoSim therefore operates two plant tiers inside one scheduler and boundary-accounting core (@fig-arch):

- *Individual-plant tier (plots to multi-hectare sites; hourly to daily clocks):* Resolves stem coordinates, 3D building and terrain shadows, layered root-zone water, individual stomatal gas exchange, pipe-model sapwood respiration, and continuous clonal groundcover or surface mulch.
- *Cohort-landscape tier (100 to 100,000+ ha reserves; annual to multi-year clocks):* Aggregates same-age, same-species tree cohorts inside coarse grid cells (typically 1–25 ha), coupling multi-sublayer canopy competition, regional soil fertility, cellular wildfire spread, harvest prescriptions, and regeneration banks.

Practitioner actions enter both tiers as timestamped deterministic events (planting, enrichment, irrigation, soil amendment, mulching, pruning, building placement, low-fuel buffer clearing, selective thinning, and prescribed burning). Forking a run at any step $t$ clones full state and event history so parallel branches experience identical meteorology and random seeds.

#figure(
  image("../build/figures/fig1_architecture.svg", width: 100%),
  placement: top,
  caption: [Two-tier architecture and counterfactual forking in EcoSim. Individual-plant site physics (hourly–daily) and 10,000 ha reserve cohorts (annual) share one open-boundary conservation ledger ($< 10^(-9)$ per-tick C and H₂O; exact 0~mg elemental N) and support deterministic mid-run forking (`t_fork`) into provenance-tagged baseline and intervention branches.],
) <fig-arch>

=== Open-Boundary Conservation Laws
Living ecosystems are thermodynamically open: sunlight drives carbon uptake, rainfall leaves via evapotranspiration or drainage, and carbon exits through respiration, wildfire, or harvest. Over each step, every conserving process tracks net changes in on-site carbon ($Delta S_"C"$) and on-site water ($Delta S_"W"$, soil moisture plus intercepted canopy film when active):
$ Delta S_"C" &= "Assimilation" + "Imports" - ("Respiration" + "Fire") - "Harvest" - "Seed export" + epsilon_"C", \
  Delta S_"W" &= "Rain" + "Irrigation" - ("Soil evap." + "Canopy evap." + "Transpiration") \
  &quad - ("Drainage" + "Surface runoff" + "Roof runoff") + epsilon_"W". $
Here `Imports` covers added organic carbon (amendments, mulch, transplants, sown seeds), wildfire oxidation books alongside respiration, boundary overland outflow routes into `Drainage`, and `Surface runoff` records unadmitted rainfall (and, solely in standalone exponential-drydown tests, unresolved recession). Unmodeled trace carbon exports (dissolved organic carbon, methane, biogenic volatiles) are excluded from the v0.1.0 ledger and noted as scope limits in Section 5.1.

For any conserved ledger with per-tick residual $Delta B$, current on-site stock $S$, and cumulative inflows $sum |F_"in"|$ and outflows $sum |F_"out"|$, each conserving process tick must satisfy
$ |Delta B| <= 10^(-9) (1 + |S| + sum |F_"in"| + sum |F_"out"|), $
(while cumulative advance loops check finiteness and select downstream validation tests check looser $10^(-6)$ floors), alongside exact integer-milligram closure for tracked elemental nitrogen (0~mg residual) and exact integer counts for living stems and seed lots. Runtime read/write isolation (`WriteGuard`, preventing processes from mutating undeclared state) runs by default on external processes (`is_builtin() == false`) and across built-in processes in opt-in strict-guard tests (`with_strict_process_guards(true)`), while omitted from standard validation and production hot loops for throughput.

=== Epistemic Provenance Protocol
Applied simulators often display physical identities, site fits, and placeholder heuristics with equal authority. EcoSim separates two provenance layers: bundled species traits @wright2004glopnet @zanne2009gwdd @lavinsky2014euterpe @calzavara2019seedlings carry a four-tier literature evidence tag in `species_library`, while reported evaluation metrics are mapped to one of three claim classes via `ecosim::claim` and CLI scoreboard rules (a handful of fitted leaf- and crown-level transfer checks remain tagged _Computed_ by substring rule and are disclosed in Section 3.2):

- *Computed:* Follows from physical or biological equations conditional on weather and site description, accompanied by its measured field score (e.g., vapor pressure deficit, evapotranspiration, Beer–Lambert attenuation).
- *Calibrated:* Depends on parameters fitted to regional remeasurements or exploratory heuristic sensitivities (e.g., regional soil fertility, site-fitted wood allometry, pedotransfer organic retention). Uncalibrated heuristics carry explicit sensitivity brackets.
- *Stated:* Propagates an externally supplied rate, demographic probability, or management prescription (e.g., transferred survival probability, prescribed harvest fraction, or enrichment density), testing how supplied rules unfold under conserved accounting rather than forecasting the rate itself.

== Five Coupled Ecological Domains

Across both tiers, EcoSim organizes terrestrial biophysics into five coupled domains (numerical defaults and heuristic caveats appear in @tbl-defaults):

*Atmosphere, solar geometry, and canopy optics.* Sun position follows NOAA fractional-year solar equations @noaa_solar_eqns, cross-checked against NREL SPA @reda2004solar without atmospheric refraction, while air dryness uses FAO-56 vapor pressure deficit (VPD) equations @allen1998fao56. On sloped terrain or built sites, bounding-volume ray tracing computes direct-beam shadows and unobstructed sky-view fractions @steyn1980skyview @robinson2004urban. Canopy light interception supports uniform Beer–Lambert attenuation @monsi1953light, vertically layered gap columns @botkin1972jabowa @bugmann2001gap, and a non-scattering spherical _two-leaf sunlit/shaded canopy_ inspired by #cite(<spitters1986diffuse>, form: "prose") and #cite(<depury1997twoleaf>, form: "prose") (avoiding Jensen's-inequality bias from averaging saturating photosynthesis across one mean light level). Where lateral crown geometry matters, an optional 2D overlapping crown grid computes directional pixel shade @cescatti1997crown.

*Soil hydrology, dynamic quality, and nutrient cycling.* Root-zone moisture evolves across a shallow topsoil over a deeper subsoil. Optional `wet-weather` rainfall interception tracks LAI-proportional film storage and wet-surface evaporation across horizontal, two-leaf, and layered canopies before infiltration. Vertical drainage couples to optional roof-runoff routing, multi-direction downslope overland flow, and a TOPMODEL-inspired lateral interflow rule @beven1979topmodel @quinn1991flowpaths activating in the wettest 20% above 80% of layer field capacity (rather than strictly saturated Darcy flow). When dynamic `soil-quality` is active, active topsoil organic carbon ($"SOC"_"active"$, mol~C~m⁻²) boosts effective topsoil water-holding capacity $C_"eff"$ (water depth in meters, 1~mm = 1~L~m⁻²) through a pedotransfer relation @minasny2018organic @rawls2003organic @saxton2006soilwater:
$ C_"eff" = min(C_"min" + min(k_"om" dot "SOC"_"active", thin f_"max" dot d_0), thin 0.85 thin d_0), $
where $d_0$ is topsoil thickness (m), $C_"min" = theta_"fc,min" d_0$ is bare mineral field capacity (m), $k_"om" = 2.0 times 10^(-5)$~m~(mol~C~m⁻²)⁻¹ is extra storage depth per unit active carbon (matching the global meta-analytic available-water slope of #cite(<minasny2018organic>, form: "prose")), and $f_"max" = 0.06$~m³~m⁻³ caps volumetric organic boost @rawls2003organic (the outer $0.85 thin d_0$ ceiling is purely a peat-scale numerical safeguard). Permanent wilting point is fixed at $0.45 thin C_"eff"$ across textures (55% plant-available water fraction), mineral nitrogen is tracked as a single leachable pool without separating NH₄⁺ from NO₃⁻ or microbial immobilization @di2002nitrate, organic matter damps convective leaching across textures by up to 35% as an empirical aggregate-retention heuristic (paired with rapid gravitational drainage on coarse sand above an organic-matter-dependent retention floor), and litter/humus decay follows moisture-damped $Q_(10)$ kinetics @ferreira2014litter @sierra2015soil.

*Canopy physiology and water–energy exchange.* Gross leaf photosynthesis follows a saturating light-response curve @posada2009leaf modulated by peaked thermal sensitivity @kattge2007temperature and dry-air stomatal closure @medlyn2011stomata. Under the zero-intercept Medlyn approximation, rising VPD ($D$, kPa, floored at 0.5~kPa here) lowers internal-to-ambient CO₂ ratio ($c_i / c_a$, both µmol~mol⁻¹) via $c_i / c_a = g_1 / (g_1 + sqrt(D))$, where a larger species slope $g_1$ (kPa⁰·⁵) spends more water per unit carbon fixed; combining $c_i$ with the electron-transport-limited photorespiratory factor $(c_i - Gamma^*_(25))/(c_i + 2 Gamma^*_(25))$ at $Gamma^*_(25) = 42.75$~µmol~mol⁻¹ @bernacchi2001rubisco captures VPD suppression without full Farquhar $V_(c"max")$/$J_"max"$ kinetics or CO₂ fertilization. Diagnostic stomatal conductance to water vapor $g_s$ (mol~H₂O~m⁻²~s⁻¹) follows #cite(<medlyn2011stomata>, form: "prose"):
$ g_s = g_0 + 1.6 (1 + (beta g_1) / sqrt(D)) A_n / c_a, $
where $g_0$ is dark residual conductance, $1.6$ converts CO₂ to H₂O conductance via molecular diffusivity, $A_n$ is net assimilation (µmol~CO₂~m⁻²~s⁻¹), $D$ is VPD floored at 0.1~kPa, and $beta in [0, 1]$ is an FAO-56 root-weighted soil-moisture stress factor @jarvis1989rootuptake @simunek2009compensation (flat at 1.0 above 72.5% of field capacity, declining linearly to 0 at wilting). Net radiation $R_n$ partitions between canopy and soil @norman1995twosource @kustas1990soilheat to drive Penman–Monteith transpiration and soil evaporation @monteith1965evaporation @allen1998fao56, evaluating leaf biochemistry at air temperature ($T_"leaf" = T_"air"$) and damping bare-soil evaporation via a drying-crust resistance @sellers1992soilresistance, canopy shade, and organic mulch.

*Carbon allocation, phenology, and groundcover.* Individual-plant maintenance respiration applies fixed $Q_(10) = 2$ scaling, omitting thermal acclimation @atkin2003respiration, strictly to active water-conducting sapwood via pipe-model scaling with a universal Huber value of $3 times 10^(-4)$~m²~m⁻² @shinozaki1964pipe @mencuccini2019sapwood, sparing dead heartwood. Standing inventory biomass conversion from diameter and height follows #cite(<chave2014agb>, form: "prose") (`chave-2014-agb`), whereas dynamic individual stem growth maps wood mass to height through a saturating biomechanical curve, tissue expansion responds to turgor ($beta$), nitrogen, and carbohydrate reserves with sink-to-source downregulation @korner2015sink @litton2007carbon, and canopy phenology supports photoperiod, thermal dormancy, drought shedding, and tropical radiation-driven flushing @borchert2001photoperiod @saleska2016flush @wu2016amazon. Continuous clonal groundcover and decaying surface mulch update in time linear in grid cells, optional `crown-plasticity` modulates new apical height growth above opening lignified stems when crown light share drops below 0.65, and `physiological-mortality` exposes uncalibrated starvation, hydraulic, and frost hooks.

*Community dynamics, disturbance, and management.* At site scale, EcoSim tracks discrete seed dispersal, moisture- and density-gated germination, demographic survival @gerber2023survival, and habitat-graph fauna movement @nathan2008movement @pires2002movements. At reserve scale, the cohort tier integrates tallest-first cohorts across three canopy sublayers scaled by regional soil fertility @landsberg19973pg @scheller2007landis, using a fixed carbon-use efficiency $"CUE" = 0.47$ @waring1998nppgpp that omits stand-age and thermal CUE variation @delucia2007cue @collalti2019cue, coupled to a heuristic cellular wildfire automaton inspired by #cite(<rothermel1972fire>, form: "prose"), windthrow, silvicultural harvest, and understory regeneration banks.

== Desktop Performance, Reproducibility, and Interoperability

Interactive counterfactual planning breaks down if branching a site design takes minutes or requires a workstation GPU, and fast CPU execution lets researchers re-run the entire #{sb.summary.total_rows}-outcome empirical suite in minutes after any equation change. Decoupling the pure-Rust solver from 3D rendering keeps 7-day site runs to #{fmt(w_meadow.advance_ms.median, digits: 0)}–#{fmt(w_court.advance_ms.median, digits: 0)}~ms, advances 1,000 individual two-leaf trees across 1,024 cells for 7 hourly days in #{fmt(w_1000.advance_ms.median, digits: 0)}~ms (and 100 spatially mapped trees with 2D overlapping crowns for a full year in #{fmt(w_2dc.advance_ms.median, digits: 0)}~ms), steps a 50-year 10,000 ha cohort reserve in #{fmt(w_res.advance_ms.median / 1000.0, digits: 1)}~s, and peaks at *#{fmt(peak_mb, digits: 1)}~MiB* RAM across all nine benchmark workloads (@tbl-bench).

#figure(
  table(
    columns: (1.42fr, auto, auto, auto, auto, auto),
    align: (left, right, right, right, right, right),
    [*Benchmark Workload*], [*Cells*], [*Plants*], [*Steps*], [*Median \[min–max\] (ms)*], [*Throughput*],
    [Restoration meadow (7 d, hourly)], [#fmt-int(w_meadow.cells)], [#w_meadow.plants], [#fmt-int(w_meadow.steps)], [#fmt(w_meadow.advance_ms.median, digits: 2) \[#fmt(w_meadow.advance_ms.min, digits: 1)–#fmt(w_meadow.advance_ms.max, digits: 1)\]], [#fmt-int(w_meadow.plant_steps_per_sec / 1e3)k plant-steps/s],
    [Urban courtyard (7 d, 3D building shade)], [#fmt-int(w_court.cells)], [#w_court.plants], [#fmt-int(w_court.steps)], [#fmt(w_court.advance_ms.median, digits: 2) \[#fmt(w_court.advance_ms.min, digits: 1)–#fmt(w_court.advance_ms.max, digits: 1)\]], [#fmt-int(w_court.plant_steps_per_sec / 1e3)k plant-steps/s],
    [Sloped watershed (7 d, overland runoff)], [#fmt-int(w_water.cells)], [#w_water.plants], [#fmt-int(w_water.steps)], [#fmt(w_water.advance_ms.median, digits: 2) \[#fmt(w_water.advance_ms.min, digits: 1)–#fmt(w_water.advance_ms.max, digits: 1)\]], [#fmt-int(w_water.plant_steps_per_sec / 1e3)k plant-steps/s],
    [Dense restoration (7 d, 1,000 trees, hourly)], [#fmt-int(w_1000.cells)], [#fmt-int(w_1000.plants)], [#fmt-int(w_1000.steps)], [#fmt(w_1000.advance_ms.median, digits: 1) \[#fmt(w_1000.advance_ms.min, digits: 1)–#fmt(w_1000.advance_ms.max, digits: 1)\]], [#fmt-int(w_1000.plant_steps_per_sec / 1e3)k plant-steps/s],
    [Mapped plantation (1 yr, 2D crowns, daily)], [#fmt-int(w_2dc.cells)], [#fmt-int(w_2dc.plants)], [#fmt-int(w_2dc.steps)], [#fmt(w_2dc.advance_ms.median, digits: 1) \[#fmt(w_2dc.advance_ms.min, digits: 1)–#fmt(w_2dc.advance_ms.max, digits: 1)\]], [#fmt-int(w_2dc.plant_steps_per_sec / 1e3)k plant-steps/s],
    table.hline(stroke: 0.65pt + accent),
    [Full leap-year seasonal (366 d, hourly)], [#fmt-int(w_seas.cells)], [#w_seas.plants], [#fmt-int(w_seas.steps)], [#fmt(w_seas.advance_ms.median, digits: 2) \[#fmt(w_seas.advance_ms.min, digits: 1)–#fmt(w_seas.advance_ms.max, digits: 1)\]], [#fmt-int(w_seas.steps_per_sec / 1e3)k steps/s],
    [Soil-grid scaling: 32 × 32 (4 d, hourly)], [#fmt-int(w_grid32.cells)], [#w_grid32.plants], [#fmt-int(w_grid32.steps)], [#fmt(w_grid32.advance_ms.median, digits: 2) \[#fmt(w_grid32.advance_ms.min, digits: 2)–#fmt(w_grid32.advance_ms.max, digits: 2)\]], [#fmt(w_grid32.steps_per_sec / 1e3, digits: 1)k steps/s],
    [Soil-grid scaling: 128 × 128 (4 d, hourly)], [#fmt-int(w_grid128.cells)], [#w_grid128.plants], [#fmt-int(w_grid128.steps)], [#fmt(w_grid128.advance_ms.median, digits: 2) \[#fmt(w_grid128.advance_ms.min, digits: 2)–#fmt(w_grid128.advance_ms.max, digits: 2)\]], [#fmt(w_grid128.steps_per_sec / 1e3, digits: 1)k steps/s],
    table.hline(stroke: 0.65pt + accent),
    [10,000 ha reserve (50 yr, 4 ha/cell)], [#fmt-int(w_res.cells)], [cohorts], [#fmt-int(w_res.steps)], [#fmt-thousands(w_res.advance_ms.median, digits: 0) \[#fmt-thousands(w_res.advance_ms.min, digits: 0)–#fmt-thousands(w_res.advance_ms.max, digits: 0)\]], [#fmt(w_res.steps_per_sec, digits: 1) yr/s],
  ),
  caption: [CPU throughput across nine benchmark workloads grouped by site-scale plant runs (top), soil-grid/seasonal scaling (middle), and cohort reserve runs (bottom; `cargo bench --locked -p ecosim --bench living_forward`; 1 warmup + 5 timed repetitions; AMD Ryzen 7 5700U, Linux x86-64, `rustc 1.98.1`, optimized bench profile; Rayon multi-threading on cohorts, single-threaded at site scale; peak `VmHWM` *#{fmt(peak_mb, digits: 1)}~MiB*). The 50-year reserve benchmark runs `CohortSuccessionProcess` alone without wildfire, wind, terrain, or regeneration banks. Every repetition produces bit-identical SHA-256 hashes; 16× soil cells scale step time by #{fmt(w_grid128.advance_ms.median / w_grid32.advance_ms.median, digits: 1)}×.],
) <tbl-bench>

Three practical guarantees back this runtime footprint:
- *Same-target cryptographic replay:* On a given CPU architecture and compiler/math-library toolchain, stepping, rewinding, and forking produce bit-identical SHA-256 state hashes across the Rust library, CLI, agent sessions, and 3D Studio, with portable archives embedding input and source-file digests (cross-OS bit-identity across distinct `libm` implementations is not claimed).
- *Single-command offline reproduction:* Every validation score, scoreboard row, CPU benchmark, counterfactual trajectory, and figure in this paper reproduces offline (once Rust crates, Node.js, and Typst 0.15.1 are cached locally) via `scripts/reproduce-validation.sh` and `papers/01-foundations/scripts/build.sh`.
- *Direct GIS and weather import:* Real sites initialize in pure Rust from GeoJSON (WGS 84), KML/KMZ, or Esri Shapefile boundaries, GeoTIFF or Esri ASCII elevation rasters (with WGS 84, SIRGAS 2000, and UTM reprojection), local-metric DXF or GeoJSON contours, and EnergyPlus Weather (`.epw`) files.
