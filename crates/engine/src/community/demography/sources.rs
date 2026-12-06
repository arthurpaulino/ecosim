use super::*;

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Mother {
    Named(PlantId),
    Stand(StandSource),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StandSource {
    pub(super) taxon: String,
    area: PlotRect,
    minimum_age_years: u16,
    max_classes: u32,
}

impl Mother {
    pub(super) fn named(&self) -> Option<PlantId> {
        match self {
            Self::Named(id) => Some(*id),
            Self::Stand(_) => None,
        }
    }
    pub(super) fn slots(&self) -> u32 {
        match self {
            Self::Named(_) => 1,
            Self::Stand(source) => source.max_classes,
        }
    }
}

impl StandSource {
    pub(super) fn validate(&self, grid: &crate::Grid) -> Result<()> {
        if self.taxon.trim().is_empty() || !self.area.within_plot(grid) {
            return Err(Error::Invalid(
                "stand seed source needs a taxon and area inside the site",
            ));
        }
        Ok(())
    }
    pub(super) fn mothers(&self, s: &State) -> Result<Vec<PlantId>> {
        let mut mothers = Vec::new();
        // The living records are already in permanent ID order, including new classes.
        for p in &s.plants {
            let (taxon, established) = if let Some(c) = &p.cohort {
                (&c.taxon, c.established_at)
            } else if let Some(c) = &p.opening_class {
                (&c.taxon, c.established_at)
            } else {
                continue;
            };
            if *taxon != self.taxon || !self.area.contains(p.east_m, p.north_m) {
                continue;
            }
            // An undated cohort was already alive at entry. Elapsed observation time
            // can prove minimum age without assigning a biological establishment date.
            let mature = chrono::DateTime::from_timestamp(established.unwrap_or(p.planted_at).0, 0)
                .and_then(|date| {
                    date.checked_add_months(chrono::Months::new(
                        12 * u32::from(self.minimum_age_years),
                    ))
                })
                .ok_or(Error::Invalid(
                    "stand maturity anniversary outside the supported UTC calendar",
                ))?;
            if s.at.0 >= mature.timestamp() {
                if mothers.len() == self.max_classes as usize {
                    return Err(Error::Invalid(
                        "more mature source classes than reserved crop lots",
                    ));
                }
                mothers.push(p.id);
            }
        }
        Ok(mothers)
    }
}

impl Crop {
    fn lot_bases(&self) -> impl Iterator<Item = u32> + '_ {
        std::iter::once(self.lot).chain(self.landings.iter().map(|b| b.lot))
    }
    pub(super) fn reserved_lots(&self) -> impl Iterator<Item = u32> + '_ {
        self.lot_bases()
            .flat_map(|base| (0..self.mother.slots()).map(move |offset| base + offset))
    }
}

impl Demography {
    /// Bound expansion before enumerating IDs, including for an untrusted input file.
    pub(in crate::living) fn check_source_ranges(&self) -> Result<()> {
        let mut total = 0u64;
        for crop in self.crops.iter().filter(|c| c.mother.named().is_none()) {
            let count = crop.mother.slots();
            if count == 0
                || count as usize > MAX_OPENING_PLANTS
                || crop
                    .lot_bases()
                    .any(|base| base.checked_add(count - 1).is_none())
            {
                return Err(Error::Invalid("stand crop lot range or class count"));
            }
            total += u64::from(count) * (1 + crop.landings.len() as u64);
        }
        if total > 16384 {
            return Err(Error::Invalid("stand crop reserved lot limit"));
        }
        Ok(())
    }
    pub(in crate::living) fn uses_stand_sources(&self) -> bool {
        self.crops.iter().any(|c| c.mother.named().is_none())
    }
}
