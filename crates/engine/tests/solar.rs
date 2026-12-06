use ecosim::{Tick, solar::Site};

#[test]
fn reference_site_and_instant() {
    let sun = Site {
        latitude_deg: 39.742476,
        longitude_deg: -105.1786,
    }
    .sun(Tick(1066419030))
    .unwrap();
    // Reda & Andreas, NREL/TP-560-34302, table A5.1. One-degree engineering
    // comparison allowance includes the difference in refraction convention.
    let azimuth = sun.east.atan2(sun.north).to_degrees().rem_euclid(360.);
    assert!((azimuth - 194.34024).abs() < 1.);
    assert!((sun.up.acos().to_degrees() - 50.11162).abs() < 1.);
}

#[test]
fn solstices_equinox_and_bad_inputs() {
    let polar = Site {
        latitude_deg: 80.,
        longitude_deg: 0.,
    };
    assert_eq!(
        polar
            .sun(Tick(1718971200))
            .unwrap()
            .geometric_daylight_hours,
        24.
    );
    assert_eq!(
        polar
            .sun(Tick(1734782400))
            .unwrap()
            .geometric_daylight_hours,
        0.
    );
    let equator = Site {
        latitude_deg: 0.,
        longitude_deg: 0.,
    };
    let noon = equator.sun(Tick(1710936000)).unwrap();
    assert!(noon.up > 0.99);
    assert_eq!(noon.geometric_daylight_hours, 12.);
    assert!(equator.sun(Tick(i64::MAX)).is_err());
    assert!(
        Site {
            latitude_deg: f64::NAN,
            longitude_deg: 0.
        }
        .sun(Tick(0))
        .is_err()
    );
}
