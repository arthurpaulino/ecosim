//! Lossless, branch-shared storage for the two large water fields of a checkpoint.
use super::WATER_BYTES_PER_SLOT;
use sha2::{Digest, Sha256};
use std::io::{self, Read, Seek, Write};
use tempfile::SpooledTempFile;

const WORDS_PER_BLOCK: usize = 1024;

pub(super) struct StoredWater {
    pub(super) bytes: SpooledTempFile,
    uniform: Vec<bool>,
    reporting_len: usize,
    physical_len: Option<usize>,
    digest: [u8; 32],
}

impl StoredWater {
    pub(super) fn write(reporting: &[f64], physical: Option<&[f64]>) -> io::Result<Self> {
        let mut file = tempfile::spooled_tempfile(WATER_BYTES_PER_SLOT);
        let mut digest = Sha256::new();
        let mut buffer = [0; WORDS_PER_BLOCK * 8];
        let mut uniform = Vec::new();
        for field in std::iter::once(reporting).chain(physical) {
            for chunk in field.chunks(WORDS_PER_BLOCK) {
                let same = chunk.iter().all(|x| x.to_bits() == chunk[0].to_bits());
                uniform.push(same);
                let values = if same { &chunk[..1] } else { chunk };
                let bytes = &mut buffer[..values.len() * 8];
                for (word, value) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(values) {
                    *word = value.to_le_bytes();
                }
                file.write_all(bytes)?;
                digest.update(bytes);
            }
        }
        Ok(Self {
            bytes: file,
            reporting_len: reporting.len(),
            physical_len: physical.map(<[f64]>::len),
            uniform,
            digest: digest.finalize().into(),
        })
    }

    pub(super) fn read(&mut self) -> io::Result<(Vec<f64>, Option<Vec<f64>>)> {
        let file = &mut self.bytes;
        file.rewind()?;
        let mut digest = Sha256::new();
        let mut uniform = self.uniform.iter().copied();
        let mut buffer = [0; WORDS_PER_BLOCK * 8];
        let mut read_field = |len| -> io::Result<Vec<f64>> {
            let mut field = Vec::with_capacity(len);
            while field.len() < len {
                let words = (len - field.len()).min(WORDS_PER_BLOCK);
                let same = uniform.next().expect("immutable checkpoint block layout");
                let bytes = &mut buffer[..if same { 8 } else { words * 8 }];
                file.read_exact(bytes)?;
                digest.update(&*bytes);
                if same {
                    let value = f64::from_le_bytes(bytes[..8].try_into().unwrap());
                    field.resize(field.len() + words, value);
                } else {
                    field.extend(
                        bytes
                            .as_chunks::<8>()
                            .0
                            .iter()
                            .copied()
                            .map(f64::from_le_bytes),
                    );
                }
            }
            Ok(field)
        };
        let reporting = read_field(self.reporting_len)?;
        let physical = self.physical_len.map(read_field).transpose()?;
        if <[u8; 32]>::from(digest.finalize()) != self.digest {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "checkpoint water checksum",
            ));
        }
        Ok((reporting, physical))
    }
}
