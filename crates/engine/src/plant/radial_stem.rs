//! Planar gravitropic straightening of an existing, radially growing woody axis (`radial-stem-posture`).
//!
//! Implements Coutand et al. (2019, `doi:10.1371/journal.pone.0209973`, Eq. 1 & Table 1):
//! `∂C/∂t = -b A - g C` with local inclination `A` (rad), curvature `C = ∂A/∂s` (`m^-1`), and
//! equilibrium `A(s) = A(0) exp(-b s / g)`.
//!
//! **Limits:** Pure gravity response under isotropic illumination; supplies no phototropic term.
use super::*;

pub const MODEL: &str = "radial-stem-posture";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub model: String,
    pub source: String,
    pub life_stage: String,
    /// Positive magnitudes of the two restoring coefficients.
    pub gravitropic_per_m_s: f64,
    pub curvature_relaxation_per_s: f64,
    pub segments: u32,
}

impl Response {
    pub(super) fn validate(&self) -> Result<()> {
        if self.model != MODEL
            || self.source.trim().is_empty()
            || self.life_stage.trim().is_empty()
            || !positive(self.gravitropic_per_m_s)
            || !positive(self.curvature_relaxation_per_s)
            || !(2..=1024).contains(&self.segments)
        {
            return Err(Error::Invalid(
                "radial stem coefficients, source or spatial resolution",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Axis {
    pub base_angle_rad: f64,
    pub horizontal_direction_en: [f64; 2],
    pub segment_length_m: f64,
    /// Inclination change across each material segment, in order from the fixed base.
    pub turns_rad: Arc<Vec<f64>>,
    pub active_seconds: i64,
    pub distal_angle_rad: f64,
    pub distal_enu_m: [f64; 3],
}

impl Axis {
    pub(super) fn new(tip: [f64; 3], response: &Response) -> Result<Self> {
        let [e, n, z] = tip;
        let h = e.hypot(n);
        let angle = h.atan2(z);
        let length = h.hypot(z) / f64::from(response.segments);
        if !positive(length) || !positive(z) {
            return Err(Error::Invalid(
                "radial stem needs a finite rising opening axis",
            ));
        }
        Ok(Self {
            base_angle_rad: angle,
            horizontal_direction_en: if h > 0. { [e / h, n / h] } else { [0., 0.] },
            segment_length_m: length,
            turns_rad: Arc::new(vec![0.; response.segments as usize]),
            active_seconds: 0,
            distal_angle_rad: angle,
            distal_enu_m: tip,
        })
    }

    pub(super) fn advance(&mut self, response: &Response, seconds: i64) -> Result<()> {
        let tilt = seconds as f64 * response.gravitropic_per_m_s * self.segment_length_m;
        let damping = 1. + seconds as f64 * response.curvature_relaxation_per_s + tilt / 2.;
        if !damping.is_finite() {
            return Err(Error::Invalid("radial stem rates outside numeric range"));
        }
        // Backward Euler for dC/dt = -beta A - gamma C. Delta = C ds and
        // A at the segment midpoint is the proximal angle plus half of delta.
        let mut angle = self.base_angle_rad;
        let mut horizontal = 0.;
        let mut up = 0.;
        for delta in Arc::make_mut(&mut self.turns_rad) {
            *delta = (*delta - tilt * angle) / damping;
            let (sin, cos) = (angle + *delta / 2.).sin_cos();
            horizontal += self.segment_length_m * sin;
            up += self.segment_length_m * cos;
            angle += *delta;
        }
        if !angle.is_finite() || !horizontal.is_finite() || !positive(up) {
            return Err(Error::Invalid("radial stem posture outside numeric range"));
        }
        self.active_seconds = self
            .active_seconds
            .checked_add(seconds)
            .ok_or(Error::Invalid("radial stem duration overflow"))?;
        self.distal_angle_rad = angle;
        self.distal_enu_m = [
            horizontal * self.horizontal_direction_en[0],
            horizontal * self.horizontal_direction_en[1],
            up,
        ];
        Ok(())
    }

    pub(super) fn tip(&self, extension: f64) -> [f64; 3] {
        let (sin, cos) = self.distal_angle_rad.sin_cos();
        let [x, y, z] = self.distal_enu_m;
        [
            x + extension * sin * self.horizontal_direction_en[0],
            y + extension * sin * self.horizontal_direction_en[1],
            z + extension * cos,
        ]
    }

    pub(super) fn nodes(&self, extension: f64) -> Vec<WoodyNode> {
        let mut nodes = Vec::with_capacity(self.turns_rad.len() + 2);
        nodes.push(WoodyNode {
            parent: None,
            east_north_up_m: [0.; 3],
        });
        let mut angle = self.base_angle_rad;
        let mut horizontal = 0.;
        let mut up = 0.;
        for (i, delta) in self.turns_rad.iter().enumerate() {
            let (sin, cos) = (angle + delta / 2.).sin_cos();
            horizontal += self.segment_length_m * sin;
            up += self.segment_length_m * cos;
            let coords = if i + 1 == self.turns_rad.len() {
                self.distal_enu_m
            } else {
                [
                    horizontal * self.horizontal_direction_en[0],
                    horizontal * self.horizontal_direction_en[1],
                    up,
                ]
            };
            nodes.push(WoodyNode {
                parent: Some(i),
                east_north_up_m: coords,
            });
            angle += delta;
        }
        if extension > 0. {
            nodes.push(WoodyNode {
                parent: Some(nodes.len() - 1),
                east_north_up_m: self.tip(extension),
            });
        }
        nodes
    }
}

impl Plant {
    /// Current distal point in metres relative to the stem base in site ENU axes.
    pub fn woody_tip(&self) -> Option<[f64; 3]> {
        if let Some(leader) = &self.leader {
            Some(leader.attached_point(leader.tip_enu_m, self.radial_axis.as_deref()))
        } else {
            self.radial_axis
                .as_ref()
                .map(|axis| axis.tip(self.axial_extension()))
        }
    }
    pub(super) fn axial_extension(&self) -> f64 {
        (self.height_basis().scaled_height() - self.initial_height_m).max(0.)
    }
}
