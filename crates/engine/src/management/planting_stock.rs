//! Opening stock available for planting decisions, independent of the current live census.
use crate::{
    Result,
    living::{Form, Run},
    uptake::PlantId,
};
use serde::Serialize;
use std::collections::BTreeMap;

/// Starting dimensions and carbon are for the single stem used by a transplant.
/// A leaf profile identifies the response provider independently of the source stem's taxon.
#[derive(Serialize)]
pub struct StockEntry<'a> {
    pub id: PlantId,
    pub origin: &'static str,
    pub label: Option<&'a str>,
    pub source_taxon: Option<&'a str>,
    pub field_tag: Option<&'a str>,
    pub provenance: Option<&'a str>,
    pub source_class_stems: Option<u32>,
    pub form: Form,
    pub leaf_profile: Option<u32>,
    pub root_zone: Option<u32>,
    pub height_m: f64,
    pub structural_mol_c_per_stem: f64,
    pub reserve_mol_c_per_stem: f64,
}

impl Run {
    pub fn planting_stock_catalog(&self) -> Result<Vec<StockEntry<'_>>> {
        let observed: BTreeMap<_, _> = self
            .initial_inventories()
            .iter()
            .flat_map(|group| {
                group
                    .stems
                    .iter()
                    .map(|s| (s.plant_id, (s, group.source.as_str())))
            })
            .collect();
        let mut entries =
            Vec::with_capacity(self.planting_templates().len() + self.nursery_stock().len());
        for template in self.planting_templates() {
            let p = template.one_stem()?;
            let cohort = template.cohort.as_ref();
            let inventory = observed.get(&template.id);
            let survey = template.crown_survey.as_deref();
            entries.push(StockEntry {
                id: template.id,
                origin: if cohort.is_some() {
                    "opening_cohort"
                } else {
                    "opening_individual"
                },
                label: None,
                source_taxon: cohort
                    .map(|c| c.taxon.as_str())
                    .or_else(|| inventory.map(|(s, _)| s.taxon.as_str()))
                    .or_else(|| survey.map(|s| s.taxon.as_str())),
                field_tag: inventory.map(|(s, _)| s.tag.as_str()),
                provenance: cohort
                    .map(|c| c.provenance.as_str())
                    .or_else(|| inventory.map(|(_, source)| *source))
                    .or_else(|| survey.map(|s| s.source.as_str())),
                source_class_stems: cohort.map(|c| c.stems),
                form: p.form,
                leaf_profile: p.leaf_profile,
                root_zone: p.root_zone,
                height_m: p.height_m,
                structural_mol_c_per_stem: p.structural_mol_c,
                reserve_mol_c_per_stem: p.reserve_mol_c,
            });
        }
        for p in self.nursery_stock() {
            entries.push(StockEntry {
                id: p.id,
                origin: "off_site_nursery",
                label: Some(&p.label),
                source_taxon: p.crown_survey.as_ref().map(|s| s.taxon.as_str()),
                field_tag: None,
                provenance: Some(&p.provenance),
                source_class_stems: None,
                form: p.form,
                leaf_profile: p.leaf_profile,
                root_zone: None,
                height_m: p.height_m,
                structural_mol_c_per_stem: p.structural_mol_c,
                reserve_mol_c_per_stem: p.reserve_mol_c,
            });
        }
        Ok(entries)
    }
}
