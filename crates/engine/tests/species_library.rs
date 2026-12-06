use ecosim::{
    Error, Result,
    living::{Form, Run},
    species_library::{
        EvidenceTier, Flagship, MODEL, ParameterMethod, SpeciesLibrary, Uncertainty,
    },
};

#[test]
fn bundled_species_library_validates_and_covers_all_three_flagships() -> Result<()> {
    let lib = SpeciesLibrary::bundled()?;
    assert_eq!(lib.model, MODEL);
    assert_eq!(lib.entries.len(), 34);

    let summary = lib.evidence_summary();
    assert_eq!(summary.species_count, 34);
    assert_eq!(summary.total_parameters, 174);
    assert_eq!(summary.measured_study, 18);
    assert_eq!(summary.published_compilation, 72);
    assert_eq!(summary.derived_from_endpoints, 7);
    assert_eq!(summary.assumed_placeholder, 77);

    // Courtyard covers all seven plant forms (including woody shrubs).
    let courtyard = lib.by_flagship(Flagship::Courtyard);
    assert!(courtyard.len() >= 15);
    for form in [
        Form::Tree,
        Form::Shrub,
        Form::Palm,
        Form::Sunflower,
        Form::Bean,
        Form::Sensitive,
        Form::Grass,
    ] {
        assert!(
            courtyard.iter().any(|r| r.form == form),
            "Courtyard missing form {form:?}"
        );
    }

    // Mata Atlântica and Floresta Amazônica expansion + empirical validation anchors.
    for id in [
        "schinus-terebinthifolia",
        "eugenia-uniflora",
        "inga-vera",
        "handroanthus-chrysotrichus",
        "araucaria-angustifolia",
        "bertholletia-excelsa",
        "euterpe-oleracea",
        "ceiba-pentandra",
        "cedrela-odorata",
        "theobroma-cacao",
        "quercus-ilex",
        "shorea-macrophylla",
        "festuca-arundinacea-meadow",
    ] {
        assert!(lib.get(id).is_some(), "missing expanded species {id}");
    }
    assert!(
        lib.get("inga-vera")
            .unwrap()
            .biology_template
            .as_ref()
            .unwrap()
            .nitrogen_fixer
    );

    // District covers Minneapolis boulevard Ginkgo, Munich street trees, and urban hardwoods.
    let district = lib.by_flagship(Flagship::District);
    assert!(district.iter().any(|r| r.id == "ginkgo-biloba"));
    assert!(district.iter().any(|r| r.id == "platanus-x-acerifolia"));
    assert!(district.iter().any(|r| r.id == "populus-nigra-italica"));

    // Landscape covers all six USFS FIA guilds plus Londrina synthetic landscape species.
    let landscape = lib.by_flagship(Flagship::Landscape);
    for guild_id in [
        "fia-pitch-yellow-pine",
        "fia-other-conifer",
        "fia-oak-hickory",
        "fia-red-maple-sweetgum",
        "fia-birch-tulip-pioneer",
        "fia-beech-sugar-maple-tolerant",
    ] {
        assert!(
            landscape.iter().any(|r| r.id == guild_id),
            "Landscape missing FIA guild {guild_id}"
        );
    }

    // Cross-check Londrina seedling endpoints against data/native-seedlings.json.
    let native = Run::from_json(include_bytes!("../../../data/native-seedlings.json"))?;
    for profile in native.leaf_profiles() {
        let entry = lib
            .entries
            .iter()
            .find(|e| e.taxon_uri.as_deref() == Some(profile.taxon_uri.as_str()))
            .unwrap_or_else(|| panic!("missing library entry for {}", profile.taxon));
        let qy = &entry.parameters["quantum_yield_mol_mol"];
        assert!((qy.value - profile.quantum_yield_mol_mol.mean).abs() < 1e-12);
        assert_eq!(qy.evidence_tier, EvidenceTier::MeasuredStudy);
        assert_eq!(qy.method, ParameterMethod::GasExchangeLightCurve);
        match qy.uncertainty {
            Uncertainty::StandardError { se, sample_size } => {
                assert!((se - profile.quantum_yield_mol_mol.se).abs() < 1e-12);
                assert_eq!(sample_size, Some(profile.sample_size));
            }
            _ => panic!("expected StandardError for {}", profile.taxon),
        }
    }
    Ok(())
}

#[test]
fn uncertainty_sampling_is_deterministic_bounded_and_varies_across_seeds() -> Result<()> {
    let lib = SpeciesLibrary::bundled()?;
    let rec = lib.get("trema-micranthum").expect("Trema record");

    let a1 = lib.sample_within_uncertainty(42, "trema-micranthum")?;
    let a2 = lib.sample_within_uncertainty(42, "trema-micranthum")?;
    let b = lib.sample_within_uncertainty(43, "trema-micranthum")?;
    assert_eq!(a1, a2);
    assert_ne!(a1, b);

    for seed in 0..32 {
        let draw = lib.sample_within_uncertainty(seed, "trema-micranthum")?;
        for (name, param) in &rec.parameters {
            let v = draw[name];
            let (lo, hi) = param.uncertainty.bounds(param.value);
            assert!(
                v >= lo - 1e-12 && v <= hi + 1e-12,
                "seed {seed} param {name} = {v} outside [{lo}, {hi}]"
            );
        }
    }
    Ok(())
}

#[test]
fn species_library_rejects_dishonest_evidence_and_invalid_ranges() {
    let mut lib = SpeciesLibrary::bundled().expect("bundled");
    // 1. Value outside stated range is rejected.
    lib.entries[0]
        .parameters
        .get_mut("max_height_m")
        .unwrap()
        .value = 99.0;
    assert!(matches!(lib.validate(), Err(Error::Invalid(_))));

    // 2. AssumedPlaceholder claiming StandardError is rejected.
    let mut lib = SpeciesLibrary::bundled().expect("bundled");
    let p = lib.entries[0].parameters.get_mut("curvature").unwrap();
    p.uncertainty = Uncertainty::StandardError {
        se: 0.05,
        sample_size: Some(5),
    };
    assert!(matches!(lib.validate(), Err(Error::Invalid(_))));

    // 3. MeasuredStudy using AssumedRange is rejected.
    let mut lib = SpeciesLibrary::bundled().expect("bundled");
    let p = lib.entries[0]
        .parameters
        .get_mut("quantum_yield_mol_mol")
        .unwrap();
    p.uncertainty = Uncertainty::AssumedRange {
        low: 0.03,
        high: 0.07,
        rationale: "not allowed".into(),
    };
    assert!(matches!(lib.validate(), Err(Error::Invalid(_))));
}

/// Values checked against the cited sources on 7 December 2026. A value keeps a compilation or
/// measured tier only where the source prints it; the project's own choices are placeholders.
#[test]
fn source_checked_entries_carry_what_their_sources_print() -> Result<()> {
    let lib = SpeciesLibrary::bundled()?;
    let param = |id: &str, name: &str| &lib.get(id).expect("entry").parameters[name];
    let range = |id: &str, name: &str| match &param(id, name).uncertainty {
        Uncertainty::Range { low, high, .. } | Uncertainty::AssumedRange { low, high, .. } => {
            (*low, *high)
        }
        Uncertainty::StandardError { .. } => panic!("{id}/{name} has no range"),
    };

    // Parhizgar et al. (2025) Table 1: mean (minimum/maximum) of the sampled Munich trees.
    for (id, name, mean, low, high) in [
        (
            "platanus-x-acerifolia",
            "surveyed_mean_height_m",
            18.3,
            7.9,
            26.1,
        ),
        (
            "platanus-x-acerifolia",
            "surveyed_crown_diameter_m",
            13.4,
            4.0,
            22.5,
        ),
        (
            "populus-nigra-italica",
            "surveyed_mean_height_m",
            24.0,
            8.08,
            31.9,
        ),
        (
            "populus-nigra-italica",
            "surveyed_crown_diameter_m",
            4.2,
            0.1,
            8.03,
        ),
    ] {
        assert_eq!(param(id, name).value, mean);
        assert_eq!(range(id, name), (low, high));
        assert_eq!(param(id, name).evidence_tier, EvidenceTier::MeasuredStudy);
    }

    // Avendano-Yanez et al. (2019) Table 1: one literature value, no dispersion.
    let density = param("trema-micranthum", "wood_density_g_cm3");
    assert_eq!(density.value, 0.42);
    assert_eq!(
        range("trema-micranthum", "wood_density_g_cm3"),
        (0.42, 0.42)
    );

    // FAO-56 Table 22 maximum root depths.
    assert_eq!(range("helianthus-annuus", "rooting_depth_m"), (0.8, 1.5));
    assert_eq!(range("phaseolus-vulgaris", "rooting_depth_m"), (0.5, 0.9));
    assert_eq!(range("poaceae-turf-lawn", "rooting_depth_m"), (0.5, 1.0));

    // Form defaults and guild parameters that the cited handbooks do not give.
    for (id, name) in [
        ("helianthus-annuus", "max_height_m"),
        ("phaseolus-vulgaris", "max_height_m"),
        ("poaceae-turf-lawn", "max_height_m"),
        ("fia-oak-hickory", "max_age_years"),
        ("fia-oak-hickory", "maturity_age_years"),
    ] {
        let p = param(id, name);
        assert_eq!(p.evidence_tier, EvidenceTier::AssumedPlaceholder);
        assert_eq!(p.method, ParameterMethod::AssumedDefault);
        assert!(matches!(p.uncertainty, Uncertainty::AssumedRange { .. }));
    }
    Ok(())
}

#[test]
fn every_species_ships_a_valid_biology_template_and_preset() -> Result<()> {
    let lib = SpeciesLibrary::bundled()?;
    for entry in &lib.entries {
        let tpl = entry
            .biology_template
            .as_ref()
            .unwrap_or_else(|| panic!("missing biology_template on {}", entry.id));
        tpl.validate()?;
        let rule = entry.allometric_rule();
        assert!((rule.stem_wood_scale_mol_c - tpl.stem_wood_scale_mol_c).abs() < 1e-12);
        assert!(
            (rule.biomechanical_height_exponent - tpl.biomechanical_height_exponent).abs() < 1e-12
        );
    }
    // Pioneers carry lighter biomechanical wood mass per metre than dense climax hardwoods.
    let trema = lib.get("trema-micranthum").unwrap().allometric_rule();
    let cecropia = lib.get("cecropia-pachystachya").unwrap().allometric_rule();
    let cariniana = lib.get("cariniana-estrellensis").unwrap().allometric_rule();
    assert!(cecropia.stem_wood_scale_mol_c < trema.stem_wood_scale_mol_c);
    assert!(trema.stem_wood_scale_mol_c < cariniana.stem_wood_scale_mol_c);

    // Real Fabaceae entries are flagged as symbiotic N-fixers.
    for legume in [
        "dahlstedtia-muehlbergiana",
        "phaseolus-vulgaris",
        "mimosa-pudica",
    ] {
        assert!(
            lib.get(legume)
                .unwrap()
                .biology_template
                .as_ref()
                .unwrap()
                .nitrogen_fixer,
            "expected {legume} to be a nitrogen fixer"
        );
    }

    let preset =
        SpeciesLibrary::biology_preset(550.0, "Londrina", true, vec![], Some((-2.0, -6.0)));
    assert_eq!(preset["canopy_model"], "two-leaf-canopy");
    assert_eq!(preset["allometric_growth_model"], "allometric-growth");
    assert_eq!(
        preset["water_energy_physiology"]["model"],
        "water-energy-physiology"
    );
    assert_eq!(
        preset["physiological_mortality"]["model"],
        "physiological-mortality"
    );
    assert_eq!(
        preset["nitrogen_limitation"]["model"],
        "nitrogen-limitation"
    );
    assert_eq!(preset["crown_plasticity"]["model"], "crown-plasticity");
    Ok(())
}
