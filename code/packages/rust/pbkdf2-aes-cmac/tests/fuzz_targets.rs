//! Bounded, seeded, black-box fuzzing of the limits (no coverage
//! instrumentation). The algorithm itself is fuzzed against a reference inside
//! the crate, where tiny iteration counts are possible.

use coding_adventures_pbkdf2_aes_cmac::{
    derive, Pbkdf2Error, MAX_ITERATIONS, MAX_OUTPUT_LEN, MAX_PASSWORD_LEN, MAX_SALT_LEN,
    MIN_ITERATIONS, MIN_SALT_LEN,
};
use coding_adventures_test_bootstrap::prng::SplitMix64;

/// What the documented limits say, in the documented order.
fn expected(p: usize, s: usize, c: u32, n: usize) -> Option<Pbkdf2Error> {
    [
        (p == 0, Pbkdf2Error::EmptyPassword),
        (p > MAX_PASSWORD_LEN, Pbkdf2Error::PasswordTooLong),
        (s < MIN_SALT_LEN, Pbkdf2Error::SaltTooShort),
        (s > MAX_SALT_LEN, Pbkdf2Error::SaltTooLong),
        (c < MIN_ITERATIONS, Pbkdf2Error::TooFewIterations),
        (c > MAX_ITERATIONS, Pbkdf2Error::TooManyIterations),
        (n == 0, Pbkdf2Error::EmptyOutput),
        (n > MAX_OUTPUT_LEN, Pbkdf2Error::OutputTooLong),
    ]
    .into_iter()
    .find_map(|(wrong, error)| wrong.then_some(error))
}

/// A value at, next to, or far from one of the edges.
fn near(r: &mut SplitMix64, edges: &[u64]) -> u64 {
    let edge = edges[(r.next_u64() % edges.len() as u64) as usize];
    match r.next_u64() % 4 {
        0 => edge,
        1 => edge.saturating_sub(1),
        2 => edge + 1,
        _ => r.next_u64() % (2 * edge + 2),
    }
}

#[test]
fn parameters_are_accepted_exactly_within_the_limits() {
    let mut r = SplitMix64::new(0x800_132);
    let (mut refused, mut derived, mut cases) = (0u32, 0u32, 0u32);
    while refused < 10_000 {
        cases += 1;
        assert!(cases < 100_000, "the generator stopped refusing");
        let p = near(&mut r, &[0, 16, MAX_PASSWORD_LEN as u64]) as usize;
        let s = near(&mut r, &[MIN_SALT_LEN as u64, MAX_SALT_LEN as u64]) as usize;
        let c = near(
            &mut r,
            &[u64::from(MIN_ITERATIONS), u64::from(MAX_ITERATIONS)],
        ) as u32;
        let n = near(&mut r, &[0, MAX_OUTPUT_LEN as u64]) as usize;
        let password = vec![0x5a; p];
        let salt = vec![0xa5; s];
        let mut out = vec![0u8; n];
        match expected(p, s, c, n) {
            Some(error) => {
                assert_eq!(derive(&password, &salt, c, &mut out), Err(error));
                assert!(out.iter().all(|&b| b == 0), "written on refusal");
                refused += 1;
            }
            // Accepted calls are slow by design: run a few cheap ones.
            None if c <= MIN_ITERATIONS + 1 && n <= 16 && derived < 50 => {
                assert_eq!(derive(&password, &salt, c, &mut out), Ok(()));
                derived += 1;
            }
            None => {}
        }
    }
    assert!(derived > 0, "nothing was accepted");
}
