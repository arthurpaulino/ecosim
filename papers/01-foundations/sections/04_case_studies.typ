#import "../lib/data.typ": *

#let ca_b_br = cases.case_a_restoration.baseline_degraded_sand
#let ca_bs_br = cases.case_a_restoration.baseline_degraded_sand_split_n
#let ca_d_br = cases.case_a_restoration.intervention_amended_mulched_day1_n
#let ca_s_br = cases.case_a_restoration.intervention_amended_mulched_split_n
#let ca_b = last-of(ca_b_br)
#let ca_bs = last-of(ca_bs_br)
#let ca_d = last-of(ca_d_br)
#let ca_s = last-of(ca_s_br)
#let ca_rain_mm = cases.case_a_restoration.annual_rain_mm

#let ca_lo = cases.case_a_restoration.sensitivity_k_om.meta_analytic_low
#let ca_lo_b_br = ca_lo.baseline_degraded_sand
#let ca_lo_bs_br = ca_lo.baseline_degraded_sand_split_n
#let ca_lo_d_br = ca_lo.intervention_amended_mulched_day1_n
#let ca_lo_s_br = ca_lo.intervention_amended_mulched_split_n
#let ca_lo_b = last-of(ca_lo_b_br)
#let ca_lo_bs = last-of(ca_lo_bs_br)
#let ca_lo_d = last-of(ca_lo_d_br)
#let ca_lo_s = last-of(ca_lo_s_br)

#let ca_hi = cases.case_a_restoration.sensitivity_k_om.high_organic_sand
#let ca_hi_b_br = ca_hi.baseline_degraded_sand
#let ca_hi_bs_br = ca_hi.baseline_degraded_sand_split_n
#let ca_hi_d_br = ca_hi.intervention_amended_mulched_day1_n
#let ca_hi_s_br = ca_hi.intervention_amended_mulched_split_n
#let ca_hi_b = last-of(ca_hi_b_br)
#let ca_hi_bs = last-of(ca_hi_bs_br)
#let ca_hi_d = last-of(ca_hi_d_br)
#let ca_hi_s = last-of(ca_hi_s_br)

#let cb_w = cases.case_b_courtyard.weather_summary
#let cb_b_br = cases.case_b_courtyard.baseline_bare_soil
#let cb_m_br = cases.case_b_courtyard.intervention_mulched
#let cb_i_br = cases.case_b_courtyard.intervention_mulched_irrigated
#let cb_b = last-of(cb_b_br)
#let cb_m = last-of(cb_m_br)
#let cb_i = last-of(cb_i_br)
#let cb_lai0 = cases.case_b_courtyard.opening_stand_lai
#let cb_pcells = cases.case_b_courtyard.planted_cells
#let cb_tcells = cases.case_b_courtyard.total_cells

#let cb_sens = cases.case_b_courtyard.sensitivity_mulch_shield
#let cb_m_lo = last-of(cb_sens.conservative_35pct.intervention_mulched)
#let cb_i_lo = last-of(cb_sens.conservative_35pct.intervention_mulched_irrigated)
#let cb_m_fao = last-of(cb_sens.fao56_50pct.intervention_mulched)
#let cb_m_hi = last-of(cb_sens.full_cover_65pct.intervention_mulched)
#let cb_i_hi = last-of(cb_sens.full_cover_65pct.intervention_mulched_irrigated)

#let cc_p_br = cases.case_c_forest_reserve.baseline_passive
#let cc_t_br = cases.case_c_forest_reserve.intervention_buffer_thinning
#let cc_e_br = cases.case_c_forest_reserve.intervention_araucaria_enrichment
#let cc_p = cc_p_br.ensemble
#let cc_t = cc_t_br.ensemble
#let cc_e = cc_e_br.ensemble
#let cc_d = cases.case_c_forest_reserve.paired_deltas
#let cc_be = cases.case_c_forest_reserve.hwp_breakeven_retention_pct

#let mean_paw_gain_def_pct = ((ca_d_br.time_mean_paw_mm - ca_b_br.time_mean_paw_mm) / ca_b_br.time_mean_paw_mm) * 100.0
#let mean_paw_gain_lo_pct = ((ca_lo_d_br.time_mean_paw_mm - ca_lo_b_br.time_mean_paw_mm) / ca_lo_b_br.time_mean_paw_mm) * 100.0
#let mean_paw_gain_hi_pct = ((ca_hi_d_br.time_mean_paw_mm - ca_hi_b_br.time_mean_paw_mm) / ca_hi_b_br.time_mean_paw_mm) * 100.0
#let live_c_gain_sand_split_pct = ((ca_bs.live_c_mg_ha - ca_b.live_c_mg_ha) / ca_b.live_c_mg_ha) * 100.0
#let live_c_gain_day1_def_pct = ((ca_d.live_c_mg_ha - ca_b.live_c_mg_ha) / ca_b.live_c_mg_ha) * 100.0
#let live_c_gain_day1_lo_pct = ((ca_lo_d.live_c_mg_ha - ca_lo_b.live_c_mg_ha) / ca_lo_b.live_c_mg_ha) * 100.0
#let live_c_gain_day1_hi_pct = ((ca_hi_d.live_c_mg_ha - ca_hi_b.live_c_mg_ha) / ca_hi_b.live_c_mg_ha) * 100.0
#let live_c_amend_over_split_lo_pct = ((ca_lo_s.live_c_mg_ha - ca_lo_bs.live_c_mg_ha) / ca_lo_bs.live_c_mg_ha) * 100.0
#let live_c_amend_over_split_def_pct = ((ca_s.live_c_mg_ha - ca_bs.live_c_mg_ha) / ca_bs.live_c_mg_ha) * 100.0
#let live_c_amend_over_split_hi_pct = ((ca_hi_s.live_c_mg_ha - ca_hi_bs.live_c_mg_ha) / ca_hi_bs.live_c_mg_ha) * 100.0

#let evap_saved_pct = ((cb_b.soil_evap_m3 - cb_m.soil_evap_m3) / cb_b.soil_evap_m3) * 100.0
#let evap_saved_lo_pct = ((cb_b.soil_evap_m3 - cb_m_lo.soil_evap_m3) / cb_b.soil_evap_m3) * 100.0
#let evap_saved_fao_pct = ((cb_b.soil_evap_m3 - cb_m_fao.soil_evap_m3) / cb_b.soil_evap_m3) * 100.0
#let evap_saved_hi_pct = ((cb_b.soil_evap_m3 - cb_m_hi.soil_evap_m3) / cb_b.soil_evap_m3) * 100.0
#let evap_saved_l = (cb_b.soil_evap_m3 - cb_m.soil_evap_m3) * 1000.0
#let transp_irr_gain_pct = ((cb_i.transpiration_m3 - cb_m.transpiration_m3) / cb_m.transpiration_m3) * 100.0
#let gpp_irr_gain_a = ((cb_i_lo.gpp_mol_c - cb_m_lo.gpp_mol_c) / cb_m_lo.gpp_mol_c) * 100.0
#let gpp_irr_gain_b = ((cb_i_hi.gpp_mol_c - cb_m_hi.gpp_mol_c) / cb_m_hi.gpp_mol_c) * 100.0
#let gpp_irr_gain_lo_pct = calc.min(gpp_irr_gain_a, gpp_irr_gain_b)
#let gpp_irr_gain_hi_pct = calc.max(gpp_irr_gain_a, gpp_irr_gain_b)

#let necro_cut_pct = ((cc_p.closing_necromass_c_mg_ha.mean - cc_t.closing_necromass_c_mg_ha.mean) / cc_p.closing_necromass_c_mg_ha.mean) * 100.0
#let combust_cut_pct = ((cc_p.combusted_c_mg_ha.mean - cc_t.combusted_c_mg_ha.mean) / cc_p.combusted_c_mg_ha.mean) * 100.0
#let max_rel_c_all = calc.max(
  ca_b_br.relative_carbon_residual,
  ca_bs_br.relative_carbon_residual,
  ca_d_br.relative_carbon_residual,
  ca_s_br.relative_carbon_residual,
  ca_lo_b_br.relative_carbon_residual,
  ca_lo_bs_br.relative_carbon_residual,
  ca_lo_d_br.relative_carbon_residual,
  ca_lo_s_br.relative_carbon_residual,
  ca_hi_b_br.relative_carbon_residual,
  ca_hi_bs_br.relative_carbon_residual,
  ca_hi_d_br.relative_carbon_residual,
  ca_hi_s_br.relative_carbon_residual,
  cb_b_br.relative_carbon_residual,
  cb_m_br.relative_carbon_residual,
  cb_i_br.relative_carbon_residual,
  cb_sens.conservative_35pct.intervention_mulched.relative_carbon_residual,
  cb_sens.conservative_35pct.intervention_mulched_irrigated.relative_carbon_residual,
  cb_sens.fao56_50pct.intervention_mulched.relative_carbon_residual,
  cb_sens.fao56_50pct.intervention_mulched_irrigated.relative_carbon_residual,
  cb_sens.full_cover_65pct.intervention_mulched.relative_carbon_residual,
  cb_sens.full_cover_65pct.intervention_mulched_irrigated.relative_carbon_residual,
  cc_p_br.max_ensemble_relative_carbon_residual,
  cc_t_br.max_ensemble_relative_carbon_residual,
  cc_e_br.max_ensemble_relative_carbon_residual,
)

= Applied Counterfactual Studies Across Scales

Within the operating envelope established in Section 3, deterministic branching isolates causal trade-offs by forking management alternatives from an identical state under identical meteorology and random seeds. Because single point trajectories can mask parameter or stochastic uncertainty, each study pairs conserved branching with explicit uncertainty bounds: parametric sensitivity sweeps for deterministic site heuristics (Cases A and B) and paired 20-seed wildfire ensembles (mean ± 95% confidence interval, $t_(0.975,19) = 2.093$, plus full seed-to-seed spread) paired with a continuous 0–100% Harvested Wood Product (HWP) permanence curve (Case C). All three decision syntheses and their scope caveats are summarized in @tbl-cases.

== Case A: Degraded Sandy-Soil Restoration (2×2 Factorial, 0.0144 ha, 3 yr)

On severely degraded coarse sand (0.48~Mg~C~ha⁻¹ initial active topsoil carbon; 1,111~stems~ha⁻¹; synthetic Cerrado–Atlantic Forest climate with #{fmt-int(ca_rain_mm)}~mm~yr⁻¹ and a five-month dry season), we cross nitrogen-free organic amendment plus mulch (21.6~Mg~C~ha⁻¹ incorporated + 14.4~Mg~C~ha⁻¹ surface mulch, `organic_mg_n = 0`, isolating hydraulic and leaching-buffer effects from compost mineralization) against untreated sand, and single Day-1 fertilization (100~kg~N~ha⁻¹) against four 25~kg~N~ha⁻¹ split doses (days 1, 90, 270 near wet-season onset, and 420). To test pedotransfer sensitivity, we center on EcoSim's literature default ($k_"om" = 2.0 times 10^(-5)$, $f_"max" = 0.06$) @minasny2018organic @rawls2003organic and bracket it 10× from a conservative lower bound ($1.0 times 10^(-5)$, $0.03$) to a high-organic coarse-sand upper bound ($1.0 times 10^(-4)$, $0.12$).

Under Day-1 N, organic amendment plus mulch lifts 36-month quarterly-mean plant-available water (PAW) from #{fmt(ca_b_br.time_mean_paw_mm, digits: 1)}~mm to *#{fmt(ca_d_br.time_mean_paw_mm, digits: 1)}~mm* (+#{fmt(mean_paw_gain_def_pct, digits: 0)}% default; #{fmt(ca_lo_d_br.time_mean_paw_mm, digits: 1)}–#{fmt(ca_hi_d_br.time_mean_paw_mm, digits: 1)}~mm, +#{fmt(mean_paw_gain_lo_pct, digits: 0)}% to +#{fmt(mean_paw_gain_hi_pct, digits: 0)}% across the bracket; #{fmt(ca_s_br.time_mean_paw_mm, digits: 1)}~mm, #{fmt(ca_lo_s_br.time_mean_paw_mm, digits: 1)}–#{fmt(ca_hi_s_br.time_mean_paw_mm, digits: 1)}~mm under higher-transpiration split N; @fig-site-cases~a), though minimum dry-season PAW still hits 0.0~mm at every dry-season quarterly snapshot (months 6, 9, 18, 21, 30, and 33) in every branch. The 2×2 vector diagram cleanly separates the robust operational lever from pedotransfer uncertainty (@fig-site-cases~b): under Day-1 N, convective storms flush #{fmt(ca_hi_d.leached_n_kg_ha, digits: 1)}–#{fmt(ca_b.leached_n_kg_ha, digits: 1)}~kg~N~ha⁻¹ of total mineral N (equal to 97–98% of the 100~kg~N~ha⁻¹ dose, tracked as total pool drainage alongside 150~kg~N~ha⁻¹ initial organic N rather than an isotope tracer) below the 0.30~m topsoil before roots establish, while amendment trims leaching by only 0.4–1.7~kg~N~ha⁻¹ at default $k_"om"$ and lifts live carbon by +#{fmt(live_c_gain_day1_def_pct, digits: 0)}% (+#{fmt(live_c_gain_day1_lo_pct, digits: 0)}% to +#{fmt(live_c_gain_day1_hi_pct, digits: 0)}%). Switching untreated sand to *split-season nitrogen alone* nearly doubles three-year live carbon from #{fmt(ca_b.live_c_mg_ha)} to *#{fmt(ca_bs.live_c_mg_ha)}~Mg~C~ha⁻¹* (+#{fmt(live_c_gain_sand_split_pct, digits: 0)}%, invariant to $k_"om"$), while adding N-free amendment on top lifts closing live carbon a further +#{fmt(live_c_amend_over_split_def_pct, digits: 0)}% (+#{fmt(live_c_amend_over_split_lo_pct, digits: 0)}% to +#{fmt(live_c_amend_over_split_hi_pct, digits: 0)}%, reaching #{fmt(ca_lo_s.live_c_mg_ha)}–#{fmt(ca_hi_s.live_c_mg_ha)}~Mg~C~ha⁻¹). Even with split dosing, 79–84~kg~N~ha⁻¹ still leaches below 0.30~m (#{fmt(ca_bs.leached_n_kg_ha, digits: 1)}~kg~N~ha⁻¹ on untreated sand, #{fmt(ca_hi_s.leached_n_kg_ha, digits: 1)}–#{fmt(ca_lo_s.leached_n_kg_ha, digits: 1)}~kg~N~ha⁻¹ amended, since `soil-quality` treats topsoil percolation as lost without subsoil recapture), and year-3 LAI reaches only #{fmt(ca_s.stand_lai)}~m²~m⁻² (#{fmt(ca_s.understory_par_pct, digits: 0)}% open-sky PAR still reaching the ground).

== Case B: Shaded Urban Courtyard (Cool-Season Check, 0.09 ha, 7 d)

A low-LAI 30 × 30~m mixed courtyard in Londrina, Paraná (23.31° S) is framed by 3D building wings casting northern winter shadows (without roof-runoff routing) and holds a 50-plant mixed stand (6 trees 4.5–7~m tall, 6 palms 3.0–3.8~m tall, herbs, and grass tufts) clustered in #{cb_pcells} of #{cb_tcells} cells (opening stand LAI #{fmt(cb_lai0)}, leaving > 87% bare soil) under a cool, humid 7-day July weather record (mean #{fmt(cb_w.mean_temp_c, digits: 1)} °C, RH #{fmt(cb_w.min_rh_pct, digits: 0)}–#{fmt(cb_w.max_rh_pct, digits: 0)}%, #{fmt(cb_w.total_rain_mm, digits: 1)}~mm shower; daily means stepped hourly, making absolute ET conservative). On bare soil, direct evaporation removes #{fmt-int(cb_b.soil_evap_m3 * 1000.0)}~L (#{fmt(cb_b.soil_evap_m3)}~m³) while plants transpire just #{fmt(cb_b.transpiration_m3 * 1000.0, digits: 1)}~L: nearly 25~L evaporates from bare ground for every 1~L transpired ($T$/ET = #{fmt(cb_b.t_over_et_pct, digits: 1)}%, _Computed_; @fig-site-cases~c).

Applying 13.2~Mg~C~ha⁻¹ of surface mulch cuts bare-soil evaporation by *#{fmt(evap_saved_lo_pct, digits: 0)}–#{fmt(evap_saved_hi_pct, digits: 0)}%* across a 35–65% mulch-shield sensitivity bracket (−#{fmt(evap_saved_fao_pct, digits: 0)}% at FAO-56's 50% cap; −#{fmt(evap_saved_pct, digits: 1)}% or #{fmt-int(evap_saved_l)}~L at EcoSim's default), lifting $T$/ET 1.4–2.4× to #{fmt(cb_m_lo.t_over_et_pct, digits: 1)}–#{fmt(cb_m_hi.t_over_et_pct, digits: 1)}%. Adding three irrigation pulses (40~L per planted cell on days 2, 4, 6; 3,480~L total) raises plant transpiration by only +2.3~L (+#{fmt(transp_irr_gain_pct, digits: 1)}%) and GPP by +#{fmt(gpp_irr_gain_lo_pct, digits: 1)}–#{fmt(gpp_irr_gain_hi_pct, digits: 1)}% across the entire shield bracket because the profile starts moist (80% of field capacity, well above EcoSim's 72.5% stress threshold) during a mild winter week. Routine winter watering is therefore redundant on moist low-LAI mixed courtyards, whereas shallow new transplants, compacted urban pits, or dry summer heatwaves would push roots below stress thresholds and reverse that verdict.

#figure(
  image("../build/figures/fig5_site_counterfactuals.svg", width: 100%),
  caption: [Site-scale counterfactual trade-offs across Cases A and B. (a) Case A plant-available water (PAW) over 36 months comparing Day-1 N amended + mulched (10× $k_"om"$ envelope; mean 15.0~mm) against degraded sand (10.7~mm), with all six dry-season quarterly snapshots hitting 0.0~mm (Split-N amended mean PAW is 13.8~mm, 13.4–17.0~mm across the bracket). (b) Case A 2×2 vector diagram in (leached N, closing live C) space showing split-season N driving most of the live-carbon gain (+8.0~Mg~C~ha⁻¹, invariant to $k_"om"$). (c) Case B 7-day courtyard water fate (Liters, alongside a 5.4~mm ≈ 4,900~L Day-7 rain shower) contrasting 2,780~L saved by surface mulch against 3,480~L of winter irrigation adding just +2.3~L of transpiration.],
) <fig-site-cases>

== Case C: Atlantic Forest Reserve (10,000 ha, 30-Year Wildfire Ensemble)

Across a 10,000 ha Mixed Ombrophilous (_Araucaria_) Forest mosaic (20 × 20 cells of 25 ha, 103.4~Mg~C~ha⁻¹ opening live C, 660~stems~ha⁻¹) under a stationary stochastic wildfire regime (fixed ignition and spread probabilities paired with 7-year rainfall dips to trees; $n = 20$ paired fire-RNG seeds; cumulative passive burned area #{fmt-int(cc_p.burned_ha.mean)}~ha, ≈ 15-year return interval), we compare passive protection against: (i) a 500~m low-fuel buffer corridor cleared at year 2 (5% of area) plus two 20% selective-thinning passes (years 3 and 15) across 190 alternating checkerboard cells (47.5% of reserve, 90% of cut wood exported), and (ii) periodic _Araucaria angustifolia_ enrichment planting across those same 190 cells (160~stems~ha⁻¹ local density at years 6, 16, 24). All per-hectare stocks and exports below are reserve-wide means. Because the cohort tier trails simple baselines on unseen FIA stands (Section 3.2) and uses legacy direct seed-to-cohort recruitment with fixed CUE, Case C serves as a _structural sensitivity study_ (_Calibrated_ cohorts with _Stated_ prescriptions).

Under passive protection, intense wildfire drops mean stem density from 660 to #{fmt(cc_p.closing_stems_per_ha.mean, digits: 0)}~stems~ha⁻¹, combusting #{fmt(cc_p.combusted_c_mg_ha.mean, digits: 1)}~Mg~C~ha⁻¹ and building #{fmt(cc_p.closing_necromass_c_mg_ha.mean, digits: 1)} ± #{fmt(cc_p.closing_necromass_c_mg_ha.ci95_halfwidth, digits: 1)}~Mg~C~ha⁻¹ of dead fuel (from zero opening necromass, which inflates absolute stock gains across all arms). Buffer clearing plus thinning trims burned area by < 1% ($Delta = #{fmt(cc_d.thinning_minus_passive_burned_ha.mean, digits: 0)} plus.minus #{fmt(cc_d.thinning_minus_passive_burned_ha.ci95_halfwidth, digits: 0)}$~ha, because cellular fires both flank a single linear corridor and cross zero-fuel cells at `fire.rs`'s 0.25 residual spread-probability floor), yet unanimously lowers closing dead fuel across all 20 seeds by #{fmt(necro_cut_pct, digits: 1)}% ($Delta = #{fmt(cc_d.thinning_minus_passive_necromass_mg_ha.mean, digits: 1)} plus.minus #{fmt(cc_d.thinning_minus_passive_necromass_mg_ha.ci95_halfwidth, digits: 1)}$~Mg~C~ha⁻¹) and cuts mean wildfire emissions by #{fmt(combust_cut_pct, digits: 1)}% ($Delta = #{fmt(cc_d.thinning_minus_passive_combusted_c_mg_ha.mean, digits: 1)} plus.minus #{fmt(cc_d.thinning_minus_passive_combusted_c_mg_ha.ci95_halfwidth, digits: 1)}$~Mg~C~ha⁻¹, though one stochastic seed reaches +#{fmt(cc_d.thinning_minus_passive_combusted_c_mg_ha.max, digits: 1)}~Mg~C~ha⁻¹; @fig-case-c).

Separating on-site Net Ecosystem Carbon Balance (NECB, where harvest is a loss) from system carbon including retained HWP produces a sharp continuous policy curve (@fig-case-c~b): buffer + thinning lowers on-site live + dead carbon by *#{fmt(cc_d.thinning_minus_passive_onsite_necb_mg_ha.mean, digits: 1)} ± #{fmt(cc_d.thinning_minus_passive_onsite_necb_mg_ha.ci95_halfwidth, digits: 1)}~Mg~C~ha⁻¹* while exporting #{fmt(cc_t.exported_wood_c_mg_ha.mean, digits: 1)}~Mg~C~ha⁻¹ of merchantable stem wood (#{fmt(cc_t.corridor_clear_export_c_mg_ha.mean, digits: 1)}~Mg~C~ha⁻¹ from the 85% merchantable recovery of `CutFirebreak`, with cleared foliage, roots, and 85% of corridor fuels oxidized directly to the atmosphere). Crediting 100% HWP permanence lifts system carbon by *+#{fmt(cc_d.thinning_minus_passive_necb_mg_ha.mean, digits: 1)} ± #{fmt(cc_d.thinning_minus_passive_necb_mg_ha.ci95_halfwidth, digits: 1)}~Mg~C~ha⁻¹*, whereas 50% retention flips net carbon negative (*#{fmt(cc_d.thinning_minus_passive_system_c_hwp50_mg_ha.mean, digits: 1)} ± #{fmt(cc_d.thinning_minus_passive_system_c_hwp50_mg_ha.ci95_halfwidth, digits: 1)}~Mg~C~ha⁻¹*); thinning beats passive protection on system carbon only if at least *#{fmt(cc_be, digits: 1)}%* (95% ensemble CI ≈ 70–81%) of exported merchantable timber remains stored at year 30. Periodic _Araucaria_ enrichment lifts _Araucaria_ density by *+#{fmt(cc_d.enrichment_minus_passive_araucaria_stems_ha.mean, digits: 0)} ± #{fmt(cc_d.enrichment_minus_passive_araucaria_stems_ha.ci95_halfwidth, digits: 0)}~stems~ha⁻¹* (+#{fmt(cc_d.enrichment_minus_passive_araucaria_pct.mean, digits: 1)} pp live-C share; @fig-case-c~a, bottom) without raising total stand carbon (#{fmt(cc_e.closing_live_c_mg_ha.mean, digits: 1)} vs. #{fmt(cc_p.closing_live_c_mg_ha.mean, digits: 1)}~Mg~C~ha⁻¹), bounded as an upper estimate because `EnrichPlant` initializes 3-year cohorts with adult-bark fire tolerance under shared guild physiology.

#figure(
  image("../build/figures/fig6_reserve_ensemble.svg", width: 100%),
  caption: [Case C 10,000 ha wildfire ensemble ($n = 20$ paired fire-RNG seeds, 30 yr). (a) Top: dead-fuel necromass showing both ± 95% CI of mean (inner band) and full 20-seed min–max spread (outer band); bottom: _Araucaria_ live-C share separating enrichment (+#{fmt(cc_d.enrichment_minus_passive_araucaria_pct.mean, digits: 1)} pp) from passive/thinning. (b) Top: continuous 0–100% HWP permanence policy curve crossing zero at *#{fmt(cc_be, digits: 1)}%* retention (95% CI ≈ 70–81%); bottom: paired physical fuel and wildfire-emission deltas showing ± 95% CI (thick) and full 20-seed min–max spread (thin).],
) <fig-case-c>

#figure(
  table(
    columns: (1.02fr, 0.94fr, 1.56fr, 1.34fr),
    align: (left, left, left, left),
    [*Case & Scale*], [*Uncertainty & Class*], [*Robust Decision Signal*], [*Dominant Scope Caveat*],
    [*A · Sandy Restoration* (0.0144 ha, 3 yr, 4 arms)], [10× $k_"om"$ sweep · _Calibrated_], [Split-season N nearly doubles live C (#{fmt(ca_b.live_c_mg_ha)}→#{fmt(ca_bs.live_c_mg_ha)}~Mg~C~ha⁻¹, invariant to $k_"om"$); N-free amendment + mulch adds +#{fmt(live_c_amend_over_split_lo_pct, digits: 0)}–#{fmt(live_c_amend_over_split_hi_pct, digits: 0)}% live C and lifts Day-1 N mean PAW +#{fmt(mean_paw_gain_lo_pct, digits: 0)}–#{fmt(mean_paw_gain_hi_pct, digits: 0)}%.], [Topsoil percolation drops leached N without subsoil recapture; every arm still hits 0.0~mm dry-season PAW.],
    [*B · Shaded Courtyard* (0.09 ha, 7 d, 3 arms)], [35–65% mulch shield · _Computed_ / _Calib._], [Mulch cuts bare-soil evaporation #{fmt(evap_saved_lo_pct, digits: 0)}–#{fmt(evap_saved_hi_pct, digits: 0)}% (−#{fmt-int(evap_saved_l)}~L default) and lifts $T$/ET 1.4–2.4× (#{fmt(cb_m_lo.t_over_et_pct, digits: 1)}–#{fmt(cb_m_hi.t_over_et_pct, digits: 1)}%); 3,480~L winter irrigation adds only +2.3~L transpiration (+#{fmt(gpp_irr_gain_lo_pct, digits: 1)}–#{fmt(gpp_irr_gain_hi_pct, digits: 1)}% GPP).], [Mild humid winter week on moist (80% FC) soil; dry summer heatwaves or shallow new transplants would reverse irrigation value.],
    [*C · Forest Reserve* (10,000 ha, 30 yr, 3 arms)], [20 paired fire-RNG seeds + 0–100% HWP · _Calib._ / _Stated_], [Thinning cuts dead fuel −#{fmt(calc.abs(cc_d.thinning_minus_passive_necromass_mg_ha.mean), digits: 1)} ± #{fmt(cc_d.thinning_minus_passive_necromass_mg_ha.ci95_halfwidth, digits: 1)}~Mg~C~ha⁻¹ (20/20 seeds) but beats passive on system C only above *#{fmt(cc_be, digits: 1)}%* (≈ 70–81% CI) HWP retention; enrichment adds +#{fmt(cc_d.enrichment_minus_passive_araucaria_stems_ha.mean, digits: 0)} ± #{fmt(cc_d.enrichment_minus_passive_araucaria_stems_ha.ci95_halfwidth, digits: 0)} _Araucaria_ stems ha⁻¹.], [Structural sensitivity study: fixed CUE, zero opening necromass, semi-permeable firebreak corridor (0.25 spread floor), adult-bark enrichment cohorts, and uncalibrated cohort pace.],
  ),
  caption: [Cross-scale decision synthesis across all counterfactual branches. Maximum relative carbon conservation residual across all 24 reported branch and sensitivity records (81 total simulations including the 60 Case C ensemble runs) is #fmt-sci(max_rel_c_all) (all $< 10^(-14)$; Case C $< 10^(-15)$).],
) <tbl-cases>
