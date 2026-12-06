//! Courtyard adoption floor: check every specimen at every committed hourly boundary.
//!
//! Size: height and leaf area stay under the ceilings of the scenario's own growth rules.
//! These hold by construction and say nothing about rates.
//!
//! Reserve: every plant keeps at least 5% of its structural carbon as reserve, and no
//! respiration goes unpaid. Growth under `allometric-growth` maintains a reserve buffer
//! across all life forms.
use ecosim::{
    Tick,
    living::{
        AllometricGrowth, BIOMECHANICAL_GROWTH_MODEL, CROWN_PLASTICITY_MODEL, Form,
        NITROGEN_LIMITATION_MODEL, PHYSIOLOGICAL_MORTALITY_MODEL, PHYSIOLOGY_MODEL, ReplayBudget,
        Run, TWO_LEAF_CANOPY_MODEL,
    },
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Courtyard {
    allometric_growth: AllometricGrowth,
}

/// Half the smallest growth buffer of the six forms (reserve ceiling 0.20 of structure).
const MIN_RESERVE_SHARE: f64 = 0.05;

#[test]
fn courtyard_stays_within_each_specimens_size_bounds_for_ten_calendar_years() {
    let bytes = include_bytes!("../../../data/courtyard.json");
    let site: Courtyard = serde_json::from_slice(bytes).unwrap();
    let mut run =
        Run::from_json_with_budget(bytes, ReplayBudget(100_000_000.try_into().unwrap()), || {
            false
        })
        .unwrap();
    let start = run.garden().start().0;
    let models = run.component_hashes();
    assert!(
        models.contains_key(TWO_LEAF_CANOPY_MODEL)
            && models.contains_key(PHYSIOLOGY_MODEL)
            && models.contains_key(BIOMECHANICAL_GROWTH_MODEL)
            && models.contains_key(PHYSIOLOGICAL_MORTALITY_MODEL)
            && models.contains_key(NITROGEN_LIMITATION_MODEL)
            && models.contains_key(CROWN_PLASTICITY_MODEL)
    );
    let end = run.garden().end_exclusive().0;
    assert_eq!(end - start, 3652 * 86400); // January 2014 through December 2023, including leap days.
    let step = run.step_seconds();
    let mut max_water = 0.0_f64;
    let mut max_carbon = 0.0_f64;
    let mut lowest_reserve_share = f64::INFINITY;
    let mut lowest_reserve_plant = 0;
    for at in (start..=end).step_by(step as usize) {
        let state = run.seek(Tick(at)).unwrap();
        assert_eq!(state.plants.len(), 50);
        for plant in &state.plants {
            let share = plant.reserve_mol_c / plant.structural_mol_c;
            if share < lowest_reserve_share {
                lowest_reserve_share = share;
                lowest_reserve_plant = plant.id.0;
            }
            assert!(
                share >= MIN_RESERVE_SHARE,
                "plant {:?} holds {share} of its structure as reserve at {at}",
                plant.id
            );
            let rule = site
                .allometric_growth
                .rule_for(plant.form, plant.leaf_profile);
            assert!(
                plant.height_m > 0.
                    && plant.height_m <= rule.max_height_m
                    && (0.0..=rule.max_leaf_area_m2).contains(&plant.leaf_area_m2),
                "plant {:?} outside size bounds at {at}: {} m, {} m²",
                plant.id,
                plant.height_m,
                plant.leaf_area_m2
            );
        }
        let b = &state.budget;
        assert!(b.water_residual_m3.abs() <= 1e-8 * (1. + b.rain_m3 + b.irrigation_m3));
        assert!(b.carbon_residual_mol_c.abs() <= 1e-8 * (1. + b.assimilation_mol_c));
        max_water = max_water.max(b.water_residual_m3.abs());
        max_carbon = max_carbon.max(b.carbon_residual_mol_c.abs());
    }
    let closing = run.state();
    let unpaid: f64 = closing
        .plants
        .iter()
        .map(|p| p.unmet_respiration_mol_c)
        .sum();
    assert_eq!(unpaid, 0.0, "respiration left unpaid over ten years");
    let trees: Vec<_> = closing
        .plants
        .iter()
        .filter(|p| p.form == Form::Tree)
        .collect();
    println!(
        "closing {}, maximum residuals {max_water:e} m³ and {max_carbon:e} mol C",
        closing.hash().unwrap()
    );
    println!(
        "tallest tree {:.3} m, mean tree leaf area {:.3} m², assimilation {:.0} mol C, largest wood {:.0} mol C, lowest reserve share {:.4} (plant {lowest_reserve_plant}), unpaid respiration {unpaid:.3} mol C",
        trees.iter().map(|p| p.height_m).fold(0.0, f64::max),
        trees.iter().map(|p| p.leaf_area_m2).sum::<f64>() / trees.len() as f64,
        closing.budget.assimilation_mol_c,
        closing
            .plants
            .iter()
            .map(|p| p.organs.as_ref().unwrap().wood_mol_c)
            .fold(0.0, f64::max),
        lowest_reserve_share
    );
}
