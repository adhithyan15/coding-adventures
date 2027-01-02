use matrix_runtime::{plan_top1, Top1RoutingError};

fn check_against_oracle(scores: &[f32], rows: usize, experts: usize) {
    let roster = plan_top1(scores, rows, experts).unwrap();
    let expected: Vec<_> = scores
        .chunks_exact(experts)
        .map(|row| {
            let highest = row.iter().copied().max_by(f32::total_cmp).unwrap();
            row.iter().position(|&score| score == highest).unwrap()
        })
        .collect();
    assert_eq!(roster.row_to_expert(), expected);
    let expected_groups: Vec<_> = (0..experts)
        .filter_map(|expert| {
            let indices: Vec<_> = expected
                .iter()
                .enumerate()
                .filter_map(|(row, &winner)| (winner == expert).then_some(row))
                .collect();
            (!indices.is_empty()).then_some((expert, indices))
        })
        .collect();
    assert_eq!(
        roster
            .groups()
            .iter()
            .map(|group| (group.expert_id(), group.rows().to_vec()))
            .collect::<Vec<_>>(),
        expected_groups
    );
}

#[test]
fn groups_interleaved_rows_in_canonical_order() {
    // Experts 0 and 3 never win. The row stream reaches expert 2 before 1.
    let scores = [
        -1.0, 0.0, 1.0, -1.0, -1.0, 1.0, 0.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 0.0, 1.0, -1.0,
    ];
    let roster = plan_top1(&scores, 4, 4).unwrap();
    assert_eq!(roster.row_to_expert(), &[2, 1, 1, 2]);
    assert_eq!(roster.groups().len(), 2);
    assert_eq!(roster.groups()[0].expert_id(), 1);
    assert_eq!(roster.groups()[0].rows(), &[1, 2]);
    assert_eq!(roster.groups()[1].expert_id(), 2);
    assert_eq!(roster.groups()[1].rows(), &[0, 3]);
}

#[test]
fn rejects_invalid_shapes_before_reading_scores() {
    let cases = [
        (0, 0, &[][..], Top1RoutingError::ZeroExperts),
        (
            usize::MAX,
            2,
            &[f32::NAN][..],
            Top1RoutingError::ScoreCountOverflow {
                rows: usize::MAX,
                experts: 2,
            },
        ),
        (
            1,
            2,
            &[f32::NAN][..],
            Top1RoutingError::ScoreCountMismatch {
                expected: 2,
                actual: 1,
            },
        ),
        (
            1,
            1,
            &[f32::NAN, 1.0][..],
            Top1RoutingError::ScoreCountMismatch {
                expected: 1,
                actual: 2,
            },
        ),
        (
            0,
            usize::MAX,
            &[f32::NAN][..],
            Top1RoutingError::ScoreCountMismatch {
                expected: 0,
                actual: 1,
            },
        ),
    ];
    for (rows, experts, scores, error) in cases {
        let rejected = plan_top1(scores, rows, experts).unwrap_err();
        assert_eq!(rejected, error);
        assert!(!rejected.to_string().is_empty());
    }
}

#[test]
fn empty_batch_does_not_materialize_experts() {
    let roster = plan_top1(&[], 0, usize::MAX).unwrap();
    assert!(roster.row_to_expert().is_empty());
    assert!(roster.groups().is_empty());
}

#[test]
fn rejects_first_nonfinite_even_when_it_cannot_win() {
    let invalid = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    for score in invalid {
        let scores = [2.0, 1.0, 1.0, 9.0, score, f32::NAN];
        let error = plan_top1(&scores, 2, 3).unwrap_err();
        assert_eq!(
            error,
            Top1RoutingError::NonFiniteScore { row: 1, expert: 1 }
        );
        assert_eq!(error.to_string(), "nonfinite score at row 1, expert 1");
    }
}

#[test]
fn handles_numerical_ties_and_finite_extremes() {
    let small = f32::from_bits(1);
    let scores = [
        -0.0,
        0.0,
        -small,
        0.0,
        -0.0,
        small,
        f32::MIN,
        f32::MAX,
        f32::MAX,
    ];
    let roster = plan_top1(&scores, 3, 3).unwrap();
    assert_eq!(roster.row_to_expert(), &[0, 2, 1]);
}

#[test]
fn matches_oracle_on_exhaustive_small_score_grids() {
    let alphabet = [-1.0, -0.0, 0.0, 1.0];
    for experts in 1..=3 {
        for rows in 1..=3 {
            let size = rows * experts;
            if size > 6 {
                continue;
            }
            for mut code in 0..4_usize.pow(size as u32) {
                let scores: Vec<_> = (0..size)
                    .map(|_| {
                        let score = alphabet[code % alphabet.len()];
                        code /= alphabet.len();
                        score
                    })
                    .collect();
                check_against_oracle(&scores, rows, experts);
            }
        }
    }
}

#[test]
fn matches_oracle_on_seeded_larger_shapes() {
    let mut seed = 42_u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        seed >> 32
    };
    for _ in 0..64 {
        let rows = 1 + next() as usize % 61;
        let experts = 1 + next() as usize % 263;
        let scores: Vec<_> = (0..rows * experts)
            .map(|_| (next() as i32 % 31) as f32)
            .collect();
        check_against_oracle(&scores, rows, experts);

        // With exact small integers, a row-wide shift preserves all choices.
        let shifted: Vec<_> = scores
            .chunks_exact(experts)
            .enumerate()
            .flat_map(|(row, scores)| scores.iter().map(move |score| score + row as f32))
            .collect();
        assert_eq!(
            plan_top1(&scores, rows, experts).unwrap(),
            plan_top1(&shifted, rows, experts).unwrap()
        );
    }
}

#[test]
fn returns_only_active_groups_with_many_experts() {
    let mut scores = vec![-1.0; 65_536];
    scores[60_000] = 0.0;
    let roster = plan_top1(&scores, 1, scores.len()).unwrap();
    assert_eq!(roster.row_to_expert(), &[60_000]);
    assert_eq!(roster.groups().len(), 1);
    assert_eq!(roster.groups()[0].expert_id(), 60_000);
    assert_eq!(roster.groups()[0].rows(), &[0]);
}

#[test]
fn matches_oracle_or_reports_first_nonfinite_on_seeded_float_bits() {
    let mut bits = 0x9e37_79b9_u32;
    let mut next = || {
        // A fixed test corpus of F32 bit patterns, including nonfinite values.
        bits ^= bits << 13;
        bits ^= bits >> 17;
        bits ^= bits << 5;
        bits
    };
    for _ in 0..4_096 {
        let rows = 1 + next() as usize % 12;
        let experts = 1 + next() as usize % 11;
        let scores: Vec<_> = (0..rows * experts)
            .map(|_| f32::from_bits(next()))
            .collect();
        if let Some(index) = scores.iter().position(|score| !score.is_finite()) {
            assert_eq!(
                plan_top1(&scores, rows, experts),
                Err(Top1RoutingError::NonFiniteScore {
                    row: index / experts,
                    expert: index % experts,
                })
            );
        } else {
            check_against_oracle(&scores, rows, experts);
        }
    }
}
