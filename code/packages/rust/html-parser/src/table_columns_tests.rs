//! The ranges must answer exactly what one entry per column would.

use super::ColumnOccupancy;

/// The plain model: for each column, the first row that finds it free.
#[derive(Default)]
struct PerColumn(Vec<usize>);

impl PerColumn {
    fn first_free(&self, mut column: usize, row: usize) -> usize {
        while self.0.get(column).is_some_and(|&until| until > row) {
            column += 1;
        }
        column
    }

    fn occupy(&mut self, start: usize, end: usize, until: usize) {
        self.0.resize(self.0.len().max(end), 0);
        for slot in &mut self.0[start..end] {
            *slot = (*slot).max(until);
        }
    }
}

/// Rows of cells with arbitrary spans, from a fixed sequence, so that cells
/// overlap, touch, outlast one another and expire in every order.
#[test]
fn ranges_agree_with_one_entry_per_column() {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut pick = move |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    for _ in 0..400 {
        let mut ranges = ColumnOccupancy::default();
        let mut columns = PerColumn::default();
        for row in 0..40 {
            ranges.advance_to(row);
            let (mut here, mut there) = (0, 0);
            for _ in 0..pick(8) {
                // Sometimes step past free columns, as a cell that takes no
                // rows below it does.
                let skip = pick(4);
                here = ranges.first_free(here + skip);
                there = columns.first_free(there + skip, row);
                assert_eq!(here, there, "row {row}");
                let width = 1 + pick(9);
                let height = 1 + pick(6);
                if height > 1 {
                    ranges.occupy(here, here + width, row + height);
                    columns.occupy(there, there + width, row + height);
                }
                here += width;
                there += width;
            }
            for column in 0..80 {
                assert_eq!(
                    ranges.first_free(column),
                    columns.first_free(column, row),
                    "row {row}, column {column}"
                );
            }
        }
    }
}

#[test]
fn an_empty_range_at_the_last_column_takes_nothing() {
    let mut ranges = ColumnOccupancy::default();
    ranges.occupy(usize::MAX, usize::MAX, 2);
    ranges.advance_to(3);
    assert_eq!(ranges.first_free(0), 0);
}
