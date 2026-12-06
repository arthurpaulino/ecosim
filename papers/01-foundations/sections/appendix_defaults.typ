#import "../lib/data.typ": *

#heading(level: 1, numbering: none)[Appendix B: v0.1.0 Numerical Defaults and Exploratory Heuristics]

To keep the main formulation concise while preserving full parameter transparency, @tbl-defaults collects EcoSim v0.1.0's core numerical defaults, simplifying assumptions, and exploratory heuristics across all five ecological domains, one parameter per row.

#figure(
  table(
    columns: (0.86fr, 1.04fr, 0.96fr, 0.62fr, 1.48fr),
    align: (left, left, left, left, left),
    inset: (x: 4.8pt, y: 3.8pt),
    [*Domain*], [*Parameter / Rule*], [*v0.1.0 Default*], [*Class*], [*Basis & Scope Caveat*],
    [Atmosphere & optics], [Canopy extinction $k$], [Layered $k = 0.50$; two-leaf $k_b = min(0.5 / (sin alpha), 5.0)$, $k_d = 0.719$; uniform $k = 1.0$], [Computed], [Spherical beam/diffuse attenuation in `two-leaf-canopy` and `layered-canopy` @monsi1953light @depury1997twoleaf; unit extinction in horizontal and `wet-weather` canopies.],
    [Soil & hydrology], [Wet-canopy interception], [0.20~mm per unit LAI (validation protocol input)], [Computed], [Uniform Gash-style canopy film storage across horizontal, two-leaf, and layered canopies; required scenario input; not yet on 2D crowns or cohorts.],
    [Soil & hydrology], [SOC water retention], [#box[$k_"om" = 2.0 times 10^(-5)$] m (mol~C~m⁻²)⁻¹; #box[$f_"max" = 0.06$]], [Calibrated], [Matches global AWC meta-analysis @minasny2018organic and sandy upper cap @rawls2003organic; bracketed 10× in Case A.],
    [Soil & hydrology], [Wilting fraction], [$0.45 thin C_"eff"$ (55% AWC)], [Calibrated], [Uniform wilting-to-field-capacity ratio across textures; full soil water-retention curves $theta(Psi)$ deferred.],
    [Soil & hydrology], [Organic N-leaching buffer], [Max −35%; #box[$K_"half" = 80$] mol~C~m⁻²], [Calibrated], [Empirical half-saturation constant damping convective mineral-N leaching across textures (paired with rapid coarse-sand drainage); single mineral-N pool.],
    [Soil & hydrology], [Lateral interflow trigger], [Active $> 0.80 thin C_"eff"$], [Calibrated], [TOPMODEL-inspired wet-zone interflow above 80% field capacity rather than strictly saturated Darcy flow.],
    [Plant physiology], [VPD CO₂ modifier & $T_"leaf"$], [#box[$Gamma^*_(25) = 42.75$] µmol~mol⁻¹; #box[$D_"ref" = 0.5$] kPa; #box[$T_"leaf" = T_"air"$]], [Computed], [Electron-transport-limited CO₂ factor @bernacchi2001rubisco without Farquhar $V_(c"max")$/$J_"max"$ or prognostic leaf temperature.],
    [Plant physiology], [Sapwood respiration], [$Q_(10) = 2$; Huber #box[$3 times 10^(-4)$]], [Computed], [Pipe-model active sapwood scaling @shinozaki1964pipe; omits thermal respiration acclimation @atkin2003respiration.],
    [Plant & canopy], [Shade-avoidance plasticity], [Strength 0.20 (light $< 0.65$)], [Calibrated], [Untuned apical slenderness boost on new growth; eliminates Kalimantan stand bias while species tuning remains open.],
    [Groundcover], [Mulch evaporation shield], [Capped at 65% evap. cut], [Calib. / Stated], [Exceeds FAO-56's ≤ 50% crop-residue guideline; bracketed 35–65% in Case B.],
    [Community & fire], [Cohort reserve CUE], [Fixed $"CUE" = 0.47$], [Calibrated], [Global forest mean @waring1998nppgpp; omits stand-age and thermal CUE variation @collalti2019cue.],
  ),
  caption: [Core numerical defaults, simplifying assumptions, and exploratory heuristics across all five ecological domains in EcoSim v0.1.0.],
) <tbl-defaults>
