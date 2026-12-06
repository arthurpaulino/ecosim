//! Reconcile declared inclusive opening classes with tagged component inventories.
use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize)]
pub struct OpeningClass {
    pub id: PlantId,
    pub taxon: String,
    pub established_at: Option<Tick>,
}

/// Initial pools have already incorporated any source-specific carbon observations.
/// Debit each tissue separately before the first state or budget is committed.
pub(super) fn reconcile(s: &Scenario, plants: &mut Vec<Plant>) -> Result<()> {
    let mut groups = BTreeMap::<PlantId, Vec<_>>::new();
    for stem in s.initial_inventories.iter().flat_map(|i| &i.stems) {
        if let Some(class) = stem.included_in_class {
            groups.entry(class).or_default().push(stem);
        }
    }
    let mut empty = BTreeSet::new();
    for (id, mut members) in groups {
        let index = plants
            .binary_search_by_key(&id, |p| p.id)
            .map_err(|_| Error::Invalid("unknown inclusive opening class"))?;
        let source = &plants[index];
        let class = source.cohort.as_ref().ok_or(Error::Invalid(
            "overlapping inventory needs a source size class",
        ))?;
        if class.woody_area_index.is_some_and(|wai| wai > 0.) {
            return Err(Error::Invalid(
                "individual woody interception is unresolved for a class with prescribed woody area",
            ));
        }
        let remaining = class
            .stems
            .checked_sub(members.len() as u32)
            .ok_or(Error::Invalid(
                "more tagged members than stems in opening class",
            ))?;
        let lineage = OpeningClass {
            id,
            taxon: class.taxon.clone(),
            established_at: class.established_at,
        };
        members.sort_unstable_by_key(|stem| stem.plant_id);
        let mut totals = [0.; 4];
        let mut indices = Vec::with_capacity(members.len());
        for stem in members {
            let i = plants
                .binary_search_by_key(&stem.plant_id, |p| p.id)
                .expect("validated initial inventory");
            let member = &plants[i];
            if member.form != source.form || stem.taxon != class.taxon || stem.east_m.is_none() {
                return Err(Error::Invalid(
                    "class member needs matching taxon, form and a supplied position",
                ));
            }
            if let Some(map) = &s.opening_communities
                && map.owns_class(id)
                && map
                    .grid
                    .locate(Metres(member.east_m), Metres(member.north_m))
                    != map
                        .grid
                        .locate(Metres(source.east_m), Metres(source.north_m))
            {
                return Err(Error::Invalid(
                    "tagged member outside its source community cell",
                ));
            }
            for (sum, amount) in totals.iter_mut().zip(stocks(member)) {
                *sum += amount;
            }
            indices.push(i);
        }
        let mut balance = stocks(source);
        for (available, assigned) in balance.iter_mut().zip(totals) {
            // Forward error of the ordered sum of nonnegative stocks plus subtraction.
            let tolerance =
                (*available).max(assigned) * (f64::EPSILON * (indices.len() + 2) as f64);
            let residual = *available - assigned;
            if !assigned.is_finite()
                || residual < -tolerance
                || (remaining == 0 && residual.abs() > tolerance)
            {
                return Err(Error::Invalid(
                    "tagged members do not reconcile to inclusive opening carbon pools",
                ));
            }
            *available = residual.max(0.);
        }
        if remaining == 0 {
            empty.insert(id);
        } else {
            let residual = &mut plants[index];
            let [wood_or_structural, leaf, root, reserve] = balance;
            residual.structural_mol_c = if residual.organs.is_some() {
                let organs = OrganPools::from_amounts(leaf, wood_or_structural, root)?;
                let total = organs.total();
                residual.organs = Some(organs);
                total
            } else {
                wood_or_structural
            };
            if !positive(residual.structural_mol_c) {
                return Err(Error::Invalid(
                    "residual living class requires structural carbon",
                ));
            }
            residual.initial_structural_mol_c = residual.structural_mol_c;
            residual.reserve_mol_c = reserve;
            residual.cohort.as_mut().unwrap().stems = remaining;
            s.dimensions(residual)?;
        }
        for i in indices {
            plants[i].opening_class = Some(Box::new(lineage.clone()));
        }
    }
    if !empty.is_empty() {
        plants.retain(|p| !empty.contains(&p.id));
    }
    Ok(())
}

fn stocks(p: &Plant) -> [f64; 4] {
    match &p.organs {
        Some(o) => [o.wood_mol_c, o.leaf_mol_c, o.root_mol_c, p.reserve_mol_c],
        None => [p.structural_mol_c, 0., 0., p.reserve_mol_c],
    }
}
