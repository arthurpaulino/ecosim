//! Pure-Rust GeoTIFF (`.tif` / `.tiff`) decoder for DEM elevations and categorical rasters.
//!
//! Supports Classic TIFF (42) and BigTIFF (43), Little-Endian (`II`) and Big-Endian (`MM`),
//! strip and tile layouts, Uncompressed (1), Deflate/Zlib (8 / 32946), and PackBits (32773),
//! integer horizontal differencing (Predictor 2) and IEEE floating-point horizontal predictor
//! (Predictor 3), `u8`/`i16`/`u16`/`i32`/`u32`/`f32`/`f64` samples, `ModelPixelScale`,
//! `ModelTiepoint`, `ModelTransformation`, `GeoKeyDirectory` EPSG codes, and `GDAL_NODATA`.
use super::{
    ImportedCategoricalRaster, ImportedElevationGrid, fill_nodata_grid, resample_raster_to_vertices,
};
use crate::geodesy::{CrsSpec, Wgs84Point};
use crate::{Error, Result, checksum};
use std::collections::{BTreeMap, BTreeSet};

const MAX_RASTER_PIXELS: usize = 25_000_000;
const MAX_DECOMPRESSED_CHUNK: usize = 64 * 1024 * 1024;

#[derive(Copy, Clone, Debug)]
enum Endian {
    Little,
    Big,
}

struct Reader<'a> {
    data: &'a [u8],
    endian: Endian,
}

impl<'a> Reader<'a> {
    fn u16_at(&self, off: usize) -> Result<u16> {
        let end = off
            .checked_add(2)
            .ok_or(Error::Invalid("GeoTIFF offset overflow"))?;
        let b: [u8; 2] = self
            .data
            .get(off..end)
            .ok_or(Error::Invalid("GeoTIFF truncated u16"))?
            .try_into()
            .map_err(|_| Error::Invalid("GeoTIFF u16 slice"))?;
        Ok(match self.endian {
            Endian::Little => u16::from_le_bytes(b),
            Endian::Big => u16::from_be_bytes(b),
        })
    }

    fn u32_at(&self, off: usize) -> Result<u32> {
        let end = off
            .checked_add(4)
            .ok_or(Error::Invalid("GeoTIFF offset overflow"))?;
        let b: [u8; 4] = self
            .data
            .get(off..end)
            .ok_or(Error::Invalid("GeoTIFF truncated u32"))?
            .try_into()
            .map_err(|_| Error::Invalid("GeoTIFF u32 slice"))?;
        Ok(match self.endian {
            Endian::Little => u32::from_le_bytes(b),
            Endian::Big => u32::from_be_bytes(b),
        })
    }

    fn u64_at(&self, off: usize) -> Result<u64> {
        let end = off
            .checked_add(8)
            .ok_or(Error::Invalid("GeoTIFF offset overflow"))?;
        let b: [u8; 8] = self
            .data
            .get(off..end)
            .ok_or(Error::Invalid("GeoTIFF truncated u64"))?
            .try_into()
            .map_err(|_| Error::Invalid("GeoTIFF u64 slice"))?;
        Ok(match self.endian {
            Endian::Little => u64::from_le_bytes(b),
            Endian::Big => u64::from_be_bytes(b),
        })
    }
}

#[derive(Clone, Debug)]
struct TagEntry {
    field_type: u16,
    count: usize,
    value_offset_bytes: [u8; 8],
    is_bigtiff: bool,
}

impl TagEntry {
    fn type_size(field_type: u16) -> Option<usize> {
        match field_type {
            1 | 2 | 6 | 7 => Some(1),              // BYTE, ASCII, SBYTE, UNDEFINED
            3 | 8 => Some(2),                      // SHORT, SSHORT
            4 | 9 | 11 => Some(4),                 // LONG, SLONG, FLOAT
            5 | 10 | 12 | 16 | 17 | 18 => Some(8), // RATIONAL, SRATIONAL, DOUBLE, LONG8, SLONG8, IFD8
            _ => None,
        }
    }

    fn raw_slice<'a>(&'a self, r: &'a Reader<'a>) -> Result<&'a [u8]> {
        let elem_size = Self::type_size(self.field_type)
            .ok_or(Error::Invalid("unsupported GeoTIFF tag type"))?;
        let total = elem_size
            .checked_mul(self.count)
            .ok_or(Error::Invalid("GeoTIFF tag byte count overflow"))?;
        let inline_cap = if self.is_bigtiff { 8 } else { 4 };
        if total <= inline_cap {
            Ok(&self.value_offset_bytes[..total])
        } else {
            let offset = if self.is_bigtiff {
                match r.endian {
                    Endian::Little => u64::from_le_bytes(self.value_offset_bytes) as usize,
                    Endian::Big => u64::from_be_bytes(self.value_offset_bytes) as usize,
                }
            } else {
                let b4 = [
                    self.value_offset_bytes[0],
                    self.value_offset_bytes[1],
                    self.value_offset_bytes[2],
                    self.value_offset_bytes[3],
                ];
                match r.endian {
                    Endian::Little => u32::from_le_bytes(b4) as usize,
                    Endian::Big => u32::from_be_bytes(b4) as usize,
                }
            };
            let end = offset
                .checked_add(total)
                .ok_or(Error::Invalid("GeoTIFF tag offset overflow"))?;
            r.data
                .get(offset..end)
                .ok_or(Error::Invalid("GeoTIFF tag payload outside file"))
        }
    }

    fn as_u64_vec(&self, r: &Reader<'_>) -> Result<Vec<u64>> {
        let raw = self.raw_slice(r)?;
        let mut out = Vec::with_capacity(self.count);
        for i in 0..self.count {
            let v = match self.field_type {
                1 => u64::from(raw[i]),
                3 => {
                    let b: [u8; 2] = raw[i * 2..i * 2 + 2].try_into().unwrap();
                    u64::from(match r.endian {
                        Endian::Little => u16::from_le_bytes(b),
                        Endian::Big => u16::from_be_bytes(b),
                    })
                }
                4 => {
                    let b: [u8; 4] = raw[i * 4..i * 4 + 4].try_into().unwrap();
                    u64::from(match r.endian {
                        Endian::Little => u32::from_le_bytes(b),
                        Endian::Big => u32::from_be_bytes(b),
                    })
                }
                16 | 18 => {
                    let b: [u8; 8] = raw[i * 8..i * 8 + 8].try_into().unwrap();
                    match r.endian {
                        Endian::Little => u64::from_le_bytes(b),
                        Endian::Big => u64::from_be_bytes(b),
                    }
                }
                _ => return Err(Error::Invalid("GeoTIFF tag expected integer values")),
            };
            out.push(v);
        }
        Ok(out)
    }

    fn as_f64_vec(&self, r: &Reader<'_>) -> Result<Vec<f64>> {
        let raw = self.raw_slice(r)?;
        let mut out = Vec::with_capacity(self.count);
        for i in 0..self.count {
            let v = match self.field_type {
                12 => {
                    let b: [u8; 8] = raw[i * 8..i * 8 + 8].try_into().unwrap();
                    match r.endian {
                        Endian::Little => f64::from_le_bytes(b),
                        Endian::Big => f64::from_be_bytes(b),
                    }
                }
                11 => {
                    let b: [u8; 4] = raw[i * 4..i * 4 + 4].try_into().unwrap();
                    f64::from(match r.endian {
                        Endian::Little => f32::from_le_bytes(b),
                        Endian::Big => f32::from_be_bytes(b),
                    })
                }
                _ => return Err(Error::Invalid("GeoTIFF tag expected floating-point values")),
            };
            out.push(v);
        }
        Ok(out)
    }

    fn as_ascii(&self, r: &Reader<'_>) -> Result<String> {
        let raw = self.raw_slice(r)?;
        let trimmed = raw.split(|&b| b == 0).next().unwrap_or(raw);
        Ok(String::from_utf8_lossy(trimmed).trim().to_string())
    }
}

/// Decoded single-band GeoTIFF raster (band 0 if multi-band), north-to-south row-major.
#[derive(Clone, Debug)]
pub struct GeoTiffRaster {
    pub width: usize,
    pub height: usize,
    pub values: Vec<Option<f64>>,
    pub crs: CrsSpec,
    pub geo_transform: Option<[f64; 6]>,
    pub nodata: Option<f64>,
}

impl GeoTiffRaster {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 8 {
            return Err(Error::Invalid("GeoTIFF too small"));
        }
        let endian = match &bytes[0..2] {
            b"II" => Endian::Little,
            b"MM" => Endian::Big,
            _ => return Err(Error::Invalid("GeoTIFF invalid byte-order signature")),
        };
        let r = Reader {
            data: bytes,
            endian,
        };
        let magic = r.u16_at(2)?;
        let (is_bigtiff, ifd_offset) = match magic {
            42 => (false, r.u32_at(4)? as usize),
            43 => {
                let offset_size = r.u16_at(4)?;
                if offset_size != 8 {
                    return Err(Error::Invalid("unsupported BigTIFF offset width"));
                }
                (true, r.u64_at(8)? as usize)
            }
            _ => return Err(Error::Invalid("not a TIFF/GeoTIFF file")),
        };

        let tags = parse_ifd(&r, ifd_offset, is_bigtiff)?;
        let width = get_u64(&tags, &r, 256)? as usize;
        let height = get_u64(&tags, &r, 257)? as usize;
        if width < 2 || height < 2 || width.saturating_mul(height) > MAX_RASTER_PIXELS {
            return Err(Error::Invalid("GeoTIFF dimensions out of supported range"));
        }
        let samples_per_pixel = get_u64_opt(&tags, &r, 277)?.unwrap_or(1) as usize;
        if samples_per_pixel == 0 || samples_per_pixel > 64 {
            return Err(Error::Invalid("GeoTIFF invalid SamplesPerPixel"));
        }
        let bits_list = tags
            .get(&258)
            .ok_or(Error::Invalid("GeoTIFF missing BitsPerSample"))?
            .as_u64_vec(&r)?;
        let bits_per_sample = *bits_list
            .first()
            .ok_or(Error::Invalid("GeoTIFF empty BitsPerSample"))?
            as usize;
        if !matches!(bits_per_sample, 8 | 16 | 32 | 64) {
            return Err(Error::Invalid("unsupported GeoTIFF BitsPerSample"));
        }
        let compression = get_u64_opt(&tags, &r, 259)?.unwrap_or(1);
        let planar_config = get_u64_opt(&tags, &r, 284)?.unwrap_or(1);
        let predictor = get_u64_opt(&tags, &r, 317)?.unwrap_or(1);
        let sample_format = tags
            .get(&339)
            .and_then(|t| t.as_u64_vec(&r).ok())
            .and_then(|v| v.first().copied())
            .unwrap_or(1);
        let nodata = tags
            .get(&42113)
            .and_then(|t| t.as_ascii(&r).ok())
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite());

        let geo_transform = parse_geotransform(&tags, &r)?;
        let crs = parse_geokeys_crs(&tags, &r, geo_transform, width, height);

        let bytes_per_sample = bits_per_sample / 8;
        let pixel_stride_samples = if planar_config == 2 {
            1
        } else {
            samples_per_pixel
        };
        let mut raw_values = vec![None; width * height];

        if tags.contains_key(&324) {
            // Tiled TIFF
            let tile_w = get_u64(&tags, &r, 322)? as usize;
            let tile_h = get_u64(&tags, &r, 323)? as usize;
            if tile_w == 0 || tile_h == 0 {
                return Err(Error::Invalid("GeoTIFF invalid tile dimensions"));
            }
            let offsets = tags
                .get(&324)
                .ok_or(Error::Invalid("GeoTIFF missing TileOffsets"))?
                .as_u64_vec(&r)?;
            let counts = tags
                .get(&325)
                .ok_or(Error::Invalid("GeoTIFF missing TileByteCounts"))?
                .as_u64_vec(&r)?;
            let tiles_x = width.div_ceil(tile_w);
            let tiles_y = height.div_ceil(tile_h);
            let band_tiles = tiles_x * tiles_y;
            if offsets.len() < band_tiles || counts.len() < band_tiles {
                return Err(Error::Invalid("GeoTIFF tile table truncated"));
            }
            for ty in 0..tiles_y {
                for tx in 0..tiles_x {
                    let idx = ty * tiles_x + tx;
                    // GDAL / COG sparse all-NoData tiles encode offset=0, count=0.
                    if offsets[idx] == 0 && counts[idx] == 0 {
                        continue;
                    }
                    let expected_bytes = tile_w
                        .checked_mul(tile_h)
                        .and_then(|v| v.checked_mul(pixel_stride_samples))
                        .and_then(|v| v.checked_mul(bytes_per_sample))
                        .ok_or(Error::Invalid("GeoTIFF tile size overflow"))?;
                    let chunk = decode_chunk(
                        bytes,
                        offsets[idx] as usize,
                        counts[idx] as usize,
                        compression,
                        expected_bytes,
                    )?;
                    let mut buf = chunk;
                    undo_predictor(
                        &mut buf,
                        predictor,
                        tile_w,
                        tile_h,
                        pixel_stride_samples,
                        bytes_per_sample,
                        r.endian,
                    )?;
                    for row_in_tile in 0..tile_h {
                        let gy = ty * tile_h + row_in_tile;
                        if gy >= height {
                            break;
                        }
                        for col_in_tile in 0..tile_w {
                            let gx = tx * tile_w + col_in_tile;
                            if gx >= width {
                                break;
                            }
                            let byte_off = (row_in_tile * tile_w + col_in_tile)
                                * pixel_stride_samples
                                * bytes_per_sample;
                            let val = decode_sample(
                                &buf,
                                byte_off,
                                bits_per_sample,
                                sample_format,
                                r.endian,
                            )?;
                            raw_values[gy * width + gx] = filter_nodata(val, nodata);
                        }
                    }
                }
            }
        } else {
            // Stripped TIFF
            let offsets = tags
                .get(&273)
                .ok_or(Error::Invalid("GeoTIFF missing StripOffsets"))?
                .as_u64_vec(&r)?;
            let counts = tags
                .get(&279)
                .ok_or(Error::Invalid("GeoTIFF missing StripByteCounts"))?
                .as_u64_vec(&r)?;
            let rows_per_strip = get_u64_opt(&tags, &r, 278)?
                .map(|v| v as usize)
                .unwrap_or(height)
                .max(1);
            let strips_in_band = height.div_ceil(rows_per_strip);
            if offsets.len() < strips_in_band || counts.len() < strips_in_band {
                return Err(Error::Invalid("GeoTIFF strip table truncated"));
            }
            for s in 0..strips_in_band {
                if offsets[s] == 0 && counts[s] == 0 {
                    continue;
                }
                let y0 = s * rows_per_strip;
                let strip_rows = (height - y0).min(rows_per_strip);
                let expected_bytes = width
                    .checked_mul(strip_rows)
                    .and_then(|v| v.checked_mul(pixel_stride_samples))
                    .and_then(|v| v.checked_mul(bytes_per_sample))
                    .ok_or(Error::Invalid("GeoTIFF strip size overflow"))?;
                let mut buf = decode_chunk(
                    bytes,
                    offsets[s] as usize,
                    counts[s] as usize,
                    compression,
                    expected_bytes,
                )?;
                undo_predictor(
                    &mut buf,
                    predictor,
                    width,
                    strip_rows,
                    pixel_stride_samples,
                    bytes_per_sample,
                    r.endian,
                )?;
                for ry in 0..strip_rows {
                    let gy = y0 + ry;
                    for gx in 0..width {
                        let byte_off = (ry * width + gx) * pixel_stride_samples * bytes_per_sample;
                        let val = decode_sample(
                            &buf,
                            byte_off,
                            bits_per_sample,
                            sample_format,
                            r.endian,
                        )?;
                        raw_values[gy * width + gx] = filter_nodata(val, nodata);
                    }
                }
            }
        }

        // Handle rare positive Y pixel scale (south-to-north TIFF): flip to north-to-south.
        let mut final_values = raw_values;
        let mut final_gt = geo_transform;
        if let Some(mut gt) = final_gt
            && gt[5] > 0.0
        {
            let mut flipped = vec![None; width * height];
            for y in 0..height {
                let dst_y = height - 1 - y;
                flipped[dst_y * width..(dst_y + 1) * width]
                    .copy_from_slice(&final_values[y * width..(y + 1) * width]);
            }
            final_values = flipped;
            gt[0] += gt[2] * height as f64;
            gt[2] = -gt[2];
            gt[3] += gt[5] * height as f64;
            gt[5] = -gt[5];
            final_gt = Some(gt);
        }

        Ok(Self {
            width,
            height,
            values: final_values,
            crs,
            geo_transform: final_gt,
            nodata,
        })
    }
}

fn filter_nodata(val: f64, nodata: Option<f64>) -> Option<f64> {
    if !val.is_finite() {
        return None;
    }
    if let Some(nd) = nodata
        && (val - nd).abs() <= 1e-6 * nd.abs().max(1.0)
    {
        return None;
    }
    Some(val)
}

fn parse_ifd(r: &Reader<'_>, offset: usize, is_bigtiff: bool) -> Result<BTreeMap<u16, TagEntry>> {
    let mut tags = BTreeMap::new();
    let (count, mut cursor) = if is_bigtiff {
        let next = offset
            .checked_add(8)
            .ok_or(Error::Invalid("BigTIFF IFD offset overflow"))?;
        (r.u64_at(offset)? as usize, next)
    } else {
        let next = offset
            .checked_add(2)
            .ok_or(Error::Invalid("TIFF IFD offset overflow"))?;
        (r.u16_at(offset)? as usize, next)
    };
    if count > 4096 {
        return Err(Error::Invalid("GeoTIFF IFD entry count unreasonable"));
    }
    let entry_size = if is_bigtiff { 20usize } else { 12usize };
    let end_ifd = cursor
        .checked_add(
            count
                .checked_mul(entry_size)
                .ok_or(Error::Invalid("GeoTIFF IFD size overflow"))?,
        )
        .ok_or(Error::Invalid("GeoTIFF IFD end overflow"))?;
    if end_ifd > r.data.len() {
        return Err(Error::Invalid("GeoTIFF IFD extends past end of file"));
    }
    for _ in 0..count {
        let tag_id = r.u16_at(cursor)?;
        let field_type = r.u16_at(cursor + 2)?;
        let (val_count, val_bytes) = if is_bigtiff {
            let cnt = r.u64_at(cursor + 4)? as usize;
            let raw: [u8; 8] = r
                .data
                .get(cursor + 12..cursor + 20)
                .ok_or(Error::Invalid("BigTIFF truncated entry"))?
                .try_into()
                .map_err(|_| Error::Invalid("BigTIFF entry slice"))?;
            (cnt, raw)
        } else {
            let cnt = r.u32_at(cursor + 4)? as usize;
            let b4 = r
                .data
                .get(cursor + 8..cursor + 12)
                .ok_or(Error::Invalid("TIFF truncated entry"))?;
            let raw = [b4[0], b4[1], b4[2], b4[3], 0, 0, 0, 0];
            (cnt, raw)
        };
        tags.insert(
            tag_id,
            TagEntry {
                field_type,
                count: val_count,
                value_offset_bytes: val_bytes,
                is_bigtiff,
            },
        );
        cursor += entry_size;
    }
    Ok(tags)
}

fn get_u64(tags: &BTreeMap<u16, TagEntry>, r: &Reader<'_>, id: u16) -> Result<u64> {
    get_u64_opt(tags, r, id)?.ok_or(Error::Invalid("GeoTIFF missing required tag"))
}

fn get_u64_opt(tags: &BTreeMap<u16, TagEntry>, r: &Reader<'_>, id: u16) -> Result<Option<u64>> {
    match tags.get(&id) {
        Some(t) => Ok(t.as_u64_vec(r)?.into_iter().next()),
        None => Ok(None),
    }
}

fn parse_geotransform(tags: &BTreeMap<u16, TagEntry>, r: &Reader<'_>) -> Result<Option<[f64; 6]>> {
    if let Some(mtag) = tags.get(&34264) {
        let m = mtag.as_f64_vec(r)?;
        if m.len() >= 16 {
            return Ok(Some([m[3], m[0], m[1], m[7], m[4], m[5]]));
        }
    }
    if let (Some(scale_tag), Some(tie_tag)) = (tags.get(&33550), tags.get(&33922)) {
        let s = scale_tag.as_f64_vec(r)?;
        let t = tie_tag.as_f64_vec(r)?;
        if s.len() >= 2 && t.len() >= 6 && s[0] > 0.0 && s[1] > 0.0 {
            let origin_x = t[3] - t[0] * s[0];
            let origin_y = t[4] + t[1] * s[1];
            return Ok(Some([origin_x, s[0], 0.0, origin_y, 0.0, -s[1]]));
        }
    }
    Ok(None)
}

fn parse_geokeys_crs(
    tags: &BTreeMap<u16, TagEntry>,
    r: &Reader<'_>,
    gt: Option<[f64; 6]>,
    width: usize,
    height: usize,
) -> CrsSpec {
    if let Some(gkd) = tags.get(&34735)
        && let Ok(keys) = gkd.as_u64_vec(r)
        && keys.len() >= 4
    {
        let num_keys = keys[3] as usize;
        let mut projected_epsg = None;
        let mut geographic_epsg = None;
        for k in 0..num_keys {
            let base = 4 + k * 4;
            if base + 3 >= keys.len() {
                break;
            }
            let key_id = keys[base];
            let tiff_tag_loc = keys[base + 1];
            let value_offset = keys[base + 3] as u32;
            if tiff_tag_loc == 0 {
                if key_id == 3072 && value_offset != 32767 {
                    projected_epsg = Some(value_offset);
                } else if key_id == 2048 && value_offset != 32767 {
                    geographic_epsg = Some(value_offset);
                }
            }
        }
        if let Some(code) = projected_epsg
            && let Some(spec) = CrsSpec::from_epsg(code)
        {
            return spec;
        }
        if let Some(code) = geographic_epsg
            && let Some(spec) = CrsSpec::from_epsg(code)
        {
            return spec;
        }
    }
    if let Some(gt) = gt {
        let x_min = gt[0].min(gt[0] + gt[1] * width as f64);
        let y_min = gt[3].min(gt[3] + gt[5] * height as f64);
        return super::ascii_grid::infer_raster_crs(
            x_min,
            y_min,
            gt[1].abs(),
            gt[5].abs(),
            width,
            height,
        );
    }
    CrsSpec::LocalEnu
}

fn decode_chunk(
    file: &[u8],
    offset: usize,
    byte_count: usize,
    compression: u64,
    expected_bytes: usize,
) -> Result<Vec<u8>> {
    if expected_bytes > MAX_DECOMPRESSED_CHUNK {
        return Err(Error::Invalid("GeoTIFF chunk exceeds memory budget"));
    }
    let end = offset
        .checked_add(byte_count)
        .ok_or(Error::Invalid("GeoTIFF chunk offset overflow"))?;
    let src = file
        .get(offset..end)
        .ok_or(Error::Invalid("GeoTIFF chunk outside file bounds"))?;
    let out = match compression {
        1 => src.to_vec(),
        8 | 32946 => {
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(src, MAX_DECOMPRESSED_CHUNK)
                .or_else(|_| {
                    miniz_oxide::inflate::decompress_to_vec_with_limit(src, MAX_DECOMPRESSED_CHUNK)
                })
                .map_err(|_| Error::Invalid("GeoTIFF Deflate decompression failed"))?
        }
        32773 => decode_packbits(src, expected_bytes)?,
        _ => return Err(Error::Invalid("unsupported GeoTIFF compression scheme")),
    };
    if out.len() < expected_bytes {
        return Err(Error::Invalid(
            "GeoTIFF decoded chunk shorter than expected",
        ));
    }
    Ok(out)
}

fn decode_packbits(src: &[u8], expected: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(expected);
    let mut i = 0;
    while i < src.len() && out.len() < expected {
        let n = src[i] as i8;
        i += 1;
        if n >= 0 {
            let count = n as usize + 1;
            if i + count > src.len() {
                return Err(Error::Invalid("GeoTIFF PackBits literal overrun"));
            }
            out.extend_from_slice(&src[i..i + count]);
            i += count;
        } else if n != -128 {
            let count = (1 - i32::from(n)) as usize;
            if i >= src.len() {
                return Err(Error::Invalid("GeoTIFF PackBits run overrun"));
            }
            let b = src[i];
            i += 1;
            out.resize(out.len() + count, b);
        }
    }
    Ok(out)
}

fn undo_predictor(
    buf: &mut [u8],
    predictor: u64,
    width: usize,
    rows: usize,
    stride_samples: usize,
    bytes_per_sample: usize,
    endian: Endian,
) -> Result<()> {
    match predictor {
        1 => Ok(()),
        2 => {
            // Horizontal integer differencing predictor
            let row_bytes = width * stride_samples * bytes_per_sample;
            for r in 0..rows {
                let row = &mut buf[r * row_bytes..(r + 1) * row_bytes];
                match bytes_per_sample {
                    1 => {
                        for i in stride_samples..row.len() {
                            row[i] = row[i].wrapping_add(row[i - stride_samples]);
                        }
                    }
                    2 => {
                        let step = stride_samples * 2;
                        for off in (step..row.len()).step_by(2) {
                            let prev = read_u16_slice(&row[off - step..off - step + 2], endian);
                            let cur = read_u16_slice(&row[off..off + 2], endian);
                            write_u16_slice(&mut row[off..off + 2], cur.wrapping_add(prev), endian);
                        }
                    }
                    4 => {
                        let step = stride_samples * 4;
                        for off in (step..row.len()).step_by(4) {
                            let prev = read_u32_slice(&row[off - step..off - step + 4], endian);
                            let cur = read_u32_slice(&row[off..off + 4], endian);
                            write_u32_slice(&mut row[off..off + 4], cur.wrapping_add(prev), endian);
                        }
                    }
                    8 => {
                        let step = stride_samples * 8;
                        for off in (step..row.len()).step_by(8) {
                            let prev = read_u64_slice(&row[off - step..off - step + 8], endian);
                            let cur = read_u64_slice(&row[off..off + 8], endian);
                            write_u64_slice(&mut row[off..off + 8], cur.wrapping_add(prev), endian);
                        }
                    }
                    _ => {}
                }
            }
            Ok(())
        }
        3 => {
            // TIFF Technical Note 3: Floating-point horizontal predictor (byte-plane delta + shuffle)
            let samples_per_row = width * stride_samples;
            let row_bytes = samples_per_row * bytes_per_sample;
            let mut tmp = vec![0u8; row_bytes];
            for r in 0..rows {
                let row = &mut buf[r * row_bytes..(r + 1) * row_bytes];
                // Step 1: horizontal byte delta per row (stride = stride_samples)
                for i in stride_samples..row_bytes {
                    row[i] = row[i].wrapping_add(row[i - stride_samples]);
                }
                // Step 2: unshuffle byte planes back into native endian float words.
                // Plane 0 holds MSB of every sample; Plane (bps-1) holds LSB.
                for s in 0..samples_per_row {
                    for b in 0..bytes_per_sample {
                        let plane_byte = row[b * samples_per_row + s];
                        let dst_byte = match endian {
                            Endian::Big => s * bytes_per_sample + b,
                            Endian::Little => s * bytes_per_sample + (bytes_per_sample - 1 - b),
                        };
                        tmp[dst_byte] = plane_byte;
                    }
                }
                row.copy_from_slice(&tmp);
            }
            Ok(())
        }
        _ => Err(Error::Invalid("unsupported GeoTIFF predictor")),
    }
}

fn decode_sample(
    buf: &[u8],
    off: usize,
    bits: usize,
    sample_format: u64,
    endian: Endian,
) -> Result<f64> {
    let bytes = bits / 8;
    let slice = buf
        .get(off..off + bytes)
        .ok_or(Error::Invalid("GeoTIFF sample out of range"))?;
    Ok(match (bits, sample_format) {
        (8, 2) => f64::from(slice[0] as i8),
        (8, _) => f64::from(slice[0]),
        (16, 2) => f64::from(read_u16_slice(slice, endian) as i16),
        (16, _) => f64::from(read_u16_slice(slice, endian)),
        (32, 3) => f64::from(f32::from_bits(read_u32_slice(slice, endian))),
        (32, 2) => f64::from(read_u32_slice(slice, endian) as i32),
        (32, _) => f64::from(read_u32_slice(slice, endian)),
        (64, 3) => f64::from_bits(read_u64_slice(slice, endian)),
        (64, 2) => (read_u64_slice(slice, endian) as i64) as f64,
        (64, _) => read_u64_slice(slice, endian) as f64,
        _ => return Err(Error::Invalid("unsupported GeoTIFF sample format")),
    })
}

fn read_u16_slice(s: &[u8], e: Endian) -> u16 {
    let b: [u8; 2] = s.try_into().unwrap();
    match e {
        Endian::Little => u16::from_le_bytes(b),
        Endian::Big => u16::from_be_bytes(b),
    }
}

fn write_u16_slice(s: &mut [u8], v: u16, e: Endian) {
    let b = match e {
        Endian::Little => v.to_le_bytes(),
        Endian::Big => v.to_be_bytes(),
    };
    s.copy_from_slice(&b);
}

fn read_u32_slice(s: &[u8], e: Endian) -> u32 {
    let b: [u8; 4] = s.try_into().unwrap();
    match e {
        Endian::Little => u32::from_le_bytes(b),
        Endian::Big => u32::from_be_bytes(b),
    }
}

fn write_u32_slice(s: &mut [u8], v: u32, e: Endian) {
    let b = match e {
        Endian::Little => v.to_le_bytes(),
        Endian::Big => v.to_be_bytes(),
    };
    s.copy_from_slice(&b);
}

fn read_u64_slice(s: &[u8], e: Endian) -> u64 {
    let b: [u8; 8] = s.try_into().unwrap();
    match e {
        Endian::Little => u64::from_le_bytes(b),
        Endian::Big => u64::from_be_bytes(b),
    }
}

fn write_u64_slice(s: &mut [u8], v: u64, e: Endian) {
    let b = match e {
        Endian::Little => v.to_le_bytes(),
        Endian::Big => v.to_be_bytes(),
    };
    s.copy_from_slice(&b);
}

pub fn import_elevation(
    bytes: &[u8],
    target_cols: usize,
    target_rows: usize,
    target_width_m: f64,
    origin: Wgs84Point,
    label: &str,
) -> Result<ImportedElevationGrid> {
    let tif = GeoTiffRaster::parse(bytes)?;
    let filled = fill_nodata_grid(&tif.values, tif.width, tif.height)?;
    let (vertex_up_m, geo_aligned) = resample_raster_to_vertices(
        &filled,
        tif.width,
        tif.height,
        tif.crs,
        tif.geo_transform,
        target_cols,
        target_rows,
        target_width_m,
        origin,
    );
    let min_e = vertex_up_m.iter().copied().fold(f64::INFINITY, f64::min);
    let max_e = vertex_up_m
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let mode = if geo_aligned {
        "georeferenced window"
    } else {
        "fit to site extent"
    };
    Ok(ImportedElevationGrid {
        format: "geotiff".to_string(),
        crs: tif.crs,
        cols: target_cols,
        rows: target_rows,
        vertex_up_m,
        min_elevation_m: min_e,
        max_elevation_m: max_e,
        source_width: tif.width,
        source_height: tif.height,
        summary: format!(
            "Imported {}×{} GeoTIFF DEM ({}, {mode}, {:.1}–{:.1} m) from {label}",
            tif.width,
            tif.height,
            tif.crs.label(),
            min_e,
            max_e
        ),
        source_sha256: checksum(bytes),
    })
}

pub fn import_categorical(bytes: &[u8]) -> Result<ImportedCategoricalRaster> {
    let tif = GeoTiffRaster::parse(bytes)?;
    let gt = tif
        .geo_transform
        .unwrap_or([0.0, 1.0, 0.0, tif.height as f64, 0.0, -1.0]);
    let mut distinct = BTreeSet::new();
    let values_north_to_south: Vec<Option<i64>> = tif
        .values
        .into_iter()
        .map(|opt| {
            opt.map(|v| {
                let code = v.round() as i64;
                distinct.insert(code);
                code
            })
        })
        .collect();
    Ok(ImportedCategoricalRaster {
        format: "geotiff".to_string(),
        crs: tif.crs,
        cols: tif.width,
        rows: tif.height,
        cell_size_x: gt[1].abs(),
        cell_size_y: gt[5].abs(),
        origin_x: gt[0],
        origin_y: gt[3],
        nodata: tif.nodata.map(|v| v.round() as i64),
        values_north_to_south,
        distinct_codes: distinct.into_iter().collect(),
        source_sha256: checksum(bytes),
    })
}
