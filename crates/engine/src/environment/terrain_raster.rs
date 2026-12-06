//! Random-access Esri GridFloat elevations prepared in plot-local ENU metres.
use crate::{Error, Grid, Metres, Result, checksum};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const TILE_CELLS: u32 = 32;
pub struct TerrainRaster {
    data: File,
    /// Counts of elevation samples, including the outer mesh vertices.
    pub samples: [u32; 2],
    /// ENU coordinates of the southwest sample centre.
    pub southwest_m: [f64; 2],
    pub spacing_m: f64,
    pub header_sha256: String,
    little_endian: bool,
    nodata: f32,
}

#[derive(Debug)]
pub struct Window {
    pub first: [u32; 2],
    pub grid: Grid,
    pub elevations: Vec<f64>,
}

impl TerrainRaster {
    pub fn open(header: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        File::open(header)?.take(8193).read_to_end(&mut bytes)?;
        if bytes.len() > 8192 {
            return Err(Error::Invalid("terrain header length"));
        }
        let mut fields = BTreeMap::new();
        for line in std::str::from_utf8(&bytes)
            .map_err(|_| Error::Invalid("terrain header encoding"))?
            .lines()
            .filter(|l| !l.trim().is_empty())
        {
            let mut words = line.split_whitespace();
            let (Some(key), Some(value), None) = (words.next(), words.next(), words.next()) else {
                return Err(Error::Invalid("terrain header entry"));
            };
            if fields.insert(key.to_ascii_lowercase(), value).is_some() {
                return Err(Error::Invalid("duplicate terrain header entry"));
            }
        }
        let get = |k: &str| {
            fields
                .get(k)
                .copied()
                .ok_or(Error::Invalid("missing terrain header entry"))
        };
        let num = |k: &str| -> Result<f64> {
            get(k)?
                .parse()
                .map_err(|_| Error::Invalid("terrain header coordinate"))
        };
        let count = |k: &str| -> Result<u32> {
            get(k)?
                .parse()
                .map_err(|_| Error::Invalid("terrain sample count"))
        };
        let samples = [count("ncols")?, count("nrows")?];
        let spacing_m = num("cellsize")?;
        let southwest_m = [
            num("xllcorner")? + spacing_m / 2.,
            num("yllcorner")? + spacing_m / 2.,
        ];
        let nodata = get("nodata_value")?
            .parse::<f32>()
            .map_err(|_| Error::Invalid("terrain nodata sentinel"))?;
        let little_endian = match get("byteorder")?.to_ascii_uppercase().as_str() {
            "LSBFIRST" => true,
            "MSBFIRST" => false,
            _ => return Err(Error::Invalid("terrain byte order")),
        };
        if fields.len() != 7
            || samples.iter().any(|&v| v < 2)
            || !spacing_m.is_finite()
            || spacing_m <= 0.
            || !southwest_m
                .iter()
                .zip(samples)
                .all(|(&a, n)| a.is_finite() && (a + spacing_m * f64::from(n - 1)).is_finite())
        {
            return Err(Error::Invalid(
                "GridFloat dimensions, ENU origin, spacing or header fields",
            ));
        }
        let data = File::open(header.with_extension("flt"))?;
        let expected = (u64::from(samples[0]) * u64::from(samples[1]))
            .checked_mul(4)
            .ok_or(Error::Invalid("raster byte extent"))?;
        if data.metadata()?.len() != expected {
            return Err(Error::Invalid("terrain length differs from header"));
        }
        Ok(Self {
            data,
            samples,
            southwest_m,
            spacing_m,
            header_sha256: checksum(&bytes),
            little_endian,
            nodata,
        })
    }

    /// Horizontal offsets are sample indices from the southwest. Read each row at its file offset.
    pub fn window(&mut self, first: [u32; 2], cells: [u32; 2]) -> Result<Window> {
        let grid = Grid {
            columns: cells[0],
            rows: cells[1],
            width_m: Metres(self.spacing_m),
        };
        grid.cells()?;
        if !(0..2).all(|axis| {
            first[axis]
                .checked_add(cells[axis])
                .is_some_and(|last| last < self.samples[axis])
        }) {
            return Err(Error::Invalid("terrain window outside raster"));
        }
        let width = cells[0] as usize + 1;
        let mut elevations = Vec::with_capacity(width * (cells[1] as usize + 1));
        let mut row = vec![0; 4 * width];
        for y in first[1]..=first[1] + cells[1] {
            let north_row = self.samples[1] - 1 - y;
            let offset =
                (u64::from(north_row) * u64::from(self.samples[0]) + u64::from(first[0])) * 4;
            self.data.seek(SeekFrom::Start(offset))?;
            self.data.read_exact(&mut row)?;
            for bytes in row.as_chunks::<4>().0 {
                let v = if self.little_endian {
                    f32::from_le_bytes(*bytes)
                } else {
                    f32::from_be_bytes(*bytes)
                };
                if !v.is_finite() || v == self.nodata {
                    return Err(Error::Invalid("missing terrain sample in requested window"));
                }
                elevations.push(f64::from(v));
            }
        }
        Ok(Window {
            first,
            grid,
            elevations,
        })
    }
    /// One shared row/column of elevations on adjacent tile seams.
    pub fn tile(&mut self, x: u32, y: u32) -> Result<Window> {
        let mut first = [0; 2];
        let mut cells = [0; 2];
        for (i, tile) in [x, y].into_iter().enumerate() {
            first[i] = tile
                .checked_mul(TILE_CELLS)
                .filter(|a| *a < self.samples[i] - 1)
                .ok_or(Error::Invalid("terrain tile outside raster"))?;
            cells[i] = TILE_CELLS.min(self.samples[i] - 1 - first[i]);
        }
        self.window(first, cells)
    }
    pub fn plot(&mut self, plot: &Grid) -> Result<Window> {
        plot.cells()?;
        let aligned = |metres: f64| -> Result<u32> {
            let index = (metres / self.spacing_m).round();
            if !(0. ..=f64::from(u32::MAX)).contains(&index)
                || (index * self.spacing_m - metres).abs() > 1e-8 * self.spacing_m
            {
                return Err(Error::Invalid(
                    "plot edges must align with terrain sample centres",
                ));
            }
            Ok(index as u32)
        };
        let first = [
            aligned(-self.southwest_m[0])?,
            aligned(-self.southwest_m[1])?,
        ];
        let cells = [
            aligned(plot.width_m.0 * f64::from(plot.columns))?,
            aligned(plot.width_m.0 * f64::from(plot.rows))?,
        ];
        let w = self.window(first, cells)?;
        if !plot.same_extent(&w.grid) {
            return Err(Error::Invalid("terrain plot extent mismatch"));
        }
        Ok(w)
    }
}

/// Materialize just the plot window. Saved runs then replay without external raster access.
pub fn import(scene: &[u8], path: &Path, source: &str) -> Result<Vec<u8>> {
    if source.trim().is_empty() {
        return Err(Error::Invalid("terrain provenance required"));
    }
    let mut scenario: serde_json::Value = serde_json::from_slice(scene)?;
    let plot: Grid = serde_json::from_value(scenario["environment"]["grid"].clone())?;
    let mut raster = TerrainRaster::open(path)?;
    let window = raster.plot(&plot)?;
    let terrain = serde_json::json!({"grid":window.grid,"vertex_up_m":window.elevations});
    let provenance = format!(
        "GridFloat ENU metre elevations, southwest sample {:?}, header SHA-256 {}, plot terrain SHA-256 {}, source {}",
        window.first,
        raster.header_sha256,
        checksum(&serde_json::to_vec(&terrain)?),
        source
    );
    let geometry = &mut scenario["environment"]["geometry"];
    if geometry.is_null() {
        *geometry = serde_json::json!({"model":crate::garden::geometry::MODEL,"buildings":[]});
    }
    if !geometry.is_object() {
        return Err(Error::Invalid("site geometry object required"));
    }
    let provenance = match geometry["provenance"].as_str() {
        Some(old) => format!("{old}\n{provenance}"),
        None => provenance,
    };
    geometry["provenance"] = provenance.into();
    geometry["terrain"] = terrain;
    let output = serde_json::to_vec_pretty(&scenario)?;
    crate::living::Run::from_json(&output)?;
    Ok(output)
}
