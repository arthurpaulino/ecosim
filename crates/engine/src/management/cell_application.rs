//! Equal-area management cells selected by the player or a headless planning tool.
use super::*;

pub(super) fn sorted_cells(run: &Run, cells: &mut [u32]) -> Result<()> {
    let size = run.garden().grid().cells()?;
    cells.sort_unstable();
    if cells.is_empty()
        || cells.len() > size
        || cells.last().is_some_and(|&id| id as usize >= size)
        || cells.windows(2).any(|p| p[0] == p[1])
    {
        return Err(Error::Invalid(
            "select distinct treatment cells within the site",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CellApplication {
    at: Tick,
    cells: Vec<u32>,
    material: Material,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Material {
    Water { litres_per_cell: f64 },
    MineralN { mg_per_cell: u32 },
}

impl CellApplication {
    pub(super) fn events(mut self, run: &Run) -> Result<Vec<Event>> {
        sorted_cells(run, &mut self.cells)?;
        if self.cells.len() > 16384 - run.events().len() {
            return Err(Error::Invalid(
                "area treatment exceeds remaining event slots",
            ));
        }
        match self.material {
            Material::Water { litres_per_cell } if !positive(litres_per_cell / 1000.) => {
                return Err(Error::Invalid("water dose must be positive"));
            }
            Material::MineralN { mg_per_cell: 0 } => {
                return Err(Error::Invalid("nitrogen dose must be positive"));
            }
            _ => {}
        }
        let grid = run.garden().grid();
        let sequence = run.next_sequence()?;
        self.cells
            .into_iter()
            .enumerate()
            .map(|(i, cell)| {
                let action = match self.material {
                    Material::Water { litres_per_cell } => Action::Irrigate {
                        cell: CellId(cell),
                        volume_m3: litres_per_cell / 1000.,
                    },
                    Material::MineralN { mg_per_cell } => Action::Nitrogen {
                        flow: NitrogenFlow::Apply {
                            east_m: (f64::from(cell % grid.columns) + 0.5) * grid.width_m.0,
                            north_m: (f64::from(cell / grid.columns) + 0.5) * grid.width_m.0,
                            mg_n: mg_per_cell,
                        },
                    },
                };
                Ok(Event {
                    at: self.at,
                    sequence: sequence
                        .checked_add(i as u32)
                        .ok_or(Error::Invalid("event sequence exhausted"))?,
                    action,
                })
            })
            .collect()
    }
}
