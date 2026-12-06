//! A terrain read queue independent of scientific replay. One bounded window per request.
use crate::JoinWorker;
use ecosim::{
    Error, Grid, Metres, Result,
    terrain_raster::{TILE_CELLS, TerrainRaster, Window},
};
use godot::prelude::*;
use std::path::Path;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

type Tile = [u32; 2];
struct Reader {
    requests: SyncSender<Tile>,
    frames: Receiver<(Tile, Result<Window>)>,
    _worker: JoinWorker,
}
#[derive(GodotClass)]
#[class(base=RefCounted,init)]
struct SiteTerrainStream {
    reader: Option<Reader>,
    base: Base<RefCounted>,
}
#[godot_api]
impl SiteTerrainStream {
    #[func]
    fn configure(
        &mut self,
        path: GString,
        cols: u32,
        rows: u32,
        width_m: f64,
        heights: PackedFloat64Array,
    ) -> VarDictionary {
        match self.open(
            Path::new(&path.to_string()),
            Grid {
                columns: cols,
                rows,
                width_m: Metres(width_m),
            },
            heights.as_slice(),
        ) {
            Ok(layout) => layout,
            Err(e) => vdict! {"error"=>&GString::from(e.to_string().as_str())},
        }
    }
    fn open(&mut self, path: &Path, plot: Grid, heights: &[f64]) -> Result<VarDictionary> {
        let mut raster = TerrainRaster::open(path)?;
        let w = raster.plot(&plot)?;
        if w.grid.columns != plot.columns || w.grid.rows != plot.rows || w.elevations != heights {
            return Err(Error::Invalid(
                "context elevations differ from the imported simulation terrain",
            ));
        }
        let layout = vdict! {"spacing_m"=>raster.spacing_m,"tile_cells"=>TILE_CELLS as i64,"columns"=>i64::from(raster.samples[0]-1),"rows"=>i64::from(raster.samples[1]-1),"anchor_x"=>i64::from(w.first[0]),"anchor_y"=>i64::from(w.first[1])};
        let (requests, jobs) = sync_channel::<Tile>(1);
        let (outputs, frames) = sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("site-terrain".into())
            .spawn(move || {
                while let Ok(id) = jobs.recv() {
                    let result = raster.tile(id[0], id[1]);
                    if outputs.send((id, result)).is_err() {
                        break;
                    }
                }
            })?;
        self.reader = Some(Reader {
            requests,
            frames,
            _worker: JoinWorker(Some(worker)),
        });
        Ok(layout)
    }
    #[func]
    fn request_tile(&self, x: u32, y: u32) -> bool {
        self.reader
            .as_ref()
            .is_some_and(|r| r.requests.try_send([x, y]).is_ok())
    }
    #[func]
    fn poll_tile(&self) -> VarDictionary {
        let Some(r) = &self.reader else {
            return VarDictionary::new();
        };
        let Ok(([x, y], frame)) = r.frames.try_recv() else {
            return VarDictionary::new();
        };
        match frame {
            Ok(w) => {
                let heights: PackedFloat64Array = w.elevations.into_iter().collect();
                vdict! {"x"=>i64::from(x),"y"=>i64::from(y),"first_x"=>i64::from(w.first[0]),"first_y"=>i64::from(w.first[1]),"columns"=>i64::from(w.grid.columns),"rows"=>i64::from(w.grid.rows),"up_m"=>&heights}
            }
            Err(e) => {
                vdict! {"x"=>i64::from(x),"y"=>i64::from(y),"error"=>&GString::from(e.to_string().as_str())}
            }
        }
    }
}
