//! Public contract tests use an independent wide-integer draw oracle.

use neural_framework::{write_dropout_mask, MaskError};

const DOMAIN: u64 = 1 << 32;

fn oracle(seed: u64, cursor: u64, drop_threshold: u64) -> u8 {
    const MODULUS: u128 = 1 << 64;
    let index = u128::from(cursor) + 1;
    let state = (u128::from(seed) + index * 0x9e37_79b9_7f4a_7c15) % MODULUS;
    let first = ((state ^ (state >> 30)) * 0xbf58_476d_1ce4_e5b9) % MODULUS;
    let second = ((first ^ (first >> 27)) * 0x94d0_49bb_1331_11eb) % MODULUS;
    let result = second ^ (second >> 31);
    u8::from(result / u128::from(DOMAIN) >= u128::from(drop_threshold))
}

fn next_case(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[test]
fn known_answers_and_exact_threshold_tie() {
    let mut mask = [255; 16];
    assert_eq!(write_dropout_mask(0, 0, DOMAIN / 2, &mut mask), Ok(16));
    assert_eq!(mask, [1, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0, 1, 1, 1, 1, 1]);

    let high_word = 0xe220_a839;
    assert_eq!(write_dropout_mask(0, 0, high_word, &mut mask[..1]), Ok(1),);
    assert_eq!(mask[0], 1);
    assert_eq!(
        write_dropout_mask(0, 0, high_word + 1, &mut mask[..1]),
        Ok(1),
    );
    assert_eq!(mask[0], 0);
}

#[test]
fn threshold_endpoints_and_final_representable_cursor() {
    let mut mask = [255; 3];
    assert_eq!(
        write_dropout_mask(7, u64::MAX - 3, 0, &mut mask),
        Ok(u64::MAX),
    );
    assert_eq!(mask, [1; 3]);
    assert_eq!(
        write_dropout_mask(7, u64::MAX - 3, DOMAIN, &mut mask),
        Ok(u64::MAX),
    );
    assert_eq!(mask, [0; 3]);
    assert_eq!(
        write_dropout_mask(7, u64::MAX, DOMAIN, &mut []),
        Ok(u64::MAX),
    );
    assert_eq!(write_dropout_mask(7, 42, 0, &mut []), Ok(42));
}

#[test]
fn refusal_does_not_modify_the_slice() {
    let mut mask = [0xa5, 0xff, 0x31, 0x45];
    let initial = mask;
    assert_eq!(
        write_dropout_mask(9, u64::MAX - 2, DOMAIN / 2, &mut mask[1..]),
        Err(MaskError::CursorOverflow),
    );
    assert_eq!(mask, initial);
    assert_eq!(
        write_dropout_mask(9, 0, DOMAIN + 1, &mut mask),
        Err(MaskError::InvalidThreshold),
    );
    assert_eq!(mask, initial);
    assert_eq!(
        write_dropout_mask(9, u64::MAX, DOMAIN + 1, &mut mask),
        Err(MaskError::InvalidThreshold),
    );
    assert_eq!(mask, initial);
    assert_eq!(
        write_dropout_mask(9, u64::MAX, DOMAIN + 1, &mut []),
        Err(MaskError::InvalidThreshold),
    );
    assert_ne!(
        MaskError::InvalidThreshold.to_string(),
        MaskError::CursorOverflow.to_string(),
    );
}

#[test]
fn generated_intervals_match_absolute_draws_and_adjacent_partitions() {
    let mut generator = 0x23a4_7d09_61c0_e527;
    for case in 0..512 {
        let seed = next_case(&mut generator);
        let draw_count = (next_case(&mut generator) % 129) as usize;
        let limit = u64::MAX - draw_count as u64;
        let first = match case % 4 {
            0 => limit,
            1 => next_case(&mut generator).min(limit),
            2 => 0,
            _ => 3_870_720 + u64::from(case as u32),
        };
        let threshold = next_case(&mut generator) % (DOMAIN + 1);
        let cut = (next_case(&mut generator) % (draw_count + 1) as u64) as usize;
        let expected: Vec<_> = (0..draw_count)
            .map(|index| oracle(seed, first + index as u64, threshold))
            .collect();

        let mut guarded = vec![0xe7; draw_count + 2];
        let next = write_dropout_mask(seed, first, threshold, &mut guarded[1..=draw_count])
            .expect("bounded absolute interval");
        assert_eq!(next, first + draw_count as u64, "case {case}");
        assert_eq!(&guarded[1..=draw_count], expected, "case {case}");
        assert_eq!((guarded[0], guarded[draw_count + 1]), (0xe7, 0xe7));

        let mut partitioned = vec![0xff; draw_count];
        let (before, after) = partitioned.split_at_mut(cut);
        let boundary =
            write_dropout_mask(seed, first, threshold, before).expect("first sub-interval");
        assert_eq!(boundary, first + cut as u64);
        assert_eq!(
            write_dropout_mask(seed, boundary, threshold, after),
            Ok(next)
        );
        assert_eq!(partitioned, expected, "partitioned case {case}");
    }
}
