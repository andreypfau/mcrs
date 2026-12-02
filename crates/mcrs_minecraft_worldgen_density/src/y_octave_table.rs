use crate::cell_geometry::CellGeometry;
use crate::lane_emitter::LANES;
use crate::octave_kernel::Y_ROW_WORDS;
use core::num::NonZeroUsize;

const WRAP_HALF: f64 = 1.6777216E7;
const WRAP_PERIOD: f64 = 3.3554432E7;
const FUDGE_EPSILON: f32 = 1.0E-7;

#[derive(Clone, Copy)]
pub(crate) struct YOctave {
    pub(crate) noise: usize,
    pub(crate) frequency: f64,
    pub(crate) fudge: f64,
}

pub(crate) fn y_octave_table(
    octaves: &[YOctave],
    offsets: &[f64],
    geometry: CellGeometry,
    padded_rows: usize,
) -> Option<Vec<u32>> {
    let octave_words = NonZeroUsize::new(Y_ROW_WORDS.checked_mul(padded_rows)?)?;
    let mut table = vec![0u32; octaves.len().checked_mul(octave_words.get())?];
    let mut sections = vec![0i32; padded_rows];
    for (octave, words) in octaves
        .iter()
        .zip(table.chunks_exact_mut(octave_words.get()))
    {
        let offset = *offsets.get(octave.noise * 3 + 1)?;
        let (section_words, rest) = words.split_at_mut_checked(padded_rows)?;
        let (local_words, rest) = rest.split_at_mut_checked(padded_rows)?;
        let (fudged_words, rest) = rest.split_at_mut_checked(padded_rows)?;
        let (fade_words, kind_words) = rest.split_at_mut_checked(padded_rows)?;
        for (row, section_slot) in sections.iter_mut().enumerate() {
            let y = f64::from(geometry.row_y(i32::try_from(row).ok()?)) * octave.frequency;
            let shifted = wrap(y) + offset;
            let floor = shifted.floor();
            let section = (floor as i32) & 0xFF;
            let local = shifted - floor;
            let fudged = if octave.fudge == 0.0 {
                local
            } else {
                let limit = if y >= 0.0 && y < local { y } else { local };
                let steps = (limit / octave.fudge + f64::from(FUDGE_EPSILON)).floor() as i32;
                local - f64::from(steps) * octave.fudge
            };
            let local = local as f32;
            let inner = local.mul_add(6.0, -15.0);
            let inner = local.mul_add(inner, 10.0);
            let fade = local * local * local * inner;
            *section_slot = section;
            *section_words.get_mut(row)? = section.cast_unsigned();
            *local_words.get_mut(row)? = local.to_bits();
            *fudged_words.get_mut(row)? = (fudged as f32).to_bits();
            *fade_words.get_mut(row)? = fade.to_bits();
        }
        let (groups, _) = sections.as_chunks::<LANES>();
        for (kind, group) in kind_words.iter_mut().step_by(LANES).zip(groups) {
            *kind = group_kind(group);
        }
    }
    Some(table)
}

fn wrap(value: f64) -> f64 {
    if (-WRAP_HALF..WRAP_HALF).contains(&value) {
        value
    } else {
        value - (value / WRAP_PERIOD + 0.5).floor() * WRAP_PERIOD
    }
}

fn group_kind(sections: &[i32]) -> u32 {
    let [first, .., last] = sections else {
        return 0;
    };
    let next = (first + 1) & 0xFF;
    let uniform = sections.iter().all(|section| section == first);
    let two = !uniform
        && *last == next
        && sections
            .iter()
            .all(|section| section == first || *section == next);
    let run = sections
        .iter()
        .zip(0..)
        .all(|(&section, lane)| section == (first + lane) & 0xFF);
    if uniform {
        1
    } else if two {
        2
    } else if run {
        3
    } else {
        0
    }
}
