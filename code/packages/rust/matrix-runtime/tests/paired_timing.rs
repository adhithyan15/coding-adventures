use matrix_runtime::paired_timing::{
    summarize_paired_timing, PairedSavings, PairedTimingError, TimingPair,
};

fn pair(baseline_ns: u64, alternative_ns: u64) -> TimingPair {
    TimingPair {
        baseline_ns,
        alternative_ns,
    }
}

#[test]
fn preserves_pairing_even_when_both_arm_medians_stay_the_same() {
    let blocks = [
        pair(1, 90),
        pair(2, 1),
        pair(91, 90),
        pair(100, 99),
        pair(100, 200),
    ];
    let permuted_arm = [
        pair(1, 90),
        pair(2, 200),
        pair(91, 99),
        pair(100, 90),
        pair(100, 1),
    ];
    assert_eq!(
        summarize_paired_timing(&blocks).unwrap(),
        PairedSavings {
            block_count: 5,
            lower_quartile_ns: -89,
            median_ns: 1,
            upper_quartile_ns: 1,
        }
    );
    assert_eq!(
        summarize_paired_timing(&permuted_arm).unwrap().median_ns,
        -8
    );
}

#[test]
fn nearest_rank_selects_measured_values_including_even_lower_median() {
    let blocks = [
        pair(4, 2),
        pair(1, u64::MAX),
        pair(9, 6),
        pair(u64::MAX, 1),
        pair(1, 1),
        pair(3, 4),
        pair(7, 1),
        pair(3, 5),
    ];
    // Sorted savings are [-(MAX - 1), -2, -1, 0, 2, 3, 6, MAX - 1].
    let summary = summarize_paired_timing(&blocks).unwrap();
    assert_eq!(
        summary,
        PairedSavings {
            block_count: 8,
            lower_quartile_ns: -2,
            median_ns: 0,
            upper_quartile_ns: 3,
        }
    );

    // Each extreme also appears at a reported rank without overflow.
    let extremes = [blocks[1], blocks[1], blocks[4], blocks[3], blocks[3]];
    let summary = summarize_paired_timing(&extremes).unwrap();
    assert_eq!(summary.lower_quartile_ns, 1 - i128::from(u64::MAX));
    assert_eq!(summary.upper_quartile_ns, i128::from(u64::MAX) - 1);
}

#[test]
fn rejects_out_of_range_counts_before_zero_samples_and_checks_both_arms() {
    for count in [0, 4, 1025] {
        assert_eq!(
            summarize_paired_timing(&vec![pair(0, 0); count]),
            Err(PairedTimingError::BlockCount { count })
        );
    }
    let mut valid = vec![pair(2, 1); 1024];
    assert_eq!(summarize_paired_timing(&valid).unwrap().block_count, 1024);
    valid[13] = pair(0, 1);
    valid[27] = pair(1, 0);
    assert_eq!(
        summarize_paired_timing(&valid),
        Err(PairedTimingError::ZeroDuration { index: 13 })
    );
    valid[13] = pair(2, 1);
    assert_eq!(
        summarize_paired_timing(&valid),
        Err(PairedTimingError::ZeroDuration { index: 27 })
    );
}

#[test]
fn paired_ranks_match_independent_counts_on_generated_inputs() {
    let mut state = 0xFC90_8AB6_0357_0425_u64;
    let mut random = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        state
    };

    for trial in 0..4096 {
        let count = 5 + (random() % 76) as usize;
        let mut blocks: Vec<_> = (0..count)
            .map(|_| {
                if trial % 2 == 0 {
                    pair((random() >> 32) % 9 + 1, (random() >> 32) % 9 + 1)
                } else {
                    pair(random().max(1), random().max(1))
                }
            })
            .collect();
        let summary = summarize_paired_timing(&blocks).unwrap();

        // An empirical quantile is the first value whose inclusive count reaches
        // its target fraction. Check the rank directly without sorting or using
        // the implementation's division and indexing.
        for (point, numerator) in [
            (summary.lower_quartile_ns, 1),
            (summary.median_ns, 2),
            (summary.upper_quartile_ns, 3),
        ] {
            let savings = blocks
                .iter()
                .map(|block| i128::from(block.baseline_ns) - i128::from(block.alternative_ns));
            let strictly_below = savings.clone().filter(|&value| value < point).count();
            let at_or_below = savings.filter(|&value| value <= point).count();
            assert!(strictly_below * 4 < numerator * count);
            assert!(at_or_below * 4 >= numerator * count);
        }
        blocks.reverse();
        assert_eq!(summarize_paired_timing(&blocks).unwrap(), summary);
    }
}

#[test]
fn reports_actionable_validation_errors() {
    let count_error = summarize_paired_timing(&[]).unwrap_err();
    assert_eq!(count_error.to_string(), "expected 5 to 1024 blocks, got 0");

    let blocks = [pair(3, 2), pair(2, 1), pair(6, 5), pair(4, 0), pair(1, 1)];
    let duration_error = summarize_paired_timing(&blocks).unwrap_err();
    assert_eq!(duration_error.to_string(), "unresolved duration in block 3");
}
