//! Sweeps over well-formed and one-byte-edited jobs. The numbered properties
//! and their mutants are unit tests (`src/properties.rs`), where a defect can
//! be switched on.

mod common;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::verdict::Verdict;
use common::*;

fn options(n: usize) -> PbtOptions {
    PbtOptions {
        num_tests: n,
        max_retries: 10,
        max_shrink_steps: 0,
        is_ci: false,
    }
}

#[test]
fn well_formed_jobs_pass_in_any_chunking() {
    let verdict = check_property(
        11,
        &options(30),
        |rng| {
            Ok((
                1 + (rng.next_u64() % 3) as u32,
                150 + (rng.next_u64() % 40) as u32,
                1 + (rng.next_u64() % 700) as usize,
            ))
        },
        |&(pages, lines, chunk)| {
            let expect = brother_ql_lang::Expectations { pages, ..HARDWARE };
            validate(expect, &job(pages, lines), chunk)
                .is_ok_and(|s| s.pages == pages && s.raster_lines == u64::from(pages * lines))
        },
        |case, _| (case, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

/// Every one-byte change to the header and footer is refused, except in the
/// fields that are free to vary. This pins down which those are.
#[test]
fn single_byte_edits_of_the_job_frame() {
    let good = job(1, 150);
    let free = [
        AT_INFO + 3,     // valid flags
        AT_EXPANDED + 3, // cut at end, two colour, 600 dpi
        AT_VARIOUS + 3,  // auto cut
        AT_EVERY + 3,    // cut every n
        AT_MARGIN + 3,   // margin low byte
        AT_MARGIN + 4,   // margin high byte
        AT_INFO + 4,     // 0x4A is also continuous
    ];
    let frame = (0..AT_LINES).chain([good.len() - 1]);
    for at in frame {
        for v in 0..=255u8 {
            if v == good[at] {
                continue;
            }
            let mut bytes = good.clone();
            bytes[at] = v;
            let accepted = validate(HARDWARE, &bytes, usize::MAX).is_ok();
            assert!(
                !accepted || free.contains(&at),
                "byte {at} = {v:#x} accepted"
            );
        }
    }
}
