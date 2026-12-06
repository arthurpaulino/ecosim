#import "../lib/data.typ": *

#heading(level: 1, numbering: none)[Appendix A: Biophysical Notation and Units]

To keep the main text accessible across ecology, hydrology, forestry, landscape design, and computational science without interrupting narrative flow, @tbl-glossary collects the recurring biophysical quantities, symbols, and unit conventions used throughout this paper.

#figure(
  table(
    columns: (84pt, 98pt, 1fr),
    align: (left, left, left),
    inset: (x: 5pt, y: 3.1pt),
    [*Symbol / Term*], [*Typical Units*], [*Plain-English Meaning*],
    [ET, $E$, $T$], [mm~d⁻¹ or mm~yr⁻¹], [Evapotranspiration: total water returning to air via soil/canopy evaporation ($E$) plus plant transpiration ($T$); 1~mm = 1~L~m⁻².],
    [LAI], [m²~m⁻²], [Leaf area index: one-sided green leaf surface area (half of total area for non-flat conifer needles) per unit horizontal ground area.],
    [SLA], [m²~kg⁻¹ or m²~mol⁻¹~C], [Specific leaf area: one-sided leaf display area per unit leaf dry mass (or leaf carbon), higher in thin broadleaf foliage than conifer needles.],
    [GPP, $A_"max"$], [g~C~m⁻²~d⁻¹; µmol~m⁻²~s⁻¹], [Gross primary productivity (total carbon fixed by photosynthesis) and light-saturated leaf gross assimilation capacity ($A_"max"$).],
    [$R_a$, $R_"eco"$], [g~C~m⁻²~yr⁻¹], [Plant (autotrophic) respiration ($R_a$) and total ecosystem respiration ($R_"eco"$, plant plus soil microbial respiration).],
    [CUE], [dimensionless (0–1)], [Carbon-use efficiency: fraction of gross photosynthesis retained as net plant growth ($1 - R_a / "GPP"$).],
    [VPD ($D$)], [kPa], [Vapor pressure deficit: drying pull of air, equal to saturation vapor pressure minus actual air vapor pressure.],
    [PAR], [µmol~m⁻²~s⁻¹ or %], [Photosynthetically active radiation (400–700~nm sunlight driving photosynthesis), reported as photon flux density (PPFD) or % open-sky transmittance.],
    [$g_s$, $g_1$], [mol~H₂O~m⁻²~s⁻¹; kPa⁰·⁵], [Stomatal conductance to water vapor ($g_s$) and Medlyn water-cost slope ($g_1$; larger $g_1$ spends more water per unit carbon fixed).],
    [AWC, PAW], [mm or m], [Available water capacity (storable water between wilting point and field capacity) and current plant-available water above wilting point.],
    [$"SOC"_"active"$], [mol~C~m⁻² or Mg~C~ha⁻¹], [Active topsoil organic carbon enhancing water retention and nitrogen cycling (1~mol~C~m⁻² ≈ 0.12~Mg~C~ha⁻¹; 1~Mg~ha⁻¹ = 1 metric ton ha⁻¹).],
    [DBH, AGB], [cm; Mg~C~ha⁻¹], [Trunk diameter at breast height (1.3~m) and aboveground biomass expressed here as carbon mass (≈ 47–50% of oven-dry biomass).],
    [NECB, System C], [Mg~C~ha⁻¹], [On-site Net Ecosystem Carbon Balance (change in live + dead on-site C; harvest is a loss) vs. System C (NECB + retained off-site HWP).],
    [HWP], [Mg~C~ha⁻¹ or %], [Harvested Wood Products: merchantable timber carbon exported off-site, tracked separately across 0–100% end-of-period permanence.],
    [$Q_(10)$], [dimensionless], [Temperature sensitivity: factor by which respiration or organic-matter decay accelerates per 10 °C rise in temperature.],
    [RMSE, MAE], [same as variable], [Root-mean-square error (penalizing large misses more strongly) and mean absolute error relative to field measurements.],
  ),
  caption: [Recurring biophysical quantities, symbols, and unit conventions used throughout Paper 1.],
) <tbl-glossary>
