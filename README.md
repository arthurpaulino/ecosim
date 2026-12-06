<p align="center">
  <img src="frontend/godot/icon.png" width="120" alt="EcoSim Studio" />
</p>

<h1 align="center">EcoSim</h1>

<p align="center">
  <strong>Deterministic terrestrial ecosystem simulation for ecological restoration, forest stewardship, landscape architecture, and urban design.</strong>
</p>

<p align="center">
  <a href="papers/01-foundations/ecosim-foundations.pdf"><img src="https://img.shields.io/badge/paper-Foundations%20(PDF)-1b5436.svg" alt="Foundations Paper (PDF)" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg" alt="License: MIT OR Apache-2.0" /></a>
</p>

EcoSim lets practitioners and researchers model how living landscapes grow, compete for light and water, and respond to management over days to decades.

It pairs a lightweight 3D desktop app (**EcoSim Studio**) with a pure-Rust biophysical engine (`ecosim`) and headless CLI (`nature`). Everything runs fast on ordinary desktop CPUs.

---

## Why EcoSim?

Most 3D landscape tools animate trees without biology, while most ecological models live inside brittle scripts. EcoSim combines interactive 3D editing with a mass-conserving simulation core:

- **Biophysics first:** Canopy light competition, soil hydrology, topographic runoff, transpiration, carbon allocation, and disturbance dynamics drive growth instead of scripted animations.
- **Counterfactual branching:** Fork any running site mid-stream to compare species mixes, soil amendments, irrigation, pruning, buildings, or firebreaks side by side.
- **Conservation and determinism:** Carbon and water budgets close per tick within `1e-9` relative tolerance (with exact 0 mg elemental nitrogen closure) across forward runs, rewinds, and branches, with reproducible same-target hashes.
- **Low compute footprint:** A 7-day hourly meadow run finishes in ~7 ms, 1,000 individual trees over 7 hourly days finish in ~152 ms, and the full 9-workload benchmark suite peaks under 30 MiB of RAM.

---

## Get EcoSim

GitHub Actions release workflows are configured to publish prebuilt binaries for **EcoSim Studio** and the headless **`nature`** CLI on the **Releases** page for **Linux, Windows, and macOS** (with `SHA256SUMS.txt`) on tagged releases.

Once a tagged release is published, download the archive for your OS, extract it, and launch it directly with no Rust or Godot installation required (or build directly from source below).

---

## Ways to Use EcoSim

### 1. EcoSim Studio (3D Desktop Application)

A CAD-inspired workspace built for land stewardship and landscape design:

- **Every scale:** Work across starter sites or custom parcels, from sub-hectare restoration plots and urban courtyards to agroforestry blocks, watersheds, and `10,000 ha` forest reserves.
- **Site imports:** Load boundaries (GeoJSON, KML/KMZ, Shapefile), terrain elevations and contours (GeoTIFF, Esri ASCII, DXF), and climate data (EnergyPlus `.epw`, CSV, JSON), or sculpt terrain, soil quality, and forest composition directly in 3D.
- **Live interventions and timelines:** Plant individually or in patterns, amend soil organic matter, mow or mulch, schedule irrigation, prune crowns, cut firebreaks, selectively thin, place buildings, and compare parallel scenarios in the Timeline Studio.
- **Plans, overlays, and exports:** Switch from 3D perspective to exact `-90°` North-up orthographic planting plans; inspect water, soil quality, light, health, biomass, and fuel overlays; plot Baseline vs. Branch charts; and export CSV series or Markdown Planting BOM reports.

<table>
  <tr>
    <td align="center" width="50%">
      <img src="assets/screenshots/studio-urban-plaza.png" alt="EcoSim Studio: Urban Avenue and Public Plaza with 3D building shadows and live trees" />
      <br />
      <sub><em>Site scale:</em> 3D multi-story building shadows, live street trees, biophysical overlays, and timeline controls.</sub>
    </td>
    <td align="center" width="50%">
      <img src="assets/screenshots/studio-forest-reserve.png" alt="EcoSim Studio: 10,000 ha Atlantic Forest Reserve with biomass overlay, firebreak, thinning, and Baseline vs Branch charts" />
      <br />
      <sub><em>Reserve scale (10,000 ha):</em> Stand biomass overlay with a mid-run firebreak corridor, selective thinning, and Baseline vs. Branch charts.</sub>
    </td>
  </tr>
</table>

### 2. Headless CLI (`nature`)

`nature` runs deterministic simulations, management schedules, counterfactual branches, GIS/weather imports, and empirical validation directly from the terminal.

For example, `nature manage` applies a JSON intervention schedule ([`data/sowing.json`](data/sowing.json), sowing 20 bean seeds and later collecting 3) to a site scenario ([`data/living.json`](data/living.json)), saves a deterministic replay archive (`sown.archive`), and prints provenance classes, SHA-256 hashes, water/carbon/seed conservation residuals, and plant-by-plant outcomes:

```
$ nature manage data/living.json data/sowing.json sown.archive
Computed water, light, fluxes and balances. Calibrated plant dimensions and stocks unless stated by the plan. Stated times, identifiers, populations, reproduction and management.
living-garden (experimental scenario-level leaf response) at 1719532800
manifest a181fe40931da52e43a10236f39d3ff18274228b292fe5ecba551d6195f7617a
state 03c4f1ea9d4db62111e4549776d40b5d0deba2fbea0dfe3fe93490ac2992a88f
water m³: rain 0.300000, irrigation 0.015000, transpiration 0.115000, drainage 0.000000, residual -1.277e-15
carbon mol C: assimilation 9.583333, respiration 3.374796, imported 0.020000, harvest 0.320137, residual 2.565e-14
seeds: 20 sown, 0 dispersed, 0 established, 3 collected, 0 exported (0.000000 mol C), count residual 0
seed lot 42 (Bean): 17 seeds in cell 0, 0.017000 mol C
 1 Tree: 1.760 m tall, 1.9873 mol structural C, 0.2125 mol reserve C, 0.0346 m³ unmet demand
 2 Palm: 1.509 m tall, 1.9873 mol structural C, 0.2125 mol reserve C, 0.0346 m³ unmet demand
 3 Sunflower: 0.919 m tall, 1.8424 mol structural C, 0.1965 mol reserve C, 0.0294 m³ unmet demand
 4 Sensitive: 0.429 m tall, 1.8379 mol structural C, 0.1947 mol reserve C, 0.0290 m³ unmet demand
 5 Bean: 0.711 m tall, 1.6628 mol structural C, 0.2768 mol reserve C, 0.0260 m³ unmet demand
 6 Grass: 0.377 m tall, 1.9861 mol structural C, 0.2146 mol reserve C, 0.0340 m³ unmet demand
```

Saved archives can be forked mid-run (`nature branch`), diffed (`nature compare-branches`), or opened directly in EcoSim Studio. Run `nature` with no arguments to list all commands (including `planting-report`, `landscape-clock`, `import-boundary`, `import-dem`, `import-weather`, `validate`, and `scoreboard`).

### 3. Pure-Rust Library (`ecosim`)

Embed `ecosim` directly in Rust programs to run counterfactual experiments, parameter sweeps, or custom conservation-checked `Process` modules.

From [`crates/engine/examples/counterfactual_branch.rs`](crates/engine/examples/counterfactual_branch.rs), forking a running plot at hour 6 to prune 35% of Plant 1's canopy and comparing 48-hour carbon budgets:

```rust
use ecosim::{Result, Tick, living::{Action, Event, Run}};

fn main() -> Result<()> {
    let mut baseline = Run::from_json(ecosim::living::DEMO)?;
    let start = baseline.garden().start();
    let intervene_at = Tick(start.0 + 6 * 3600);
    let horizon = Tick(start.0 + 48 * 3600);

    baseline.seek(intervene_at)?;
    let target_plant = baseline.state().plants[0].id;

    // Fork a deterministic counterfactual branch without mutating the baseline history.
    let mut pruned = baseline.fork(intervene_at)?;
    let seq = pruned.next_sequence()?;
    pruned.schedule(Event {
        at: Tick(intervene_at.0 + pruned.step_seconds()),
        sequence: seq,
        action: Action::Prune { plant: target_plant, fraction: 0.35 },
    })?;

    let base_end = baseline.seek(horizon)?.clone();
    let pruned_end = pruned.seek(horizon)?.clone();
    let base_p = base_end.plants.iter().find(|p| p.id == target_plant).unwrap();
    let pruned_p = pruned_end.plants.iter().find(|p| p.id == target_plant).unwrap();

    println!("Plant {} after 48h:", target_plant.0);
    println!(
        "  baseline: leaf_area={:.3} m², assimilation={:.4} mol C, state={}…",
        base_p.leaf_area_m2, base_end.budget.assimilation_mol_c, &base_end.hash()?[..12],
    );
    println!(
        "  pruned:   leaf_area={:.3} m², assimilation={:.4} mol C, harvest={:.4} mol C, state={}…",
        pruned_p.leaf_area_m2, pruned_end.budget.assimilation_mol_c,
        pruned_end.budget.harvest_mol_c, &pruned_end.hash()?[..12],
    );
    println!(
        "Pruned residuals: carbon={:.2e} mol C, water={:.2e} m³",
        pruned_end.budget.carbon_residual_mol_c, pruned_end.budget.water_residual_m3
    );
    Ok(())
}
```

Run it directly in release mode:

```
$ cargo run --release -p ecosim --example counterfactual_branch
Plant 1 after 48h:
  baseline: leaf_area=0.956 m², assimilation=4.9429 mol C, state=23fabaa23a41…
  pruned:   leaf_area=0.627 m², assimilation=4.6234 mol C, harvest=0.3572 mol C, state=ca97f1a148c3…
Pruned residuals: carbon=-1.03e-14 mol C, water=-7.29e-16 m³
```

More runnable examples live in [`crates/engine/examples/`](crates/engine/examples/) (`basic_simulation`, `counterfactual_branch`, `custom_process`, and `paper_case_studies`).

### 4. AI Agent Integration (MCP)

`nature` includes a native **Model Context Protocol (MCP)** server (`nature mcp` over `stdio`) for GIS/weather imports, species lookup, parallel branching, interventions, budget audits, and report exports:

```json
{
  "mcpServers": {
    "ecosim": {
      "command": "nature",
      "args": ["mcp"]
    }
  }
}
```

To let an agent work inside a live 3D **EcoSim Studio** window, enable the opt-in **Settings → Controls & Agent → Enable local Agent Bridge (MCP)** toggle (disabled by default; localhost IPC with a `0600` bearer token) and pass `"args": ["mcp", "--studio"]`.

---

## Philosophy & Long-Term Vision

EcoSim exists because understanding terrestrial ecosystems better helps us take better care of the planet and of ourselves. Over the long run, that means improving our ability to **extrapolate**: anticipating how landscapes will respond to novel climates, disturbances, species mixes, and restoration designs when historical records run out.

Testing mechanisms against field data keeps the model honest, regardless of who wrote the code. Anyone can contribute (independent or affiliated researchers, biologists or non-biologists, working directly or with AI agents) as long as changes stay anchored to evidence. Every mechanism must cite primary literature, respect physical conservation, declare its epistemic class (`Computed`, `Calibrated`, or `Stated`), and be tested on unseen field data alongside simple statistical baselines.

Early first-principles models often lose to persistence, site means, or local regressions on stationary past data, and that is expected. Curve-fitting cannot answer counterfactual management or novel-climate questions, so each baseline loss points to the next piece of physics worth adding. We also stay parsimonious: a biological process earns its place only when it cuts error on unseen sites or clarifies a management decision, rather than chasing microscopic detail at the cost of runtime and unmeasurable parameters.

No single person, lab, or AI model can cover terrestrial ecology alone. Our goal is an open workbench where field biologists, restoration practitioners, engineers, and AI agents improve empirical accuracy while keeping interactive speed: domain experts contributing measurements, biological judgment, and critique, while engineers and agents implement, benchmark, and refine mechanisms.

---

## Grounded in Real Data

EcoSim scores every model change offline against bundled public field datasets (cited in [`references.bib`](references.bib)). Physical conservation and determinism are enforced as hard invariants, and every benchmark reports its measured errors and residual biases.

```sh
cargo run --release --locked -p nature -- validate --markdown
```

| Benchmark Axis | Field Dataset / Biome | Measured Metrics |
| --- | --- | --- |
| **Mediterranean oak drought** | Puéchabon *Quercus ilex* (southern France, in-sample; fixed obs. LAI) | GPP RMSE `1.44–1.45 g C m⁻² d⁻¹`, dry T RMSE `10.15 mm yr⁻¹` (control bias `-18.9 mm yr⁻¹`, annual GPP `+15%`) |
| **Coupled canopy respiration** | Puéchabon *Quercus ilex* (southern France, in-sample) | Plant Resp `758.6 < Reco 1022.9 g C m⁻² yr⁻¹` (CUE `0.53`, annual GPP `+24%`); drought shedding cuts dry T RMSE `38.8 → 31.8 mm yr⁻¹` |
| **Global eddy-covariance towers** | 22 snow-free PLUMBER2 towers (8 unseen final, 6 intermediate, 8 in-sample) | Unseen-8 ET RMSE `0.85` (MODIS-anchored coupled + wet) / `1.01 mm d⁻¹` (blind biome priors + wet) vs. `1.13–1.46 mm d⁻¹` PLUMBER1-style daily LOSO ladder (`3km27`–`1lin`); intermediate-6 trails `1.19` vs. `1.16 mm d⁻¹` |
| **Atlantic Forest restoration** | Dois Vizinhos *Trema micranthum* (Paraná, Brazil, in-sample) | 42-mo height `6.02 m` (obs `5.95 m`; overshoots unmodeled month-12 frost), post-closure T RMSE `0.82 mm d⁻¹` vs. ~50 km MERRA-2 |
| **Tropical crown competition** | Central Kalimantan *Shorea macrophylla* (`N = 368`, unseen) | 2D + untuned plasticity RMSE `1.40 m` (eliminating 2D bias to `+0.007 m`, `r = 0.431`, matching 1D `1.40 m`) vs. 2D alone `1.45 m` |

Alongside these multi-biome benchmarks, `nature scoreboard` tracks **124 outcomes** against simple statistical baselines and prints both wins and losses. For the full biophysical formulation, negative results, and multi-scale counterfactual studies, read the **[Foundations Paper (PDF)](papers/01-foundations/ecosim-foundations.pdf)**.

---

## How to Collaborate

EcoSim is young and open, with room for new contributors across six areas:

- **Improve existing components:** Refine hydrology, canopy optics, physiology, allocation, or disturbance mechanics.
- **Add new biological components:** Build ecological processes (e.g., mycorrhizae, pests, root competition, wetland hydrology) on the `Process` bus.
- **Expand empirical grounding:** Add unseen field datasets and validation benchmarks.
- **Grow the species catalog:** Contribute literature-backed species entries for more biomes, trees, shrubs, crops, and ground cover.
- **Report bugs and request features:** Share concrete biological edge cases, Studio UX friction, or planning workflows you need.
- **Optimize performance:** Speed up simulation throughput and shrink memory use without losing accuracy or determinism.

The one rule is to keep engine changes tied to real data. See **[CONTRIBUTING.md](CONTRIBUTING.md)** for provenance rules, invariants, and PR checks.

---

## Under the Hood & Developing from Source

The pure-Rust engine (`crates/engine/src/`) separates science from rendering across five ecological domains plus geospatial/weather `formats` and empirical `eval`, running on a capability-checked multi-clock `Process` bus (`kernel`) alongside `species_library`:

- **`environment`:** Solar geometry, 3D terrain/building shading, sky view, and weather forcing.
- **`soil`:** Layered hydrology, organic-matter and texture quality coupling (`soil-quality`), topographic runoff, surface drydown, nitrogen cycling, and topsoil turnover.
- **`plant`:** Two-leaf canopies, 2D crown competition, water-energy physiology, allometric growth, clonal swards/mulch, phenology, and physiological mortality.
- **`community`:** Seed dispersal, autonomous germination, age-structured forest cohorts, pollination, fauna movement, and fire/wind/harvest disturbances.
- **`management`:** Interventions, counterfactual branching, and deterministic replay archives.
- **`formats` & `eval`:** Pure-Rust GIS/CAD/EPW importers and empirical benchmarks on unseen field sites.

To build from source, install Rust (pinned in [`rust-toolchain.toml`](rust-toolchain.toml)) plus **Godot 4.7.2** if you want to run EcoSim Studio:

```sh
# Developer launcher: compile the Rust bridge and open EcoSim Studio from source
./scripts/run.sh

# Run empirical validation, reproducibility bundle, or a pure-Rust example
cargo run --release --locked -p nature -- validate --markdown
./scripts/reproduce-validation.sh
cargo run --release --locked -p ecosim --example counterfactual_branch
```

Cross-platform release archives are built via CI ([`.github/workflows/release.yml`](.github/workflows/release.yml)); local packaging scripts live in `scripts/setup-release.sh` and `scripts/release.sh`.

---

## Paper, Citation & License

- **Foundations paper:** [*EcoSim: Deterministic, Empirically Grounded Ecosystem Simulation for Restoration Planning, Forest Stewardship, and Landscape Design*](papers/01-foundations/ecosim-foundations.pdf) (source & reproduction script in [`papers/01-foundations/`](papers/01-foundations/)).
- **Citation:** If you use EcoSim in restoration planning, research, or software, please cite [`CITATION.cff`](CITATION.cff) and acknowledge the primary ecological datasets in [`references.bib`](references.bib).

Dual-licensed under your choice of **[MIT](LICENSE-MIT)** or **[Apache-2.0](LICENSE-APACHE)**.
