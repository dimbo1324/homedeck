//! HyperLogLog with 2^12 registers (standard error about 1.6 %): distinct authors of a
//! chat-day, a discussion or a topic in 4 KB at most, mergeable by taking register maxima.

use super::codec::{Reader, put_varint};
use super::{SketchError, hash64};

pub const PRECISION: u32 = 12;
const REGISTERS: usize = 1 << PRECISION;
const SEED: u64 = 0x4859_5045_524c_4c01;
const MAGIC: &[u8; 4] = b"HDHL";
const VERSION: u8 = 1;
const MODE_DENSE: u8 = 0;
const MODE_SPARSE: u8 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyperLogLog {
    registers: Vec<u8>,
}

impl Default for HyperLogLog {
    fn default() -> Self {
        Self::new()
    }
}

impl HyperLogLog {
    pub fn new() -> Self {
        Self {
            registers: vec![0; REGISTERS],
        }
    }

    pub fn add(&mut self, key: &[u8]) {
        self.add_hash(hash64(SEED, key));
    }

    pub fn add_i64(&mut self, key: i64) {
        self.add(&key.to_le_bytes());
    }

    fn add_hash(&mut self, hash: u64) {
        let index = (hash >> (64 - PRECISION)) as usize;
        let rest = (hash << PRECISION) | (1u64 << (PRECISION - 1));
        let rank = rest.leading_zeros() as u8 + 1;
        if rank > self.registers[index] {
            self.registers[index] = rank;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.registers.iter().all(|register| *register == 0)
    }

    pub fn estimate(&self) -> u64 {
        let m = REGISTERS as f64;
        let alpha = 0.7213 / (1.0 + 1.079 / m);
        let mut sum = 0.0f64;
        let mut zeros = 0usize;
        for register in &self.registers {
            sum += 2f64.powi(-i32::from(*register));
            if *register == 0 {
                zeros += 1;
            }
        }
        let raw = alpha * m * m / sum;
        let estimate = if raw <= 2.5 * m && zeros > 0 {
            m * (m / zeros as f64).ln()
        } else {
            raw
        };
        estimate.round() as u64
    }

    pub fn merge(&mut self, other: &Self) {
        for (register, theirs) in self.registers.iter_mut().zip(&other.registers) {
            *register = (*register).max(*theirs);
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let nonzero = self
            .registers
            .iter()
            .filter(|register| **register != 0)
            .count();
        let mut out = Vec::with_capacity(16 + nonzero.min(REGISTERS / 2) * 3);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        out.push(PRECISION as u8);
        if nonzero * 2 < REGISTERS {
            out.push(MODE_SPARSE);
            put_varint(&mut out, nonzero as u64);
            let mut previous = 0usize;
            for (index, register) in self.registers.iter().enumerate().filter(|(_, r)| **r != 0) {
                put_varint(&mut out, (index - previous) as u64);
                out.push(*register);
                previous = index;
            }
        } else {
            out.push(MODE_DENSE);
            out.extend_from_slice(&self.registers);
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, SketchError> {
        let mut reader = Reader::new(bytes);
        reader.expect_header(MAGIC, "hyperloglog", VERSION)?;
        if u32::from(reader.u8()?) != PRECISION {
            return Err(SketchError::Shape(
                "another HyperLogLog precision".to_string(),
            ));
        }
        let mut registers = vec![0u8; REGISTERS];
        match reader.u8()? {
            MODE_DENSE => registers.copy_from_slice(reader.take(REGISTERS)?),
            MODE_SPARSE => {
                let count = reader.varint_usize()?;
                let mut index = 0usize;
                for position in 0..count {
                    let step = reader.varint_usize()?;
                    index = if position == 0 {
                        step
                    } else {
                        index
                            .checked_add(step)
                            .ok_or(SketchError::Malformed("an index overflow"))?
                    };
                    *registers
                        .get_mut(index)
                        .ok_or(SketchError::Malformed("a register index out of range"))? =
                        reader.u8()?;
                }
            }
            _ => return Err(SketchError::Malformed("an unknown HyperLogLog mode")),
        }
        Ok(Self { registers })
    }
}
