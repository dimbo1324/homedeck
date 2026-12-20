//! Count-Min Sketch with ε = 0.001 and δ = 0.01: an estimate exceeds the true count by at
//! most ε·N with probability 1 − δ, and is never below it.

use super::codec::{Reader, put_varint};
use super::{SketchError, hash64};

pub const EPSILON: f64 = 0.001;
pub const DELTA: f64 = 0.01;

const MAGIC: &[u8; 4] = b"HDCM";
const VERSION: u8 = 1;
const MAX_CELLS: usize = 16 * 1024 * 1024;
const SEED_BASE: u64 = 0x0caf_e5ee_d5ca_1e00;
const SEED_STEP: u64 = 0x9e37_79b9_7f4a_7c15;
const MODE_DENSE: u8 = 0;
const MODE_SPARSE: u8 = 1;

/// ⌈e / ε⌉ columns.
pub fn default_width() -> usize {
    (std::f64::consts::E / EPSILON).ceil() as usize
}

/// ⌈ln(1 / δ)⌉ rows.
pub fn default_depth() -> usize {
    (1.0 / DELTA).ln().ceil() as usize
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountMin {
    width: usize,
    depth: usize,
    total: u64,
    cells: Vec<u32>,
}

impl Default for CountMin {
    fn default() -> Self {
        Self::new()
    }
}

impl CountMin {
    pub fn new() -> Self {
        Self::with_shape(default_width(), default_depth())
    }

    pub fn with_shape(width: usize, depth: usize) -> Self {
        let (width, depth) = (width.max(1), depth.max(1));
        Self {
            width,
            depth,
            total: 0,
            cells: vec![0; width * depth],
        }
    }

    fn cell(&self, row: usize, key: &[u8]) -> usize {
        let seed = SEED_BASE.wrapping_add((row as u64).wrapping_mul(SEED_STEP));
        row * self.width + (hash64(seed, key) % self.width as u64) as usize
    }

    pub fn add(&mut self, key: &[u8], count: u32) {
        for row in 0..self.depth {
            let index = self.cell(row, key);
            self.cells[index] = self.cells[index].saturating_add(count);
        }
        self.total = self.total.saturating_add(u64::from(count));
    }

    pub fn estimate(&self, key: &[u8]) -> u32 {
        (0..self.depth)
            .map(|row| self.cells[self.cell(row, key)])
            .min()
            .unwrap_or(0)
    }

    /// Everything added, N in the error bound.
    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    pub fn merge(&mut self, other: &Self) -> Result<(), SketchError> {
        if self.width != other.width || self.depth != other.depth {
            return Err(SketchError::Shape(format!(
                "{}x{} against {}x{}",
                self.width, self.depth, other.width, other.depth
            )));
        }
        for (cell, theirs) in self.cells.iter_mut().zip(&other.cells) {
            *cell = cell.saturating_add(*theirs);
        }
        self.total = self.total.saturating_add(other.total);
        Ok(())
    }

    pub fn encode(&self) -> Vec<u8> {
        let nonzero = self.cells.iter().filter(|cell| **cell != 0).count();
        let mut out = Vec::with_capacity(32 + nonzero.min(self.cells.len() / 2) * 6);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        out.extend_from_slice(&(self.width as u32).to_le_bytes());
        out.extend_from_slice(&(self.depth as u32).to_le_bytes());
        out.extend_from_slice(&self.total.to_le_bytes());
        if nonzero * 2 < self.cells.len() {
            out.push(MODE_SPARSE);
            put_varint(&mut out, nonzero as u64);
            let mut previous = 0usize;
            for (index, cell) in self
                .cells
                .iter()
                .enumerate()
                .filter(|(_, cell)| **cell != 0)
            {
                put_varint(&mut out, (index - previous) as u64);
                put_varint(&mut out, u64::from(*cell));
                previous = index;
            }
        } else {
            out.push(MODE_DENSE);
            for cell in &self.cells {
                out.extend_from_slice(&cell.to_le_bytes());
            }
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, SketchError> {
        let mut reader = Reader::new(bytes);
        reader.expect_header(MAGIC, "count-min", VERSION)?;
        let width = reader.u32()? as usize;
        let depth = reader.u32()? as usize;
        let total = reader.u64()?;
        if width == 0 || depth == 0 || width.saturating_mul(depth) > MAX_CELLS {
            return Err(SketchError::Malformed("a count-min shape out of range"));
        }
        let mut cells = vec![0u32; width * depth];
        match reader.u8()? {
            MODE_DENSE => {
                for cell in &mut cells {
                    *cell = reader.u32()?;
                }
            }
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
                    let value = u32::try_from(reader.varint()?)
                        .map_err(|_| SketchError::Malformed("a cell beyond u32"))?;
                    *cells
                        .get_mut(index)
                        .ok_or(SketchError::Malformed("a cell index out of range"))? = value;
                }
            }
            _ => return Err(SketchError::Malformed("an unknown count-min mode")),
        }
        Ok(Self {
            width,
            depth,
            total,
            cells,
        })
    }
}
