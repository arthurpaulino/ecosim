#import "../lib/data.typ": *

#let pue_sup = bio.axis_a_puechabon.supplied_oak_lai
#let pue_cpl = bio.axis_a_puechabon.coupled_two_leaf
#let pue_shed = bio.axis_a_puechabon.coupled_two_leaf_shedding
#let dv_def = bio.axis_c_dois_vizinhos.arms.default
#let dv_pio = bio.axis_c_dois_vizinhos.arms.pioneer_wood
#let dv_m12 = dv_def.heights_6m_steps.find(h => h.month == 12).height_m
#let dv_m12_obs = 0.82
#let dv_m12_overshoot = dv_m12 - dv_m12_obs
#let sh_2d = bio.axis_d_shorea_south_368.spatial_2d_light_default
#let sh_2d_p = bio.axis_d_shorea_south_368.spatial_2d_light_plastic
#let sh_1d = bio.axis_d_shorea_south_368.isolated_3x6_default
#let pl = bio.axis_b_plumber2_22
#let pl_sites = pl.sites
#let pl_dev = pl.summary_development_8
#let pl_int = pl.summary_intermediate_6
#let pl_fin = pl.summary_unseen_final_8
#let pl_all = pl.summary_all_22
#let pl_fin_sites = pl_sites.filter(s => s.split == "unseen_final_8")
#let fin_wins_3km27_dev = pl_fin_sites.filter(s => s.coupled_wet_et_rmse < s.plumber_3km27_dev_et_rmse).len()
#let fin_wins_3km27_loso = pl_fin_sites.filter(s => s.coupled_wet_et_rmse < s.plumber_3km27_loso_et_rmse).len()
#let all_wins_3km27_loso = pl_sites.filter(s => s.coupled_wet_et_rmse < s.plumber_3km27_loso_et_rmse).len()
#let ed2_gyf = pl.ed2_amazon_comparison.at("GF-Guy")
#let ed2_tnf = pl.ed2_amazon_comparison.at("BR-Sa3")
#let gyf_gpp_bias_pct = ((ed2_gyf.ecosim_coupled_wet.annual_gpp_g_c_m2 - ed2_gyf.ecosim_coupled_wet.tower_gpp_dt_g_c_m2) / ed2_gyf.ecosim_coupled_wet.tower_gpp_dt_g_c_m2) * 100.0
#let tnf_gpp_bias_pct = ((ed2_tnf.ecosim_coupled_wet.annual_gpp_g_c_m2 - ed2_tnf.ecosim_coupled_wet.tower_gpp_dt_g_c_m2) / ed2_tnf.ecosim_coupled_wet.tower_gpp_dt_g_c_m2) * 100.0
#let tnf_ra_bias_pct = ((ed2_tnf.ecosim_coupled_wet.annual_plant_resp_g_c_m2 - ed2_tnf.published_longo2019_ed2.bottom_up_ra_g_c_m2_yr) / ed2_tnf.published_longo2019_ed2.bottom_up_ra_g_c_m2_yr) * 100.0
#let pue_cue = 1.0 - (pue_cpl.gpp.annual_plant_resp_g_c_m2 / pue_cpl.gpp.annual_gpp_g_c_m2)
#let pue_sup_gpp_bias_pct = ((pue_sup.gpp.annual_gpp_g_c_m2 - pue_sup.gpp.tower_dt_g_c_m2) / pue_sup.gpp.tower_dt_g_c_m2) * 100.0
#let pue_gpp_bias_pct = ((pue_cpl.gpp.annual_gpp_g_c_m2 - pue_cpl.gpp.tower_dt_g_c_m2) / pue_cpl.gpp.tower_dt_g_c_m2) * 100.0
#let pue_wood_drop_pct = ((pue_cpl.wood_increment_g_c_m2_yr.control - pue_cpl.wood_increment_g_c_m2_yr.dry) / pue_cpl.wood_increment_g_c_m2_yr.control) * 100.0
#let pue_obs_drought_red = pue_cpl.mean_drought_reduction_mm - pue_cpl.transpiration_scores_mm.reduction.bias
#let pue_obs_lai_drop_pct = ((pue_sup.mean_lai.control - pue_sup.mean_lai.dry) / pue_sup.mean_lai.control) * 100.0
#let pue_sim_lai_drop_pct = ((pue_cpl.mean_lai.control - pue_cpl.mean_lai.dry) / pue_cpl.mean_lai.control) * 100.0
#let pue_shed_lai_drop_pct = ((pue_shed.mean_lai.control - pue_shed.mean_lai.dry) / pue_shed.mean_lai.control) * 100.0
#let wet_vs_1lin_pct = ((pl_fin.mean_et_rmse_mm_day.plumber_1lin_loso - pl_fin.mean_et_rmse_mm_day.coupled_wet) / pl_fin.mean_et_rmse_mm_day.plumber_1lin_loso) * 100.0
#let fin_blind_wins_3km27_loso = pl_fin_sites.filter(s => s.coupled_unanchored_wet_et_rmse < s.plumber_3km27_loso_et_rmse).len()

#let sb_vicosa_open = find-sb("seu-nico-light (development) canopy openness")
#let sb_vicosa_lai = find-sb("seu-nico-light (development) leaf area index")
#let sb_fia_vt = find-sb("Vermont, northern hardwoods")
#let sb_fia_wv = find-sb("West Virginia, Appalachian hardwoods")
#let sb_fia_sc = find-sb("South Carolina, pine and hardwood")
#let sb_fia_trees_n = sb_fia_vt.n + sb_fia_wv.n + sb_fia_sc.n
#let sb_fia_nj_agb = find-sb("fia-nj (held_out) live AGB carbon change")
#let sb_stated_wins = sb.rows.filter(r => r.class == "stated" and r.winner == "engine").len()

#let pers_baselines = (
  "tower_yesterday", "tower_climatology", "fixed_initial", "previous_interval",
  "persistence", "prior_trend", "same_level_2016", "persist_year_one",
  "pooled_early_survival", "no_change", "no_losses", "no_further_loss",
)
#let sb_scored = sb.rows.filter(r => r.winner != "unscored" and r.winner != "no_baseline")
#let sb_pers_rows = sb_scored.filter(r => pers_baselines.contains(r.best_baseline))
#let sb_pers_w = sb_pers_rows.filter(r => r.winner == "engine").len()
#let sb_pers_l = sb_pers_rows.filter(r => r.winner == "baseline").len()
#let sb_plan_rows = sb_scored.filter(r => not pers_baselines.contains(r.best_baseline))
#let sb_plan_n = sb_plan_rows.len()
#let sb_plan_w = sb_plan_rows.filter(r => r.winner == "engine").len()
#let sb_plan_t = sb_plan_rows.filter(r => r.winner == "tie").len()
#let sb_plan_l = sb_plan_rows.filter(r => r.winner == "baseline").len()

#let sb_tw_rows = sb.rows.filter(r => r.outcome.contains("daily evapotranspiration, tower weather"))
#let final_8_names = ("AU-Gin", "AU-GWW", "AU-TTE", "US-SRG", "US-Var", "IT-Noe", "AU-Ctr", "AU-Cow")
#let sb_f8_rows = sb_tw_rows.filter(r => final_8_names.any(code => r.outcome.starts-with(code)))
#let sb_f8_wins = sb_f8_rows.filter(r => r.winner == "engine").len()
#let sb_f8_within_10 = sb_f8_rows.filter(r => r.delta_pct <= 10.0).len()
#let uscrn_names = ("GA_Brunswick", "GA_Newton_11", "GA_Newton_8", "NC_Asheville", "SC_Blackville", "SC_McClellanville", "NC_Durham")
#let sb_uscrn = sb.rows.filter(r => uscrn_names.any(code => r.outcome.starts-with(code)))
#let sb_uscrn_losses = sb_uscrn.filter(r => r.winner == "baseline").len()
#let sb_uscrn_max_rmse = calc.max(..sb_uscrn.filter(r => r.winner == "baseline").map(r => r.engine_rmse))

= Empirical Evaluation and Diagnostic Failure Modes

A mechanistic simulator earns trust only when tested directly against field measurements. We evaluate EcoSim v0.1.0 offline across two complementary tracks: multi-biome biophysical benchmarks probing geographic transfer and coupled mechanisms (`nature validate` / `nature bio-accuracy`, Section 3.1), and a standing #{sb.summary.total_rows}-outcome empirical scoreboard comparing EcoSim head-to-head against simple statistical and simplified-physics baselines (`nature scoreboard`, Section 3.2). Throughout, we distinguish _in-sample_ sites (inspected during engine formulation) from _unseen_ sites reserved strictly for generalization.

== Multi-Biome Biophysical Benchmarks

=== Global Flux Towers and PLUMBER1-Style Empirical Ladder: 22 Snow-Free Sites
To test geographic transfer beyond a single biome, we evaluate 22 snow-free eddy-covariance towers from PLUMBER2 @ukkola2022plumber2 (one scored year per tower, 365–366 days) spanning arid shrublands, grasslands, savannas, Mediterranean woodlands, and tropical rainforests (cold sites are excluded because v0.1.0 lacks snowpack; note also that eddy-covariance towers carry a 15–25% surface energy-balance closure gap). Evaluation follows EcoSim's zero-overlap three-way split: *8 in-sample towers* (used during root-depth formulation), *6 intermediate towers* (scored during earlier protocol design), and *8 strictly unseen final towers* (Gingin, Great Western Woodlands, Ti Tree East, Santa Rita, Vaira Ranch, Arca di Noè, Cape Tribulation, and Cow Bay). Coupled runs initialize at month-1 MODIS LAI and cap canopy leaf area at each site's MODIS maximum (MODIS-anchored), enabling `seasonal-canopy` `radiation_flush` on the five energy-limited tropical broadleaf evergreen towers; a separate blind-prior arm removes all site MODIS LAI inputs. To anchor EcoSim against community empirical rules @best2015plumber, we build a PLUMBER1-style daily re-implementation on uncorrected daily tower ET (1 year per site; 2,920 in-sample days) trained via leave-one-site-out (LOSO) across all 22 towers and separately on the 8 in-sample towers: `1lin` (linear regression on downward shortwave), `2lin` (shortwave plus air temperature), and `3km27` (27-cluster farthest-point k-means on standardized shortwave, air temperature, and relative humidity with per-cluster linear regression and a global fallback for clusters under six days). This does not cover PLUMBER2's stronger half-hourly models (`6km729`, `6km729lag`, random forests, and LSTMs) @abramowitz2024plumber2mip.

Two headline findings and clear limits emerge across the four splits (@fig-plumber and @tbl-plumber-splits). First, coupling `wet-weather` rainfall interception (0.20~mm per unit LAI) to `two-leaf-canopy` improves *all 8 unseen final towers*, slashing coupled ET RMSE by 21% from #{fmt(pl_fin.mean_et_rmse_mm_day.coupled)} to *#{fmt(pl_fin.mean_et_rmse_mm_day.coupled_wet)}~mm~d⁻¹* (resolving tropical-rainforest interception errors at Cape Tribulation, #{fmt(pl_sites.find(s => s.site == "AU-Ctr").coupled_et_rmse)}→#{fmt(pl_sites.find(s => s.site == "AU-Ctr").coupled_wet_et_rmse)}~mm~d⁻¹, and Cow Bay, #{fmt(pl_sites.find(s => s.site == "AU-Cow").coupled_et_rmse)}→#{fmt(pl_sites.find(s => s.site == "AU-Cow").coupled_wet_et_rmse)}~mm~d⁻¹). On those 8 unseen towers, MODIS-anchored coupled + wet beats prescribed dry MODIS LAI (#{fmt(pl_fin.mean_et_rmse_mm_day.supplied_lai)}~mm~d⁻¹) by 16% and outperforms our PLUMBER1-style daily ladder: `1lin` (#{fmt(pl_fin.mean_et_rmse_mm_day.plumber_1lin_loso)}~mm~d⁻¹ LOSO, −#{fmt(wet_vs_1lin_pct, digits: 0)}%), `2lin` (#{fmt(pl_fin.mean_et_rmse_mm_day.plumber_2lin_loso)}~mm~d⁻¹), and nonlinear `3km27` (#{fmt(pl_fin.mean_et_rmse_mm_day.plumber_3km27_loso)}~mm~d⁻¹ LOSO / #{fmt(pl_fin.mean_et_rmse_mm_day.plumber_3km27_dev)}~mm~d⁻¹ in-sample trained, winning #{fin_wins_3km27_loso}/8 unseen towers against both). Across the four splits, coupled + wet beats `3km27` LOSO on three of four splits (in-sample #{fmt(pl_dev.mean_et_rmse_mm_day.coupled_wet)} vs. #{fmt(pl_dev.mean_et_rmse_mm_day.plumber_3km27_loso)}, unseen final #{fmt(pl_fin.mean_et_rmse_mm_day.coupled_wet)} vs. #{fmt(pl_fin.mean_et_rmse_mm_day.plumber_3km27_loso)}, and all-22 #{fmt(pl_all.mean_et_rmse_mm_day.coupled_wet)} vs. #{fmt(pl_all.mean_et_rmse_mm_day.plumber_3km27_loso)}~mm~d⁻¹, winning #{all_wins_3km27_loso}/22 sites) and beats in-sample-trained `3km27` on two of four (unseen final and all-22, trailing on in-sample #{fmt(pl_dev.mean_et_rmse_mm_day.coupled_wet)} vs. #{fmt(pl_dev.mean_et_rmse_mm_day.plumber_3km27_dev)}~mm~d⁻¹), while losing against both on the 6 intermediate towers (#{fmt(pl_int.mean_et_rmse_mm_day.coupled_wet)} vs. #{fmt(pl_int.mean_et_rmse_mm_day.plumber_3km27_loso)}~mm~d⁻¹ LOSO / #{fmt(pl_int.mean_et_rmse_mm_day.plumber_3km27_dev)} in-sample trained), driven by strong positive ET bias (+1.28~mm~d⁻¹, coupled LAI 2.21 vs. 1.53 MODIS) at Puéchabon and wet-canopy over-evaporation at Tapajós (#{fmt(pl_sites.find(s => s.site == "BR-Sa3").coupled_et_rmse)}→#{fmt(pl_sites.find(s => s.site == "BR-Sa3").coupled_wet_et_rmse)}~mm~d⁻¹). Second, removing *all* site MODIS LAI inputs and initializing solely from biome-generic land-cover priors widens annual LAI MAE from #{fmt(pl_fin.coupled_lai_mae_vs_modis)} to #{fmt(pl_fin.coupled_unanchored_lai_mae_vs_modis)}~m²~m⁻², yet with wet-canopy interception still reaches a mean of *#{fmt(pl_fin.mean_et_rmse_mm_day.coupled_unanchored_wet)}~mm~d⁻¹* on the 8 unseen towers, matching prescribed dry MODIS LAI and beating `3km27` on the unseen-8 mean (winning #{fin_blind_wins_3km27_loso}/8 towers vs. LOSO, median 1.13 vs. 1.08~mm~d⁻¹, while trailing slightly across all 22 towers at #{fmt(pl_all.mean_et_rmse_mm_day.coupled_unanchored_wet)} vs. #{fmt(pl_all.mean_et_rmse_mm_day.plumber_3km27_loso)}~mm~d⁻¹). Seasonal wet-versus-dry LAI direction remains weak (#{pl_fin.season_direction_matches}/8 unseen towers, #{pl_all.season_direction_matches}/22 overall).

#figure(
  image("../build/figures/fig2_plumber2.svg", width: 100%),
  caption: [Global flux-tower transfer across 22 snow-free PLUMBER2 sites. (a) True 1:1 comparison of MODIS-anchored coupled EcoSim vs. MODIS annual-mean LAI across the 8 in-sample, 6 intermediate, and 8 strictly unseen final towers. (b) Connected dry-to-wet canopy ET RMSE improvements across all 8 unseen final towers (bottom row: all-22 LOSO mean), plotted alongside blind biome-prior + wet EcoSim and PLUMBER1-style daily `3km27` (LOSO); vertical dashed lines mark 8-site means.],
) <fig-plumber>

#figure(
  table(
    columns: (auto, 1fr, 1fr, 1fr, 1fr, 1fr, 1fr, 1fr, 1fr),
    align: (left, right, right, right, right, right, right, right, right),
    inset: (x: 4.2pt, y: 4.5pt),
    [*PLUMBER2 Split*], [*Cpl + Wet*], [*Blind + Wet*], [*Cpl Dry*], [*MODIS Dry*], [*`3km27`*], [*`2lin`*], [*`1lin`*], [*LAI MAE*],
    [In-sample ($n = 8$)], [*#{fmt(pl_dev.mean_et_rmse_mm_day.coupled_wet)}*], [#{fmt(pl_dev.mean_et_rmse_mm_day.coupled_unanchored_wet)}], [#{fmt(pl_dev.mean_et_rmse_mm_day.coupled)}], [#{fmt(pl_dev.mean_et_rmse_mm_day.supplied_lai)}], [#{fmt(pl_dev.mean_et_rmse_mm_day.plumber_3km27_loso)}], [#{fmt(pl_dev.mean_et_rmse_mm_day.plumber_2lin_loso)}], [#{fmt(pl_dev.mean_et_rmse_mm_day.plumber_1lin_loso)}], [#{fmt(pl_dev.coupled_lai_mae_vs_modis)}],
    [Intermediate ($n = 6$)], [#{fmt(pl_int.mean_et_rmse_mm_day.coupled_wet)}], [#{fmt(pl_int.mean_et_rmse_mm_day.coupled_unanchored_wet)}], [#{fmt(pl_int.mean_et_rmse_mm_day.coupled)}], [#{fmt(pl_int.mean_et_rmse_mm_day.supplied_lai)}], [*#{fmt(pl_int.mean_et_rmse_mm_day.plumber_3km27_loso)}*], [#{fmt(pl_int.mean_et_rmse_mm_day.plumber_2lin_loso)}], [#{fmt(pl_int.mean_et_rmse_mm_day.plumber_1lin_loso)}], [#{fmt(pl_int.coupled_lai_mae_vs_modis)}],
    [Unseen final ($n = 8$)], [*#{fmt(pl_fin.mean_et_rmse_mm_day.coupled_wet)}*], [#{fmt(pl_fin.mean_et_rmse_mm_day.coupled_unanchored_wet)}], [#{fmt(pl_fin.mean_et_rmse_mm_day.coupled)}], [#{fmt(pl_fin.mean_et_rmse_mm_day.supplied_lai)}], [#{fmt(pl_fin.mean_et_rmse_mm_day.plumber_3km27_loso)}], [#{fmt(pl_fin.mean_et_rmse_mm_day.plumber_2lin_loso)}], [#{fmt(pl_fin.mean_et_rmse_mm_day.plumber_1lin_loso)}], [#{fmt(pl_fin.coupled_lai_mae_vs_modis)}],
    table.hline(stroke: 0.65pt + accent),
    [*All snow-free #box[($n = 22$)]*], [*#{fmt(pl_all.mean_et_rmse_mm_day.coupled_wet)}*], [#{fmt(pl_all.mean_et_rmse_mm_day.coupled_unanchored_wet)}], [#{fmt(pl_all.mean_et_rmse_mm_day.coupled)}], [#{fmt(pl_all.mean_et_rmse_mm_day.supplied_lai)}], [#{fmt(pl_all.mean_et_rmse_mm_day.plumber_3km27_loso)}], [#{fmt(pl_all.mean_et_rmse_mm_day.plumber_2lin_loso)}], [#{fmt(pl_all.mean_et_rmse_mm_day.plumber_1lin_loso)}], [#{fmt(pl_all.coupled_lai_mae_vs_modis)}],
  ),
  caption: [Multi-split PLUMBER2 ET RMSE (mm~d⁻¹) and MODIS-anchored coupled annual LAI MAE (m²~m⁻²) across all 22 snow-free towers. `Cpl + Wet` and `Cpl Dry` initialize at month-1 MODIS LAI and cap leaf area at site MODIS maximum; `Blind + Wet` uses biome priors only. PLUMBER1-style daily comparators (`3km27`, `2lin`, `1lin`) show leave-one-site-out (LOSO) scores across every split so all rows stay comparable; training strictly on the 8 in-sample towers yields #{fmt(pl_fin.mean_et_rmse_mm_day.plumber_3km27_dev)}, #{fmt(pl_fin.mean_et_rmse_mm_day.plumber_2lin_dev)}, and #{fmt(pl_fin.mean_et_rmse_mm_day.plumber_1lin_dev)}~mm~d⁻¹ on unseen-8 (and #{fmt(pl_dev.mean_et_rmse_mm_day.plumber_3km27_dev)} / #{fmt(pl_int.mean_et_rmse_mm_day.plumber_3km27_dev)}~mm~d⁻¹ for `3km27` on in-sample / intermediate). Bold marks the lowest coupled-growth or empirical ET RMSE per split.],
) <tbl-plumber-splits>

*Scoped comparison against published simulator benchmarks.* Because full PLUMBER2 MIP model submissions require registration at `modelevaluation.org` @abramowitz2024plumber2mip, we anchor EcoSim against two published literature references with explicit protocol disclosures. First, in the 170-site half-hourly PLUMBER2 MIP intercomparison, only half of participating global land surface models beat `3km27` on latent heat, and stand-alone ecosystem models showed broader spread than coupled Earth-system models @abramowitz2024plumber2mip; EcoSim beating our PLUMBER1-style daily `3km27` on 22 snow-free sites is encouraging, though direct ranking requires identical 170-site half-hourly forcing including snowpack and PLUMBER2's stronger `6km729`/RF/LSTM comparators. Second, we measure EcoSim on the same water and carbon metrics published for the demographic model ED-2.2 @longo2019ed2eval at two tropical rainforest sites: the same tower at Paracou (`GF-Guy`, in-sample, 2014) and a nearby sister tower at Tapajós (our selectively logged km 83 tower `BR-Sa3`, intermediate, 2003, located ≈ 16~km from the primary-forest km 67 tower `BR-Sa1` evaluated by #cite(<longo2019ed2eval>, form: "prose")\; @tbl-ed2) @saleska2009lba @restrepocoupe2013amazon @saleska2016flush @wu2016amazon. With wet-canopy interception, EcoSim matches ED-2.2's annual water-flux bias magnitude at Paracou (+#{fmt(ed2_gyf.ecosim_coupled_wet.et_bias_mm_day)} vs. #{fmt(ed2_gyf.published_longo2019_ed2.annual_et_bias_mm_day)}~mm~d⁻¹) and lands within one standard error of bottom-up autotrophic respiration (#{fmt-int(ed2_gyf.ecosim_coupled_wet.annual_plant_resp_g_c_m2)} vs. 2,800 ± 500~g~C~m⁻²~yr⁻¹; CUE = #{fmt(ed2_gyf.ecosim_coupled_wet.cue)}), while showing larger positive ET biases than ED-2.2 across the other three water rows (especially Tapajós dry season, +#{fmt(ed2_tnf.ecosim_coupled_wet.dry_season_et_bias_mm_day)} vs. +#{fmt(ed2_tnf.published_longo2019_ed2.dry_season_et_bias_mm_day)}~mm~d⁻¹), overshooting daytime-partitioned tower GPP by +#{fmt(gyf_gpp_bias_pct, digits: 0)}% at Paracou and +#{fmt(tnf_gpp_bias_pct, digits: 0)}% at Tapajós, and overpredicting km 67 bottom-up $R_a$ by +#{fmt(tnf_ra_bias_pct, digits: 0)}% (versus +57% for ED-2.2), reflecting unacclimated $Q_(10) = 2$ respiration and uniform generic photosynthetic capacity. By contrast, head-to-head benchmarking against LANDIS-II's regional wildfire, wind, and insect suites is not yet possible because v0.1.0 lacks insect outbreaks and bundled historical fire-perimeter records, while Section 3.2 evaluates EcoSim's cohort tier on eastern US USDA FIA plots.

#figure(
  table(
    columns: (1.08fr, 1.36fr, 0.86fr, 0.78fr, 0.72fr, 0.72fr),
    align: (left, left, right, right, right, right),
    [*Site (Split, Yr)*], [*Metric (Units)*], [*Obs. / Bottom-up*], [*ED-2.2*], [*EcoSim Wet*], [*EcoSim Dry*],
    table.cell(rowspan: 4, align: left + horizon)[*Paracou* (`GF-Guy`) \ #text(size: 7.5pt, fill: muted)[same tower, 2014]], [Annual ET bias (mm~d⁻¹)], [0.00], [#{fmt(ed2_gyf.published_longo2019_ed2.annual_et_bias_mm_day)}], [+#{fmt(ed2_gyf.ecosim_coupled_wet.et_bias_mm_day)}], [#{fmt(ed2_gyf.ecosim_coupled_dry.et_bias_mm_day)}],
    [Sep–Oct dry ET bias (mm~d⁻¹)], [0.00], [#{fmt(ed2_gyf.published_longo2019_ed2.dry_season_et_bias_mm_day)}], [+#{fmt(ed2_gyf.ecosim_coupled_wet.dry_season_et_bias_mm_day)}], [+#{fmt(ed2_gyf.ecosim_coupled_dry.dry_season_et_bias_mm_day)}],
    [Annual GPP (g~C~m⁻²~yr⁻¹)], [#{fmt-int(ed2_gyf.ecosim_coupled_wet.tower_gpp_dt_g_c_m2)}], [lower\*], [#{fmt-int(ed2_gyf.ecosim_coupled_wet.annual_gpp_g_c_m2)}], [#{fmt-int(ed2_gyf.ecosim_coupled_dry.annual_gpp_g_c_m2)}],
    [Autotrophic $R_a$ (g~C~m⁻²~yr⁻¹)], [2,800 ± 500], [2,370 ± 100], [#{fmt-int(ed2_gyf.ecosim_coupled_wet.annual_plant_resp_g_c_m2)}], [#{fmt-int(ed2_gyf.ecosim_coupled_dry.annual_plant_resp_g_c_m2)}],
    table.hline(stroke: 0.65pt + accent),
    table.cell(rowspan: 4, align: left + horizon)[*Tapajós* (`BR-Sa3`†) \ #text(size: 7.5pt, fill: muted)[sister tower, 2003]], [Annual ET bias (mm~d⁻¹)], [0.00], [+#{fmt(ed2_tnf.published_longo2019_ed2.annual_et_bias_mm_day)}], [+#{fmt(ed2_tnf.ecosim_coupled_wet.et_bias_mm_day)}], [#{fmt(ed2_tnf.ecosim_coupled_dry.et_bias_mm_day)}],
    [Aug–Nov dry ET bias (mm~d⁻¹)], [0.00], [+#{fmt(ed2_tnf.published_longo2019_ed2.dry_season_et_bias_mm_day)}], [+#{fmt(ed2_tnf.ecosim_coupled_wet.dry_season_et_bias_mm_day)}], [+#{fmt(ed2_tnf.ecosim_coupled_dry.dry_season_et_bias_mm_day)}],
    [Annual GPP (g~C~m⁻²~yr⁻¹)], [#{fmt-int(ed2_tnf.ecosim_coupled_wet.tower_gpp_dt_g_c_m2)}], [matched\*], [#{fmt-int(ed2_tnf.ecosim_coupled_wet.annual_gpp_g_c_m2)}], [#{fmt-int(ed2_tnf.ecosim_coupled_dry.annual_gpp_g_c_m2)}],
    [Autotrophic $R_a$ (g~C~m⁻²~yr⁻¹)], [1,500 ± 400†], [2,360 ± 90†], [#{fmt-int(ed2_tnf.ecosim_coupled_wet.annual_plant_resp_g_c_m2)}], [#{fmt-int(ed2_tnf.ecosim_coupled_dry.annual_plant_resp_g_c_m2)}],
  ),
  caption: [Water and carbon comparison between EcoSim v0.1.0 (single bundled PLUMBER2 years; Paracou in-sample, Tapajós intermediate) and multi-year ED-2.2 evaluations @longo2019ed2eval. †Paracou compares the same tower (`GF-Guy`), whereas Tapajós compares EcoSim at selectively logged km 83 (`BR-Sa3`) against ED-2.2 and Malhi et al. (2009) bottom-up $R_a$ at primary-forest km 67 (`BR-Sa1`, ≈ 16~km away, Table 1 of #cite(<longo2019ed2eval>, form: "prose")). Observed GPP reports daytime-partitioned (DT) tower totals (nighttime NT totals: #{fmt-int(ed2_gyf.ecosim_coupled_wet.tower_gpp_nt_g_c_m2)} and #{fmt-int(ed2_tnf.ecosim_coupled_wet.tower_gpp_nt_g_c_m2)}~g~C~m⁻²~yr⁻¹). \*Fig. 5a of #cite(<longo2019ed2eval>, form: "prose") reports ED-2.2 multi-year GPP qualitatively rather than as a 2014/2003 single-year sum.],
) <tbl-ed2>

=== Multi-Biome Mechanistic Stress Tests (Drought, Frost, and 2D Crowns)
Beyond flux-tower ET, three site-level stress tests probe coupled drought shedding, subtropical establishment, and spatial neighbor shading (@fig-sites):

*Mediterranean oak drought: Puéchabon, France (in-sample).* At FLUXNET station FR-Pue (evergreen _Quercus ilex_ over fractured karstic limestone, 2004–2007), rain-excluding troughs @limousin2008puechabon @limousin2009puechabon @rodriguezcalcerrada2014puechabon test water–carbon coupling across four contrasting years (@fig-sites~a). With observed treatment-mean LAI fixed (1.89 control, 1.55 dry), EcoSim reproduces dry-plot transpiration closely (mean 291.6 vs. 291.3~mm~yr⁻¹ observed, bias +#{fmt(pue_sup.transpiration_scores_mm.dry.bias)}~mm~yr⁻¹), while underpredicting control transpiration (−#{fmt(calc.abs(pue_sup.transpiration_scores_mm.control.bias), digits: 1)}~mm~yr⁻¹) and overshooting annual DT GPP by +#{fmt(pue_sup_gpp_bias_pct, digits: 0)}%. Coupling dynamic growth and pipe-model respiration similarly overshoots annual DT GPP by +#{fmt(pue_gpp_bias_pct, digits: 0)}%, keeps plant respiration ($R_a = #{fmt-int(pue_cpl.gpp.annual_plant_resp_g_c_m2)}$~g~C~m⁻²~yr⁻¹; $"CUE" = #{fmt(pue_cue)}$) below tower $R_"eco"$ (#{fmt-int(pue_cpl.gpp.tower_reco_g_c_m2)}~g~C~m⁻²~yr⁻¹), and cuts wood growth by #{fmt(pue_wood_drop_pct, digits: 1)}% under drought (though control wood increment, #{fmt-int(pue_cpl.wood_increment_g_c_m2_yr.control)}~g~C~m⁻²~yr⁻¹, exceeds the 14–170~g~C~m⁻²~yr⁻¹ field range), while monthly scoring exposes seasonal bias cancellation: spring (Apr–Jun) GPP runs +#{fmt(pue_cpl.gpp.spring_apr_jun_dt_bias_g_c_m2_day)}~g~C~m⁻²~d⁻¹ high while summer (Jul–Aug) runs #{fmt(pue_cpl.gpp.summer_jul_aug_dt_bias_g_c_m2_day)}~g~C~m⁻²~d⁻¹ low (@fig-sites~a, bottom). Without threshold shedding, coupled growth drops only #{fmt(pue_sim_lai_drop_pct, digits: 0)}% of LAI (#{fmt(pue_cpl.mean_drought_reduction_mm, digits: 1)} vs. #{fmt(pue_obs_drought_red, digits: 1)}~mm~yr⁻¹ observed drop; dry RMSE #{fmt(pue_cpl.transpiration_scores_mm.dry.rmse, digits: 1)}~mm~yr⁻¹). Enabling `seasonal-canopy` partial drought shedding raises leaf loss 1.7× (4% to #{fmt(pue_shed_lai_drop_pct, digits: 0)}%) and lowers dry RMSE to #{fmt(pue_shed.transpiration_scores_mm.dry.rmse, digits: 1)}~mm~yr⁻¹ (reduction RMSE #{fmt(pue_cpl.transpiration_scores_mm.reduction.rmse, digits: 1)}→#{fmt(pue_shed.transpiration_scores_mm.reduction.rmse, digits: 1)}~mm~yr⁻¹), while matching the full #{fmt(pue_obs_lai_drop_pct, digits: 0)}% oak leaf drop @limousin2009puechabon still requires explicit xylem cavitation and karstic fissure storage.

*Subtropical restoration: Dois Vizinhos, Brazil (in-sample).* Over 42 months of native pioneer growth (_Trema micranthum_, widely published as _T. micrantha_) in Paraná @stolarski2018trema @calzavara2019seedlings driven by NASA POWER weather (a 6~m² monoculture with survival fixed at 1.0, isolated from the 70-species field mix), EcoSim reaches #{fmt(dv_def.closing_height_m)}~m under default wood density (#{fmt(dv_pio.closing_height_m)}~m with lighter pioneer wood), matching the #{fmt(bio.axis_c_dois_vizinhos.observed_month_42_height_m)}~m month-42 field mean (@fig-sites~b) and closing at LAI #{fmt(dv_def.closing_stand_lai)}~m²~m⁻² (#{fmt(dv_def.closing_understory_light_pct, digits: 1)}% understory PAR). Post-closure monthly means (months 25–42) track coarse ≈ 50~km MERRA-2 reanalysis @gelaro2017merra2 within #{fmt(dv_def.transpiration_rmse_vs_merra2_mm_day)}~mm~d⁻¹ on transpiration (total ET RMSE #{fmt(dv_def.et_rmse_vs_merra2_mm_day)}~mm~d⁻¹, 42% of mean). Every earlier census (months 6–36) is overpredicted by +0.44 to +#{fmt(dv_m12_overshoot, digits: 2)}~m, exposing sharp unmodeled disturbance limits: an acute month-12 winter frost knocked field height to #{fmt(dv_m12_obs)}~m and forced replanting @stolarski2018trema, and a second field dip occurred at month 36 (4.65→4.21~m), before heights converged at month 42.

*Tropical crown competition: Central Kalimantan, Indonesia (unseen spatial test).* On the southern block of a mapped 3~m × 6~m _Shorea macrophylla_ progeny trial @tani2023shorea @tani2023shoreadata tracking $N = 368$ trees from ages 4 to 7 over 2010–2012 (distinct from the longitudinal age 7→9 scoreboard check), switching from isolated 1D `two-leaf-canopy` columns to the 2D `crown-light-grid` ($k = 0.50$, with its distinct root footprint) worsens 3-year height-increment RMSE (#{fmt(sh_2d.metrics.rmse_m)} vs. #{fmt(sh_1d.metrics.rmse_m)}~m, introducing −#{fmt(calc.abs(sh_2d.metrics.bias_m))}~m stand bias) because field saplings starting shorter and shaded elongated _more_ than exposed neighbors (observed contrast #{fmt(sh_2d.metrics.observed_contrast_exposed_minus_shaded_m)} ± #{fmt(1.96 * sh_2d.metrics.se_observed_contrast_m)}~m, ± 1.96 SE). Enabling `crown-plasticity` at its untuned 0.20 default eliminates 2D stand bias (+#{fmt(sh_2d_p.metrics.bias_m, digits: 3)}~m over 3 years) and restores 2D RMSE to match 1D (#{fmt(sh_2d_p.metrics.rmse_m)} vs. #{fmt(sh_1d.metrics.rmse_m)}~m; $r = #{fmt(sh_2d_p.metrics.correlation, digits: 3)}$, $R^2 = 0.19$), while partially restoring negative contrast (#{fmt(sh_2d_p.metrics.predicted_contrast_exposed_minus_shaded_m)} ± #{fmt(1.96 * sh_2d_p.metrics.se_predicted_contrast_m)} vs. #{fmt(sh_2d.metrics.predicted_contrast_exposed_minus_shaded_m)}~m without plasticity, still trailing 1D's #{fmt(sh_1d.metrics.predicted_contrast_exposed_minus_shaded_m)}~m; @fig-sites~c). The 368-tree scatter also exposes the realistic boundary of deterministic tree modeling: EcoSim reproduces the smooth structural trend (3.0–5.8~m) cleanly while individual progeny span −1.1 to 9.9~m due to genetic family variance and microsite heterogeneity.

#figure(
  image("../build/figures/fig3_site_diagnostics.svg", width: 100%),
  caption: [Three multi-biome mechanistic site stress tests. (a) Puéchabon _Quercus ilex_ paired control-to-dry annual transpiration (2004–2007 individual years shown faint; mean drops labeled) and seasonal GPP bias cancellation. (b) Dois Vizinhos 42-month _Trema micranthum_ height trajectory highlighting the unmodeled month-12 frost/replanting dip and month-36 field drop. (c) Central Kalimantan _Shorea macrophylla_ ($N = 368$, unseen) observed vs. predicted 3-year height increment under 2D crowns + untuned plasticity (0.20), with exposed-minus-shaded contrast ± 1.96 SE below.],
) <fig-sites>

== Standing Baseline Scoreboard and Diagnostic Failure Modes

Absolute error metrics do not show whether coupled biophysics adds skill beyond simple empirical rules @manabe1969climate @best2015plumber. Across all #{sb.summary.total_rows} scoreboard outcomes ($n = 1$ to 2,472 per row; #{sb_scored.len()} head-to-head comparisons; note the 32 PLUMBER2 rows here run the frozen dry `horizontal-canopy` protocol rather than Section 3.1's coupled + wet model), those baselines fall into two groups (@fig-sb): _site-history or no-change rules_ (copying yesterday's tower flux, tower multi-year day-of-year climatology, day-0 soil moisture, or a tree's/cohort's prior growth or survival, none of which can evaluate new sites or interventions), which dominate stationary error (#{sb_pers_w} wins, #{sb_pers_l} losses); and _other and transferable rules_ (weather regressions, regional means, or Manabe water buckets usable on unmeasured sites, plus 2 in-sample subplot fits at Viçosa and 3 engine-ablation rivals; #{sb_plan_n} rows), against which EcoSim records #{sb_plan_w} wins, #{sb_plan_t} ties, and #{sb_plan_l} losses, winning #{sb_f8_wins} of the 8 unseen PLUMBER2 towers (#{sb_f8_within_10} of 8 within 10%).

#figure(
  image("../build/figures/fig4_scoreboard.svg", width: 100%),
  caption: [Skill across #{sb_scored.len()} compared scoreboard outcomes grouped by domain (row counts mark compared / total rows where #{sb.summary.unscored} USCRN station is unscored and #{sb.summary.no_baseline} roof-runoff check has no baseline), plotted as EcoSim RMSE divided by best simple-baseline RMSE on a $log_2$ scale (left of $1 times$ favors EcoSim; `< ¼×` gutter collects ratios below 0.25). Circled letters *(a)–(d)* index @tbl-losses.],
) <fig-sb>

Nearly half of EcoSim's overall wins (#{sb_stated_wins} of #{sb.summary.engine_wins}) test _Stated_ demographic rate propagation rather than first-principles rate prediction, 15 of the _Calibrated_ tropical-growth losses come from one correlated $n = 2$ organ-ablation sweep at Dois Vizinhos, and a handful of fitted leaf- and crown-level transfer rows remain tagged _Computed_ by substring rule. Setting aside known v0.1.0 scope boundaries (frozen dry-protocol ET bias at Puéchabon; elevated-CO₂ chamber grass trials, Section 2.2), the remaining right-tail misses isolate four missing physical mechanisms (@tbl-losses).

#figure(
  table(
    columns: (1.50fr, 0.66fr, 0.66fr, 2.18fr),
    align: (left, right, right, left),
    inset: (x: 4.4pt, y: 3.3pt),
    [*Diagnostic Failure (Units)*], [*EcoSim*], [*Baseline*], [*Physical Diagnosis*],
    [*(a)* USCRN 5 cm moisture (#{sb_uscrn_losses}/7, m³~m⁻³)], [0.10–#{fmt(sb_uscrn_max_rmse)}], [0.02–0.05], [Asheville, NC (Blue Ridge) 3-parameter exponential `surface-drydown` bucket over-retains moisture on coastal sands vs. day-0 persistence; per-station calibration (`nature reliability`) wins 7/8 same-station unseen-year checks in June 2025 and 6/6 scored (6/8 total; 2 missing rain) in June 2026.],
    [*(b)* Viçosa optics (50 subplots: open. % / LAI) @gastauer2015seunico], [#{fmt(sb_vicosa_open.engine_rmse)} / #{fmt(sb_vicosa_lai.engine_rmse)}], [#{fmt(sb_vicosa_open.best_baseline_rmse)} / #{fmt(sb_vicosa_lai.best_baseline_rmse)}], [Independent 1D columns omit oblique neighbor crowns vs. hemispherical photos and an in-sample local stem-count regression; open-grown allometry and omitted clumping overpredict LAI (+2.14~m²~m⁻²).],
    [*(c)* FIA tree DBH gain (VT/WV/SC; #{fmt-int(sb_fia_trees_n)} trees, cm) @bechtold2005fia], [#{fmt(sb_fia_vt.engine_rmse)}–#{fmt(sb_fia_sc.engine_rmse)}], [#{fmt(sb_fia_vt.best_baseline_rmse)}–#{fmt(sb_fia_sc.best_baseline_rmse)}], [Near-zero stand bias (+0.03 to +0.13~cm) follows per-state $A_"max"$ and allometry calibration on 100 in-sample plots, yet state weather and shared species parameters miss tree-level microsite variance captured by prior-census growth.],
    [*(d)* FIA undisturbed $Delta$AGB (NJ; #{sb_fia_nj_agb.n} plots, Mg~C~ha⁻¹)], [#{fmt(sb_fia_nj_agb.engine_rmse)}], [#{fmt(sb_fia_nj_agb.best_baseline_rmse)}], [Coarse cohort mortality, uncalibrated regional fertility (_Calibrated_), and fixed $"CUE" = 0.47$ over-accumulate undisturbed $Delta$AGB vs. regional rates (whereas fertility-calibrated 50%-cut VT/WV/SC harvest $Delta$AGB, _Stated_, lands within 4% of proportional removal).],
  ),
  caption: [Four primary diagnostic failure modes on the standing scoreboard (values report RMSE in row units), indexed by circled letters *(a)–(d)* in @fig-sb.],
) <tbl-losses>
