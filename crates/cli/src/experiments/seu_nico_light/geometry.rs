//! Development-only camera support study. The primary baseline score stays separate.
use super::*;

const BANDS: usize = 32;
const AZIMUTHS: usize = 8;
const RAYS: usize = BANDS * AZIMUTHS;
type Sky = [f64; RAYS];

// Midpoints uniform in solid angle. Reflection symmetry of the centred square
// permits evaluating just one octant of azimuth.
fn cosine(i: usize) -> f64 {
    (i / AZIMUTHS) as f64 / BANDS as f64 + 0.5 / BANDS as f64
}

fn max_local_height(i: usize) -> f64 {
    let phi = std::f64::consts::FRAC_PI_4 * ((i % AZIMUTHS) as f64 + 0.5) / AZIMUTHS as f64;
    let mu = cosine(i);
    SENSOR_HEIGHT_M + 5. * mu / (phi.cos() * (1. - mu * mu).sqrt())
}

#[derive(Default, Clone)]
struct Foliage {
    // The local and remote parts sum to the vertical LAI of this subplot.
    layers: Vec<(f64, f64)>,
}

impl Foliage {
    fn local(&self) -> Sky {
        std::array::from_fn(|i| {
            let limit = max_local_height(i);
            self.layers
                .iter()
                .filter(|(z, _)| *z <= limit)
                .map(|(_, l)| l)
                .sum()
        })
    }
}

fn foliage(trees: &[u8]) -> Result<Vec<Foliage>> {
    let mut plots = vec![Foliage::default(); LAST_DEVELOPMENT_SUBPLOT as usize];
    for row in csv::Reader::from_reader(trees).deserialize() {
        let row: TreeRow = row?;
        let id: u32 = row.subplot.parse()?;
        if id > LAST_DEVELOPMENT_SUBPLOT || row.dbh_2010_m.is_none() {
            continue;
        }
        let height = row.height_2010_m.ok_or("missing tree height")?;
        if height > SENSOR_HEIGHT_M {
            let area =
                AllometricRule::default_for_form(form(&row.family)).target_leaf_area_m2(height);
            plots[id as usize - 1]
                .layers
                .push((height, area / SUBPLOT_M2));
        }
    }
    Ok(plots)
}

// Openness is the fraction of visible sky. For the 0–60 degree effective
// LAI proxy, average the vertical-equivalent foliage along those rays.
fn camera(sky: &Sky, scale: f64) -> [f64; 2] {
    let mut gap = 0.;
    let mut lai = 0.;
    for (i, &area) in sky.iter().enumerate() {
        let mu = cosine(i);
        gap += (-LAYERED_EXTINCTION * scale * area / mu).exp();
        if mu >= 0.5 {
            lai += scale * area;
        }
    }
    [100. * gap / RAYS as f64, 2. * lai / RAYS as f64]
}

fn evaluate_geometry(plots: &[Subplot], foliage: &[Foliage]) -> Result<Value> {
    if plots.len() != 50
        || foliage.len() != 50
        || plots
            .iter()
            .enumerate()
            .any(|(i, s)| s.number as usize != i + 1)
    {
        return Err("expected only development plots 001–050 in order".into());
    }
    let local: Vec<_> = foliage.iter().map(Foliage::local).collect();
    let totals: Vec<f64> = foliage
        .iter()
        .map(|f| f.layers.iter().map(|(_, a)| a).sum())
        .collect();
    let names = [
        "column",
        "local_camera",
        "stand_camera",
        "mixed_camera",
        "mixed_scaled",
        "stand_scaled",
        "training_mean",
        "basal_area_line",
        "stem_count_line",
    ];
    let mut errors: [[Errors; 2]; 9] = Default::default();
    let mut folds = vec![];
    for first in (0..50).step_by(10) {
        let test = first..first + 10;
        let train: Vec<_> = (0..50).filter(|i| !test.contains(i)).collect();
        let stand = train.iter().map(|&i| totals[i]).sum::<f64>() / train.len() as f64;
        if stand <= 0. {
            return Err("training stand has no foliage".into());
        }
        let background: Sky = std::array::from_fn(|j| {
            train.iter().map(|&i| totals[i] - local[i][j]).sum::<f64>() / train.len() as f64
        });
        let fit = Development::new(&train.iter().map(|&i| &plots[i]).collect::<Vec<_>>())?;
        let scale = fit.mean_effective_lai / stand;
        let line_at = |(a, b): (f64, f64), x: f64| a + b * x;
        folds.push(json!({"first_subplot":first+1,"last_subplot":first+10,"stand_lai":stand,"effective_area_scale":scale}));
        for i in test {
            let s = &plots[i];
            let mixed: Sky = std::array::from_fn(|j| local[i][j] + background[j]);
            let c = column(s.leaf_area_index())?;
            let stems = s.trees as f64;
            let predictions = [
                [100. * c.transmission, c.leaf_area_index],
                camera(&[totals[i]; RAYS], 1.),
                camera(&[stand; RAYS], 1.),
                camera(&mixed, 1.),
                camera(&mixed, scale),
                camera(&[stand; RAYS], scale),
                [fit.mean_openness, fit.mean_effective_lai],
                [
                    line_at(fit.openness_on_basal_area, s.basal_area_m2_ha),
                    line_at(fit.lai_on_basal_area, s.basal_area_m2_ha),
                ],
                [
                    line_at(fit.openness_on_stems, stems),
                    line_at(fit.lai_on_stems, stems),
                ],
            ];
            for (e, p) in errors.iter_mut().zip(predictions) {
                e[0].add(p[0], s.openness_pct);
                e[1].add(p[1], s.effective_lai);
            }
        }
    }
    let mut scores = json!({});
    for (name, e) in names.iter().zip(errors) {
        scores[*name] = json!({"openness":e[0].metrics()?,"effective_lai":e[1].metrics()?});
    }
    Ok(
        json!({"protocol":"seu-nico-geometry","source":SOURCE,"split":"Five consecutive ID groups of ten within development only. No geographic order assumed.",
        "assumptions":"Flat square, horizontal layers at inventory height, training stand beyond subplot. Effective LAI is a proxy.",
        "units":{"openness":"percentage points","effective_lai":"m²/m²"},
        "rays_per_subplot":RAYS,"folds":folds,"scores":scores}),
    )
}

pub(crate) fn report() -> Result<Value> {
    let mut plots = load(TREES, SUBPLOTS)?;
    plots.retain(Subplot::development);
    let mut report = evaluate_geometry(&plots, &foliage(TREES)?)?;
    let mut labels = ecosim::claim::number_classes(&report, ecosim::claim::ClaimClass::Computed);
    // Error summaries are computed even where their underlying predictions were fitted.
    for (path, class) in labels.as_object_mut().ok_or("missing class index")? {
        *class = json!(match path.as_str() {
            "/folds/*/effective_area_scale" => "calibrated",
            "/folds/*/first_subplot" | "/folds/*/last_subplot" | "/rays_per_subplot" => "stated",
            _ => "computed",
        });
    }
    report["number_classes"] = labels;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_support_and_gap_limits() {
        assert_eq!(camera(&[0.; RAYS], 1.), [100., 0.]);
        let low = Foliage {
            layers: vec![(2., 1.)],
        }
        .local();
        let high = Foliage {
            layers: vec![(21., 1.)],
        }
        .local();
        assert!(low.iter().sum::<f64>() > high.iter().sum::<f64>());
        assert!(max_local_height(AZIMUTHS - 1) > max_local_height(0));
        assert_eq!(camera(&[4.; RAYS], 0.5)[1], 2.);
    }

    #[test]
    fn only_training_photos_can_set_the_fold_scale() -> Result<()> {
        let mut plots = load(TREES, SUBPLOTS)?;
        let trees = foliage(TREES)?;
        assert!(evaluate_geometry(&plots, &trees).is_err());
        plots.retain(Subplot::development);
        let a = evaluate_geometry(&plots, &trees)?;
        plots[0].effective_lai += 3.;
        let b = evaluate_geometry(&plots, &trees)?;
        assert_eq!(a["folds"][0], b["folds"][0]);
        assert_ne!(a["folds"][1], b["folds"][1]);
        assert_eq!(a["scores"]["mixed_camera"]["openness"]["n"], 50);
        Ok(())
    }
}
