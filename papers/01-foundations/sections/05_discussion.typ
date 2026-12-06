#import "../lib/data.typ": *

#let pl_fin_d = bio.axis_b_plumber2_22.summary_unseen_final_8.mean_et_rmse_mm_day

= Discussion: Operating Envelope, Parsimony, and Collaborative Science

== Operating Envelope and Priority Biophysical Targets

An applied simulator earns credibility by stating clearly where it is ready today and where omitted physics still dominates. @tbl-readiness translates Sections 3 and 4 into a plain-language readiness guide for practitioners.

#figure(
  table(
    columns: (1.28fr, 0.90fr, 1.54fr),
    align: (left, left, left),
    [*Applied Use Case*], [*v0.1.0 Readiness*], [*Required Conditions & Key Caveat*],
    [Comparative ET & site water balance (snow-free climates)], [#text(weight: "bold", fill: accent)[Ready (comparative)]], [Couple `wet-weather` with `two-leaf-canopy` (plus `radiation_flush` on wet tropical EBF); expect ≈ #{fmt(pl_fin_d.coupled_wet)}–#{fmt(pl_fin_d.coupled_unanchored_wet)}~mm~d⁻¹ ET RMSE on unseen snow-free sites (higher, #{fmt(bio.axis_b_plumber2_22.summary_intermediate_6.mean_et_rmse_mm_day.coupled_wet)}~mm~d⁻¹, on the intermediate split from wet-canopy over-evaporation at Tapajós and dry-site bias at Puéchabon).],
    [Site counterfactual trade-offs (mulch, amendment, N timing, irrigation)], [#text(weight: "bold", fill: rgb("#0072B2"))[Ready (with brackets)]], [Report explicit sensitivity brackets on $k_"om"$ and mulch shielding; verify initial soil moisture.],
    [Coarse reserve fuel & composition scenarios (100–10,000 ha)], [#text(weight: "bold", fill: rgb("#9e6200"))[Exploratory ensembles]], [Use paired multi-seed fire ensembles and separate on-site NECB from HWP permanence assumptions.],
    [Absolute tree growth pace, 5 cm soil moisture, subplot light], [#text(weight: "bold", fill: rgb("#b84b00"))[Calibration required]], [Needs local fertility/species fits, local infiltration parameters, or multi-cell 3D crown rays.],
    [Rivers, snowpack, pH / P / K limitation, pests & pathogens], [#text(weight: "bold", fill: rgb("#7d3200"))[Out of scope]], [Not modeled in v0.1.0; priority community benchmark targets below.],
  ),
  caption: [Practitioner readiness matrix for EcoSim v0.1.0 grounded in Section 3 validation and Section 4 sensitivity tests.],
) <tbl-readiness>

Five concrete biophysical omissions define the highest-leverage targets beyond v0.1.0:
1. *Hydrology and plant hydraulics:* Adding Hortonian infiltration-excess runoff on crusted soils, soil water-retention curves $theta(Psi)$, karstic/macropore preferential flow, open-channel rivers, snowpack/frozen soils, explicit leaf/xylem water potential ($Psi$) with cavitation ($P_(50)$), and extending `wet-weather` to 2D crowns and cohorts.
2. *Biochemistry, leaf energy, and soil biogeochemistry:* Full Farquhar $V_(c"max")$/$J_"max"$ kinetics, elevated-CO₂ fertilization, explicit C₃/C₄ pathways, prognostic leaf temperature ($T_"leaf" != T_"air"$), thermal respiration acclimation @atkin2003respiration, age-varying cohort CUE @collalti2019cue, soil-temperature-driven decay, NH₄⁺/NO₃⁻ speciation with microbial immobilization, gaseous/DOC/CH₄ exports, and pH/P/K/mycorrhizal limits.
3. *Multi-cell 3D crown rays and species-calibrated plasticity:* Extending directional neighbor shading across adjacent grid cells (for uneven-aged stands like Viçosa) and calibrating species-specific shade-avoidance slenderness.
4. *Disturbance realism and HWP lifecycles:* Calibrating `physiological-mortality` frost and hydraulic thresholds against field dieback records, scaling juvenile cohort fire tolerance with bark thickness, adding IPCC-style sawmill-residue and HWP decay pools, and introducing biotic disturbances (pests, pathogens, invasive C₄ grasses, post-fire resprouting).
5. *Catalog and cold-biome breadth:* Expanding `data/species-library.json` and adding snow-zone PLUMBER2 towers once snowpack physics lands.

== Model Parsimony and AI-Assisted Executable Verification

Real landscapes contain unbounded microscopic detail: heterogeneous pore networks, mycorrhizal consortia, and turbulent eddies. Adding unmeasurable parameters invites _equifinality_ @beven2001equifinality, fitting in-sample records easily while degrading transfer to unseen sites and destroying interactive desktop speed. EcoSim therefore enforces a two-part parsimony rule: a mechanism earns its parameter and runtime budget only by *(a)* demonstrably improving unseen field performance (as two-leaf optics, wet-canopy interception, partial drought shedding, hardwood/softwood SLA + dormancy, and eliminating 2D crown stand bias with untuned plasticity all did in Section 3), or *(b)* resolving a concrete management trade-off under strict conservation with explicit sensitivity brackets until local field data replace heuristic constants (as `soil-quality` and surface mulch did in Section 4).

Modern AI coding tools compress the path from published equations to fast, tested Rust from months to hours, shifting the researcher's bottleneck from implementation plumbing to framing sharp falsification tests. Without mechanical verification, speed amplifies four predictable hazards: misstated equations or mixed units, smooth curves that silently leak mass, _test-split exhaustion_ (iteratively tuning against unseen splits until no blind test remains), and _baseline complacency_. EcoSim counters each mechanically inside the repository: primary-literature traceability and unit-checked physics tests guard equations; per-tick $< 10^(-9)$ flux-scaled C/H₂O closure, exact integer elemental-N/stem/seed ledgers, and opt-in `WriteGuard` isolation catch mass leaks (with automated leak-injection mutation tests as a next community safeguard); per-site `PROVENANCE.md` split logs reclassify inspected splits transparently (with externally sealed future datasets needed beyond v0.1.0); and the standing #{sb.summary.total_rows}-outcome scoreboard publishes all #{sb.summary.baseline_wins} losses alongside wins.

#callout("AI-Use and Human Verification Disclosure")[
  EcoSim's engine and validation harnesses were developed through iterative human–AI collaboration (Claude, Gemini, and OpenAI GPT/Codex models) for literature synthesis, Rust implementation, test authoring, and auditing. Every architectural choice, conservation invariant, and empirical claim reported here was directed and verified against live engine outputs and primary literature by the human author.
]

== Toward Reliable Extrapolation

If ecological modeling aimed only to interpolate inside stationary historical records, local empirical regressions and persistence baselines would often remain hard to beat. We build EcoSim upward from conserved first principles, and keep narrowing its measured gaps against unseen field data, for a harder finality: extending our collective ability to _extrapolate_. Shifting rainfall regimes, hotter droughts, degraded soils, novel species mixes, and multi-decade thinning or restoration prescriptions increasingly push landscapes outside historical analogues, where past correlations expire and conserved physics provides the most durable guide.

No single laboratory, practitioner, or AI model spans soil physics, tropical ecophysiology, silviculture, urban microclimatology, and high-throughput numerics alone. An open, deterministic, mass-conserving engine paired with bundled public datasets lets field ecologists, soil scientists, foresters, landscape architects, software engineers, and AI-assisted contributors improve one shared foundation cumulatively, letting open conservation laws and unseen multi-biome evidence rather than authority decide every step forward.
