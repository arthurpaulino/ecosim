#import "../lib/data.typ": *

= Conclusion

Land restoration, urban greening, and forest stewardship commit landscapes to biological trajectories that unfold over years and decades. EcoSim v0.1.0 demonstrates that a single open-source, pure-Rust desktop engine can span meter-scale urban courtyards and 1,000-tree restoration grids up to 10,000 ha reserves in milliseconds to seconds per run, closing per-tick open-boundary carbon and water ledgers below $10^(-9)$ relative tolerance (with exact 0~mg elemental nitrogen closure) and replaying forked counterfactual branches bit-for-bit identically.

Scoring that engine transparently against multi-biome field suites, our PLUMBER1-style daily empirical ladder, and a #{sb.summary.total_rows}-outcome baseline scoreboard yields clarity over hype: snow-free evapotranspiration and bracketed management trade-offs are empirically grounded today, while hydraulic cavitation, cross-texture topsoil moisture, multi-cell 3D crown optics, species-calibrated plasticity, and regional stand growth pace remain concrete open targets. Most importantly, EcoSim offers an open, cumulative scientific workbench where every future mechanism faces the same physical conservation laws and unseen empirical evidence, steadily deepening our collective capacity to care well for Earth's living landscapes.

#v(6pt)
#callout("Code, Data, and Reproducibility Availability")[
  EcoSim (`ecosim`, `nature`, and EcoSim Studio v0.1.0) is dual-licensed under MIT OR Apache-2.0 at #link("https://github.com/arthurpaulino/ecosim")[github.com/arthurpaulino/ecosim], with GitHub Actions release workflows configured for Linux, Windows, and macOS binaries on tagged releases. Bundled public field datasets ship with inline provenance metadata and per-site `PROVENANCE.md` records. All validation metrics, counterfactual trajectories, CPU benchmarks, and figures reproduce offline (once Rust crates, Node.js, and Typst 0.15.1 are cached locally) via `bash papers/01-foundations/scripts/build.sh`.
]
