use ecosim::botany::LeafResponse;

#[test]
fn gross_and_net_obey_original_quadratic() {
    // Dimensioned numerical test inputs only. They describe no taxon.
    let response = LeafResponse {
        quantum_yield_mol_co2_per_mol_photons: 0.5,
        gross_capacity_umol_co2_m2_s: 4.,
        curvature: 0.75,
        dark_respiration_umol_co2_m2_s: 1.,
    };
    let dark = response.evaluate(0.).unwrap();
    assert_eq!(dark.gross_umol_co2_m2_s, 0.);
    assert_eq!(dark.net_umol_co2_m2_s, -1.);
    for ppfd in [1e-20, 1., 8., 20., 1e10] {
        let flux = response.evaluate(ppfd).unwrap();
        let a = flux.gross_umol_co2_m2_s;
        let x = ppfd * 0.5;
        assert!(a > 0. && a <= x.min(4.));
        assert!((0.75 * a * a - (x + 4.) * a + x * 4.).abs() <= 1e-14 * x * 4.);
        assert_eq!(flux.net_umol_co2_m2_s, a - 1.);
    }
    let sharp = LeafResponse {
        curvature: 1.,
        ..response
    };
    assert_eq!(sharp.evaluate(8.).unwrap().gross_umol_co2_m2_s, 4.);
    assert!(sharp.evaluate(f64::NAN).is_err());
    assert!(
        LeafResponse {
            curvature: 0.,
            ..sharp
        }
        .evaluate(1.)
        .is_err()
    );
}
