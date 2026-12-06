//! Minimal safe ZIP archive reader (Stored + Deflate) for KMZ and zipped Shapefiles.
use crate::{Error, Result};
use std::collections::BTreeMap;

const EOCD_SIG: u32 = 0x0605_4b50;
const CD_SIG: u32 = 0x0201_4b50;
const LFH_SIG: u32 = 0x0403_4b50;
const MAX_ENTRY_UNCOMPRESSED: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;

#[derive(Clone, Debug)]
struct ZipEntry {
    compression_method: u16,
    compressed_size: usize,
    uncompressed_size: usize,
    local_header_offset: usize,
}

/// Read-only in-memory ZIP archive supporting Stored (0) and Deflate (8) entries.
pub struct ZipArchive<'a> {
    data: &'a [u8],
    entries: BTreeMap<String, ZipEntry>,
}

impl<'a> ZipArchive<'a> {
    pub fn from_bytes(data: &'a [u8]) -> Result<Self> {
        if data.len() < 22 {
            return Err(Error::Invalid("ZIP archive too short"));
        }
        let search_start = data.len().saturating_sub(22 + 65_535);
        let mut eocd_pos = None;
        let mut i = data.len() - 22;
        loop {
            if read_u32_le(data, i) == Some(EOCD_SIG) {
                let comment_len = read_u16_le(data, i + 20).unwrap_or(0) as usize;
                if i + 22 + comment_len == data.len() {
                    eocd_pos = Some(i);
                    break;
                }
            }
            if i == search_start {
                break;
            }
            i -= 1;
        }
        let eocd = eocd_pos.ok_or(Error::Invalid("ZIP End of Central Directory not found"))?;
        let total_entries =
            read_u16_le(data, eocd + 10).ok_or(Error::Invalid("truncated ZIP EOCD"))? as usize;
        if total_entries > MAX_ENTRIES {
            return Err(Error::Invalid("ZIP archive exceeds entry limit"));
        }
        let cd_size = read_u32_le(data, eocd + 12)
            .ok_or(Error::Invalid("truncated ZIP central directory size"))?
            as usize;
        let cd_offset = read_u32_le(data, eocd + 16)
            .ok_or(Error::Invalid("truncated ZIP central directory offset"))?
            as usize;
        if cd_offset
            .checked_add(cd_size)
            .is_none_or(|end| end > data.len())
        {
            return Err(Error::Invalid("ZIP central directory outside archive"));
        }

        let mut entries = BTreeMap::new();
        let mut cursor = cd_offset;
        let cd_end = cd_offset + cd_size;
        for _ in 0..total_entries {
            if cursor + 46 > cd_end {
                return Err(Error::Invalid("truncated ZIP central directory header"));
            }
            if read_u32_le(data, cursor) != Some(CD_SIG) {
                return Err(Error::Invalid("invalid ZIP central directory signature"));
            }
            let compression_method = read_u16_le(data, cursor + 10).unwrap_or(0);
            let compressed_size = read_u32_le(data, cursor + 20).unwrap_or(0) as usize;
            let uncompressed_size = read_u32_le(data, cursor + 24).unwrap_or(0) as usize;
            let name_len = read_u16_le(data, cursor + 28).unwrap_or(0) as usize;
            let extra_len = read_u16_le(data, cursor + 30).unwrap_or(0) as usize;
            let comment_len = read_u16_le(data, cursor + 32).unwrap_or(0) as usize;
            let local_header_offset = read_u32_le(data, cursor + 42).unwrap_or(0) as usize;

            let name_start = cursor + 46;
            let name_end = name_start + name_len;
            let next_cursor = name_end + extra_len + comment_len;
            if next_cursor > cd_end {
                return Err(Error::Invalid("truncated ZIP entry metadata"));
            }
            let name = String::from_utf8_lossy(&data[name_start..name_end]).into_owned();
            if !name.ends_with('/') {
                entries.insert(
                    name,
                    ZipEntry {
                        compression_method,
                        compressed_size,
                        uncompressed_size,
                        local_header_offset,
                    },
                );
            }
            cursor = next_cursor;
        }
        Ok(Self { data, entries })
    }

    pub fn entry_names(&self) -> Vec<&str> {
        self.entries.keys().map(String::as_str).collect()
    }

    /// Find the first entry whose lowercased path ends with `ext` (e.g. `".kml"`, `".shp"`),
    /// ignoring macOS `__MACOSX/` resource fork metadata entries.
    pub fn find_by_ext(&self, ext: &str) -> Option<&str> {
        let lower_ext = ext.to_ascii_lowercase();
        self.entries.keys().map(String::as_str).find(|name| {
            let low = name.to_ascii_lowercase();
            let base = low.rsplit('/').next().unwrap_or(low.as_str());
            !low.starts_with("__macosx/") && !base.starts_with("._") && low.ends_with(&lower_ext)
        })
    }

    pub fn read_entry(&self, name: &str) -> Result<Vec<u8>> {
        let entry = self
            .entries
            .get(name)
            .ok_or(Error::Invalid("ZIP entry not found"))?;
        if entry.uncompressed_size > MAX_ENTRY_UNCOMPRESSED
            || entry.compressed_size > MAX_ENTRY_UNCOMPRESSED
        {
            return Err(Error::Invalid("ZIP entry exceeds size limit"));
        }
        let lh = entry.local_header_offset;
        if lh + 30 > self.data.len() || read_u32_le(self.data, lh) != Some(LFH_SIG) {
            return Err(Error::Invalid("invalid ZIP local file header"));
        }
        let lh_name_len = read_u16_le(self.data, lh + 26).unwrap_or(0) as usize;
        let lh_extra_len = read_u16_le(self.data, lh + 28).unwrap_or(0) as usize;
        let payload_start = lh + 30 + lh_name_len + lh_extra_len;
        let payload_end = payload_start
            .checked_add(entry.compressed_size)
            .ok_or(Error::Invalid("ZIP payload overflow"))?;
        if payload_end > self.data.len() {
            return Err(Error::Invalid("ZIP payload exceeds archive length"));
        }
        let payload = &self.data[payload_start..payload_end];
        match entry.compression_method {
            0 => Ok(payload.to_vec()),
            8 => {
                miniz_oxide::inflate::decompress_to_vec_with_limit(payload, MAX_ENTRY_UNCOMPRESSED)
                    .map_err(|_| Error::Invalid("ZIP deflate decompression failed"))
            }
            _ => Err(Error::Invalid("unsupported ZIP compression method")),
        }
    }
}

/// Build a valid ZIP archive in memory (useful for tests and export fixtures).
#[cfg(test)]
pub(crate) fn build_zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, content, compress) in files {
        let lfh_offset = out.len() as u32;
        let (method, payload) = if compress {
            (8u16, miniz_oxide::deflate::compress_to_vec(content, 6))
        } else {
            (0u16, content.to_vec())
        };
        let crc = crc32_ieee(content);
        let name_bytes = name.as_bytes();
        // Local File Header
        out.extend_from_slice(&LFH_SIG.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(content.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&payload);

        // Central Directory Header
        cd.extend_from_slice(&CD_SIG.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes()); // version made by
        cd.extend_from_slice(&20u16.to_le_bytes()); // version needed
        cd.extend_from_slice(&0u16.to_le_bytes()); // flags
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(content.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // extra
        cd.extend_from_slice(&0u16.to_le_bytes()); // comment
        cd.extend_from_slice(&0u16.to_le_bytes()); // disk
        cd.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        cd.extend_from_slice(&0u32.to_le_bytes()); // external attr
        cd.extend_from_slice(&lfh_offset.to_le_bytes());
        cd.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&EOCD_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out
}

#[cfg(test)]
fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xedb8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn read_u16_le(data: &[u8], offset: usize) -> Option<u16> {
    let slice: [u8; 2] = data.get(offset..offset + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(slice))
}

fn read_u32_le(data: &[u8], offset: usize) -> Option<u32> {
    let slice: [u8; 4] = data.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(slice))
}
