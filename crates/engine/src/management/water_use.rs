//! Observe actual per-store allocations on a private replay of one branch.
use super::*;

#[derive(Default, Debug, Serialize)]
pub struct WaterDemandBalance {
    pub requested_m3: f64,
    pub received_m3: f64,
    /// Portion of the request exceeding the entire extractable supply of its store.
    pub unavailable_m3: f64,
    /// Additional shortfall after allocating that same supply among simultaneous requests.
    pub shared_store_shortfall_m3: f64,
}

impl WaterDemandBalance {
    fn record(&mut self, request: f64, available: f64, grant: f64) {
        let alone = request.min(available);
        self.requested_m3 += request;
        self.received_m3 += grant;
        self.unavailable_m3 += request - alone;
        self.shared_store_shortfall_m3 += alone - grant;
    }
}

#[derive(Default, Debug, Serialize)]
pub struct OtherWaterUse {
    pub requested_m3: f64,
    pub received_m3: f64,
}

#[derive(Serialize)]
pub struct PlantWaterUse {
    pub format: &'static str,
    pub plant: PlantId,
    pub start_utc_s: Tick,
    pub end_utc_s: Tick,
    pub interval_steps: u64,
    pub present_steps: u64,
    pub present_at_close: bool,
    /// Empty for a single bucket without declared thickness.
    pub layer_bottoms_m: Vec<f64>,
    pub total: WaterDemandBalance,
    /// Layer zero is the surface, including for a single bucket.
    pub layers: BTreeMap<usize, WaterDemandBalance>,
    /// Restricted to store-steps where the selected plant requested positive water.
    pub other_plants: BTreeMap<PlantId, OtherWaterUse>,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub opening_state_sha256: String,
    pub closing_state_sha256: String,
    pub report_code_sha256: String,
}

pub(super) struct WaterTrace {
    plant: PlantId,
    slot: Option<usize>,
    present_steps: u64,
    total: WaterDemandBalance,
    layers: BTreeMap<usize, WaterDemandBalance>,
    others: BTreeMap<PlantId, OtherWaterUse>,
}
pub(super) enum WaterObservation<'a> {
    Plant(&'a mut WaterTrace),
    Areas(&'a mut super::area_water::AreaTrace),
}
impl WaterTrace {
    pub(super) fn begin(&mut self, plants: &[Plant]) {
        self.slot = plants.binary_search_by_key(&self.plant, |p| p.id).ok();
        self.present_steps += u64::from(self.slot.is_some());
    }
    pub(super) fn matches(&self, requests: &[Demand<usize>]) -> bool {
        self.slot
            .and_then(|slot| requests.binary_search_by_key(&slot, |r| r.plant).ok())
            .is_some_and(|i| requests[i].requested_m3 > 0.)
    }
    pub(super) fn record(
        &mut self,
        id: PlantId,
        layer: usize,
        request: f64,
        available: f64,
        grant: f64,
    ) {
        if id == self.plant {
            self.total.record(request, available, grant);
            self.layers
                .entry(layer)
                .or_default()
                .record(request, available, grant);
        } else if request > 0. {
            let other = self.others.entry(id).or_default();
            other.requested_m3 += request;
            other.received_m3 += grant;
        }
    }
}

impl Run {
    /// The closing boundary's management follows the final allocation. Reading cannot move the cursor.
    pub fn plant_water_use(
        &self,
        plant: PlantId,
        start: Tick,
        end: Tick,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<PlantWaterUse> {
        let origin = self.garden().start();
        if start < origin
            || start >= end
            || end > self.state().at
            || (end.0 - origin.0) % self.step_seconds() != 0
        {
            return Err(Error::Invalid(
                "plant water interval requires ordered committed boundaries through the cursor",
            ));
        }
        let mut run = self.clone();
        run.seek_interruptible(start, &mut cancelled)?;
        let opening_state_sha256 = run.state().hash()?;
        let mut trace = WaterTrace {
            plant,
            slot: None,
            present_steps: 0,
            total: Default::default(),
            layers: BTreeMap::new(),
            others: BTreeMap::new(),
        };
        while run.state().at < end {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            run.current = Arc::new(run.advance(
                None,
                None,
                Some(WaterObservation::Plant(&mut trace)),
                &mut cancelled,
            )?);
        }
        let present_at_close = run
            .state()
            .plants
            .binary_search_by_key(&plant, |p| p.id)
            .is_ok();
        if trace.present_steps == 0 && !present_at_close {
            return Err(Error::Invalid(
                "plant absent throughout the requested water interval",
            ));
        }
        Ok(PlantWaterUse {
            format: "plant-water-use",
            plant,
            start_utc_s: start,
            end_utc_s: end,
            interval_steps: ((end.0 - start.0) / self.step_seconds()) as u64,
            present_steps: trace.present_steps,
            present_at_close,
            layer_bottoms_m: self.world.bottoms_m.clone(),
            total: trace.total,
            layers: trace.layers,
            other_plants: trace.others,
            scenario_sha256: self.input_hash().to_owned(),
            manifest_sha256: self.manifest_hash()?,
            opening_state_sha256,
            closing_state_sha256: run.state().hash()?,
            report_code_sha256: checksum(include_bytes!("water_use.rs")),
        })
    }
}
