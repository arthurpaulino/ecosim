#import "../lib/data.typ": *

= Introduction

Human societies depend on Earth's living systems, making a deeper grasp of terrestrial ecology both a scientific ambition and a practical necessity: it is how we learn to steward landscapes, and consequently ourselves. Every intervention in a living landscape is an implicit biophysical experiment. Choosing pioneer mixes or soil amendments on degraded sand wagers on water retention, nutrient leaching, and canopy closure over the coming years; siting trees inside a shaded courtyard weighs building shadows and mulch against irrigation; thinning a 10,000 ha forest reserve trades upfront timber removal against decades of wildfire risk and shifting species composition.

Yet the software available for those decisions sits in disconnected camps (@tbl-positioning). Architectural 3D packages render lifelike foliage and shadows, but treat plants as static geometry with no stomata, transpiration, or soil water balance. At the opposite pole, mature research simulators capture deep ecological theory: gap models pioneered stand succession @botkin1972jabowa @bugmann2001gap, demographic biosphere models such as ED-2 resolve detailed leaf biochemistry and energy balance @moorcroft2001ed @longo2019ed2, landscape disturbance models such as LANDIS-II excel at regional fire and insect regimes @scheller2007landis, and functional–structural plant models (FSPMs) resolve fine organ architecture @vos2010fspm. Those mature tools surpass a young engine like EcoSim v0.1.0 in enzymatic photosynthesis, leaf energy budgets, and decades of regional calibration, yet they target external batch research rather than interactive desktop branching, rarely bridge meter-scale urban shadows to 10,000 ha reserves inside one codebase, and seldom separate physical conservation laws from regional fits in their outputs.

#figure(
  table(
    columns: (1.04fr, 0.92fr, 0.86fr, 0.94fr, 0.78fr, 1.24fr),
    align: (left, left, left, left, left, left),
    fill: (_, y) => if y == 0 { accent-soft } else if y == 5 { rgb("#f0f7f2") } else if calc.odd(y) { white } else { rgb("#fafcfb") },
    [*Modeling Family*], [*Spatial & Time Scope*], [*Scenario Branching*], [*Mass Conservation*], [*Provenance Tagging*], [*Primary Strength*],
    [3D CAD & landscape tools], [Meter scale; static / visual], [Visual layout edits], [None], [None], [Photorealistic design & daylighting],
    [FSPMs (e.g., GroIMP)], [Organ to plant; #box[min–yr]], [External batch runs], [Organ C / H₂O], [Implicit], [Fine 3D plant architecture & light],
    [Gap / demographic (JABOWA, ED-2)], [Plot to biome; #box[hr–century]], [External batch runs], [Strict biophysical], [Implicit], [Biochemistry, canopy demography],
    [Landscape disturbance (LANDIS-II)], [#box[10²–10⁶ ha]; #box[yr–century]], [External batch runs], [Stand pools], [Implicit], [Regional fire, wind, insect dynamics],
    [*EcoSim v0.1.0*], [Meter plots to 10,000 ha; #box[hr–multi-decade]], [In-memory mid-run fork], [Per-tick $< 10^(-9)$ ledger], [Explicit 3-class tags], [Interactive, auditable #box[multi-scale] counterfactuals],
  ),
  caption: [Positioning of EcoSim v0.1.0 relative to established landscape-design and ecological-modeling families. Mature research simulators currently exceed v0.1.0 in enzymatic biochemistry and calibrated regional disturbance breadth, whereas EcoSim focuses on interactive, auditable multi-scale counterfactuals with explicit conservation and provenance checks.],
) <tbl-positioning>

_EcoSim_ bridges that divide around four design principles:
1. *Conserved multi-scale biophysics:* Individual-plant ecophysiology, layered soil hydrology, organic-matter soil quality, clonal groundcover, and age-structured forest cohorts share one deterministic pure-Rust engine.
2. *Interactive counterfactual branching:* Any running simulation can be forked mid-stream into parallel branches to compare management alternatives under identical weather and random seeds.
3. *Explicit epistemic provenance:* Reported evaluation outputs carry a 3-class provenance tag (_Computed_, _Calibrated_, or _Stated_) while bundled species traits carry a 4-tier literature evidence tag, keeping physical consequences distinct from fitted regional constants and supplied prescriptions.
4. *Transparent empirical scoring:* An offline multi-biome suite checks physical conservation as a hard invariant and publishes errors alongside wins and losses against simple empirical baselines.

Fast AI-assisted software engineering makes it easier than ever to translate published ecological equations into executable code, while amplifying the hazards of silent mass leaks, misstated units, and unvalidated visuals. EcoSim counters those risks mechanically through runtime conservation ledgers and bundled field records, aiming cumulatively toward reliable ecological extrapolation across novel climates, soils, and management regimes.

The sections that follow present EcoSim's architecture, biophysical formulation, and desktop speed (Section 2), evaluate the engine offline across multi-biome benchmarks and a #{sb.summary.total_rows}-outcome scoreboard (Section 3), test three scale-spanning counterfactual decisions with explicit uncertainty brackets (Section 4), and examine scope limits, parsimony, and AI-assisted scientific verification (Section 5) before concluding (Section 6). Notation and v0.1.0 numerical defaults are gathered in Appendices A and B.
