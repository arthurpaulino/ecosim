# Contributing to EcoSim

EcoSim pairs a pure-Rust biophysical engine (`crates/engine`) with a 3D desktop studio (`frontend/godot`). Contributions should keep the biology grounded in measurements and the codebase fast, deterministic, and straightforward to maintain.

All contributions are dual-licensed under **MIT OR Apache-2.0** ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).

---

## Ways to Contribute

1. **Improve existing components:** Refine soil hydrology, canopy light, gas exchange, carbon allocation, phenology, or disturbance models in `crates/engine`.
2. **Add new biological components:** Implement ecological processes on the `ecosim::Process` bus with explicit reads, state declarations, and conservation checks.
3. **Expand empirical grounding:** Bundle openly licensed field datasets (with clear `PROVENANCE.md` records) and add validation tests on unseen sites.
4. **Grow the species catalog:** Add literature-backed species traits to `data/species-library.json` (plus visual forms where needed) to widen biome coverage in both Rust and EcoSim Studio.
5. **Report bugs and request features:** Share reproducible cases for unexpected biological behavior, Studio UX issues, or restoration and landscaping workflows you need.
6. **Optimize performance:** Improve CPU throughput, scaling, or memory use while keeping conservation residuals, determinism, and empirical accuracy intact.

---

## Scientific & Engine Standards (`crates/engine`, `data/`)

Every biological or species change follows four rules:

1. **Primary empirical evidence**
   - Cite peer-reviewed primary literature (DOI plus exact equation, table, or figure) or an open, documented dataset with explicit license terms.
   - Record verified references in [`references.bib`](references.bib), document active mechanisms, equations, and domain limits in each implementing module's `//!` Rust doc comments, and register its `ModelSpec` in [`crates/engine/src/lib.rs`](crates/engine/src/lib.rs).

2. **Explicit epistemic provenance**
   - Classify every reported outcome via `ecosim::claim::ClaimClass` (**Computed**, **Calibrated**, or **Stated**).
   - Never present a fitted site coefficient or placeholder assumption as a first-principles prediction.
   - Include uncertainty bounds and evidence tiers for new species entries in [`data/species-library.json`](data/species-library.json).

3. **Non-negotiable invariants**
   - **Headless pure Rust (`#![forbid(unsafe_code)]`):** `crates/engine` and `crates/cli` must never depend on Godot or GPU crates.
   - **Bit-exact determinism:** On a given build target and toolchain, forward runs, rewinds, branches, and archive replays must produce identical SHA-256 state hashes.
   - **Strict conservation:** Carbon and water ledgers must close per tick within `< 1e-9` relative tolerance, alongside exact 0 mg elemental nitrogen closure and exact integer stem and seed counts.

4. **Validation on unseen field data**
   - Claims of improved biological accuracy must report measured metrics from `nature validate` and `nature scoreboard`, preserve conservation invariants, and reduce error on **unseen** data.
   - Tuning parameters against unseen validation splits is not accepted.

---

## Desktop Studio Standards (`frontend/godot/`, `crates/godot_bridge/`)

EcoSim Studio is built for ecologists, restoration planners, forest managers, and landscape architects:

- **Strict separation from science:** Camera movement, LOD, overlays, and UI controls must never alter scientific state or hashes. All simulation edits flow through deterministic events via `crates/godot_bridge`.
- **Clean, responsive UX:** Use the shared palette and button tokens in `frontend/godot/editor_theme.gd`, keep controls uncluttered, and keep rendering lightweight so compute stays available for simulation.
- **Headless parity:** UI and viewport changes must pass `./scripts/check-viewer.sh` with zero node or RID leaks.

---

## AI-Assisted Contributions

AI-assisted coding and scripted experiments are welcome, provided the human contributor takes full responsibility for the science and code: verify every DOI and equation against the primary source, run all conservation and empirical checks, and keep diffs minimal and clean.

---

## Pre-PR Verification

```sh
cargo fmt --all --check
cargo clippy --release --locked --workspace --all-targets -- -D warnings
cargo test --release --locked --workspace
cargo test --release --locked --doc -p ecosim
cargo run --release --locked -p nature -- validate --markdown
./scripts/check-viewer.sh
```
