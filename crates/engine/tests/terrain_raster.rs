use ecosim::{
    Grid, Metres, Result, Tick,
    living::Run,
    terrain_raster::{TerrainRaster, import},
};
use std::{
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
const SCENE: &[u8] = include_bytes!("../../../data/site-geometry.json");
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/terrain/synthetic.hdr")
}

#[test]
fn read_crop_and_tile_seams_match_the_standalone_solver() -> Result<()> {
    let mut r = TerrainRaster::open(&fixture())?;
    let w = r.plot(&Grid {
        columns: 2,
        rows: 1,
        width_m: Metres(1.),
    })?;
    assert_eq!(w.first, [48, 48]);
    for (i, &z) in w.elevations.iter().enumerate() {
        let x = 48 + i % 3;
        let y = 48 + i / 3;
        assert_eq!(z, ((x + 2 * y) % 11) as f64 / 8.);
    }
    let left = r.tile(0, 0)?;
    let right = r.tile(1, 0)?;
    for y in 0..=32 {
        assert_eq!(left.elevations[y * 33 + 32], right.elevations[y * 33]);
    }
    let edge = r.tile(4, 3)?;
    assert_eq!((edge.grid.columns, edge.grid.rows), (3, 3));
    assert!(r.tile(5, 3).is_err());
    let data = import(SCENE, &fixture(), "synthetic test")?;
    let mut run = Run::from_json(&data)?;
    let geometry = run.garden().geometry().unwrap();
    assert_eq!(geometry.buildings.len(), 1);
    assert!(geometry.provenance.contains("synthetic test"));
    assert_eq!(geometry.terrain.as_ref().unwrap().vertex_up_m, w.elevations);
    let hash = run.seek(Tick(1718974800))?.hash()?;
    let archive = tempfile::NamedTempFile::new()?;
    run.save(archive.path())?;
    assert_eq!(Run::load(archive.path())?.state().hash()?, hash);
    Ok(())
}

#[test]
fn random_access_above_four_gib_handles_missing_data_and_big_endian() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let hdr = dir.path().join("large.hdr");
    let cols = 65538u64;
    let rows = 32770u64;
    fs::write(
        &hdr,
        format!(
            "NCOLS {cols}\nNROWS {rows}\nXLLCORNER -0.5\nYLLCORNER -0.5\nCELLSIZE 1\nNODATA_VALUE -9999\nBYTEORDER MSBFIRST\n"
        ),
    )?;
    let mut file = File::create(hdr.with_extension("flt"))?;
    file.set_len(cols * rows * 4)?;
    // Southwest corner is at the start of the last physical row.
    file.seek(SeekFrom::Start((rows - 1) * cols * 4))?;
    file.write_all(&(-2.5f32).to_be_bytes())?;
    file.write_all(&(8.25f32).to_be_bytes())?;
    file.write_all(&(-9999f32).to_be_bytes())?;
    let mut r = TerrainRaster::open(&hdr)?;
    assert_eq!(r.window([0, 0], [1, 1])?.elevations, [-2.5, 8.25, 0., 0.]);
    assert!(r.window([1, 0], [1, 1]).is_err());
    assert!(r.window([u32::MAX, 0], [1, 1]).is_err());
    assert!(
        r.window([0, 0], [cols as u32 - 1, rows as u32 - 1])
            .is_err()
    );
    file.set_len(32)?;
    assert!(r.tile(0, 0).is_err());
    assert!(TerrainRaster::open(&hdr).is_err());
    Ok(())
}
