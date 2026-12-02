use crate::{entries_per_long, packed_len};
use core::num::NonZeroU32;
use mcrs_voxel::SectionPos;

#[derive(Debug, Clone)]
pub struct ColumnHeights {
    longs: Vec<u64>,
    bits: u32,
    per_long: NonZeroU32,
    height: u32,
    min_y: i32,
}

impl ColumnHeights {
    pub fn new(height: u32, min_y: i32) -> Self {
        let bits = (u32::BITS - height.leading_zeros()).max(1);
        Self {
            longs: vec![0; packed_len(bits, SectionPos::AREA)],
            bits,
            per_long: NonZeroU32::new(entries_per_long(bits) as u32).unwrap_or(NonZeroU32::MIN),
            height,
            min_y,
        }
    }

    pub fn from_raw(height: u32, min_y: i32, longs: &[i64]) -> Option<Self> {
        let mut heights = Self::new(height, min_y);
        if longs.len() != heights.longs.len() {
            return None;
        }
        heights.longs = longs.iter().map(|&long| long as u64).collect();
        Some(heights)
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn max_y(&self) -> i32 {
        self.min_y + self.height as i32
    }

    #[inline]
    fn index(x: usize, z: usize) -> usize {
        debug_assert!(
            x < SectionPos::SIZE && z < SectionPos::SIZE,
            "ColumnHeights index ({x}, {z}) out of range"
        );
        (z & SectionPos::MASK) * SectionPos::SIZE + (x & SectionPos::MASK)
    }

    #[inline]
    fn slot(&self, x: usize, z: usize) -> (usize, u32, u64) {
        let index = Self::index(x, z) as u32;
        let word = index / self.per_long;
        let shift = (index - word * self.per_long.get()) * self.bits;
        (word as usize, shift, (1u64 << self.bits) - 1)
    }

    pub fn get(&self, x: usize, z: usize) -> i32 {
        let (word, shift, mask) = self.slot(x, z);
        self.longs.get(word).map_or(self.min_y, |&long| {
            ((long >> shift) & mask) as i32 + self.min_y
        })
    }

    pub fn set(&mut self, x: usize, z: usize, y: i32) {
        debug_assert!(
            y >= self.min_y && y <= self.max_y(),
            "ColumnHeights::set y={y} outside [{min}, {max}]",
            min = self.min_y,
            max = self.max_y(),
        );
        let rel = (y - self.min_y).clamp(0, self.height as i32);
        let (word, shift, mask) = self.slot(x, z);
        if let Some(long) = self.longs.get_mut(word) {
            *long = (*long & !(mask << shift)) | ((rel as u64) << shift);
        }
    }

    pub fn raw_longs(&self) -> &[u64] {
        &self.longs
    }

    pub fn bits(&self) -> u32 {
        self.bits
    }
}
