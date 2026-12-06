//! Seasonal diagnostics around the inventory + reserve run.
use super::*;

pub(crate) fn report() -> Result<Value> {
    let site = sites()?
        .into_iter()
        .find(|s| s.code == "FR-Pue")
        .ok_or("missing site")?;
    let wood = (wood_g_m2(5933., 24.9) + wood_g_m2(6433., 29.8)) / 2.;
    let mut c = base(&site, false)?;
    let mut d = base(&site, true)?;
    for s in [&mut c, &mut d] {
        treatment(s, &site, true, Some(0.5));
        carbon_cost(s, OAK_AREA, true);
        set_stock(s, wood, true);
    }
    let mut arms = json!({});
    let mut available = vec![];
    for (name, cap, ha, p) in [
        ("buffer", 18., 50000., 0.5),
        ("capacity", 12., 50000., 0.5),
        ("temperature", 18., 65000., 0.5),
        ("early_stress", 18., 50000., 0.25),
        ("late_stress", 18., 50000., 0.75),
        ("capacity_efflux", 12., 50000., 0.5),
    ] {
        let maintenance = if name == "capacity_efflux" {
            EFFLUX / wood
        } else {
            0.00035
        };
        for s in [&mut c, &mut d] {
            s["organ_allocation"]["wood_maintenance_per_day"] = json!(maintenance);
            s["leaf_response"]["gross_capacity_umol_co2_m2_s"] = json!(cap);
            s["water_energy_physiology"]["photo_ha_j_mol"] = json!(ha);
            s["water_energy_physiology"]["depletion_fraction_p"] = json!(p);
        }
        let (ca, cc, cl) = replay(&c, site.utc_offset_s, false)?;
        let (da, dc, dl) = replay(&d, site.utc_offset_s, true)?;
        let (_, scores) = paired_scores(&ca, &da)?;
        let mut days = vec![];
        for y in cc.iter().filter(|y| y.year >= 2004) {
            days.extend_from_slice(&y.carbon.daily);
            if name == "buffer" {
                available.extend_from_slice(&y.carbon.opening_available);
            }
        }
        arms[name] = json!({"parameters":{"capacity_umol_m2_s":cap,"photo_ha_j_mol":ha,"depletion_fraction_p":p,"wood_maintenance_per_day":maintenance},
            "sap_mm":scores,"mean_lai":[cl,dl],"wood_g_c_m2_year":[summary(&cc)["mean_wood_increment"],summary(&dc)["mean_wood_increment"]],
            "daily":days});
    }
    Ok(
        json!({"protocol":"pue-season","weather_sha256":ecosim::checksum(WEATHER.as_bytes()),"start":"2004-01-01",
        "columns":["gross","plant_respiration"],"buffer_opening_available":available,"arms":arms}),
    )
}
