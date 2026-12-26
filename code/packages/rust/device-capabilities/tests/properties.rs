//! DC-P1 to DC-P9 of PRN33.
//!
//! Each property takes the function it judges. It must pass with the crate's
//! own and fail with a stand-in mutant: a test-local copy carrying the one bug
//! the property is there to catch. Production code has no switch for this.

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use device_capabilities::*;

const SEED: u64 = 0x9E33_0001;

type Grader = fn(&Camera) -> Option<Grade>;
type Chooser = fn(&[Camera]) -> Option<(usize, Grade)>;

fn check<T, P>(gen: fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    // `is_ci: true`: a failure reports a digest, never the generated input.
    let options = PbtOptions {
        num_tests: 4000,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

// ---- generators: mostly boundaries, some arbitrary bits ----

fn pick<T: Copy>(rng: &mut SplitMix64, from: &[T]) -> T {
    from[rng.bounded(from.len() as u64) as usize]
}

fn camera(rng: &mut SplitMix64) -> Camera {
    let diopters = if rng.bounded(8) == 0 {
        Some(f32::from_bits(rng.next_u64() as u32))
    } else {
        pick(
            rng,
            &[
                None,
                Some(f32::NAN),
                Some(f32::NEG_INFINITY),
                Some(-1.0),
                Some(-0.0),
                Some(0.0),
                Some(4.999),
                Some(5.0),
                Some(10.0),
                Some(1000.0),
                Some(1000.5),
                Some(f32::INFINITY),
            ],
        )
    };
    let resolution = if rng.bounded(8) == 0 {
        Some((rng.next_u64() as u32, rng.next_u64() as u32))
    } else {
        pick(
            rng,
            &[
                None,
                Some((0, 480)),
                Some((640, 0)),
                Some((640, 480)),
                Some((1920, 1080)),
                // 2^32 pixels: wraps to nothing in 32-bit arithmetic.
                Some((65_536, 65_536)),
                Some((u32::MAX, u32::MAX)),
            ],
        )
    };
    Camera {
        facing: pick(
            rng,
            &[
                Facing::Rear,
                Facing::External,
                Facing::Front,
                Facing::Unknown,
            ],
        ),
        has_autofocus: pick(rng, &[None, Some(false), Some(true)]),
        min_focus_diopters: diopters,
        analysis_resolution: resolution,
        torch: rng.bounded(2) == 0,
    }
}

/// Short lists, often with the same camera reported twice.
fn cameras(rng: &mut SplitMix64) -> Vec<Camera> {
    let mut list: Vec<Camera> = (0..rng.bounded(6)).map(|_| camera(rng)).collect();
    if !list.is_empty() && rng.bounded(3) == 0 {
        let again = pick(rng, &list);
        list.push(again);
    }
    list
}

// ---- the oracle: PRN33's tables, written again ----

fn nonsense(c: &Camera) -> bool {
    let bad_distance = c
        .min_focus_diopters
        .is_some_and(|d| d.is_nan() || d < 0.0 || d > 1000.0);
    let no_pixels = c.analysis_resolution.is_some_and(|(w, h)| w == 0 || h == 0);
    bad_distance || no_pixels
}

fn oracle_grade(c: &Camera) -> Option<Grade> {
    if nonsense(c) {
        None
    } else if c.has_autofocus == Some(false) || c.min_focus_diopters.is_some_and(|d| d < 5.0) {
        Some(Grade::Fixed)
    } else if c.has_autofocus.is_none() || c.min_focus_diopters.is_none() {
        Some(Grade::Unknown)
    } else {
        Some(Grade::Sharp)
    }
}

/// Smaller is better: grade, facing, more pixels, torch.
fn key(c: &Camera) -> Option<(Grade, Facing, std::cmp::Reverse<u128>, bool)> {
    let pixels = c
        .analysis_resolution
        .map_or(0, |(w, h)| u128::from(w) * u128::from(h));
    Some((
        oracle_grade(c)?,
        c.facing,
        std::cmp::Reverse(pixels),
        !c.torch,
    ))
}

/// The key of whatever `choose` picked, if it picked a usable camera.
fn chosen_key(
    choose: Chooser,
    list: &[Camera],
) -> Option<(Grade, Facing, std::cmp::Reverse<u128>, bool)> {
    choose(list).and_then(|(at, _)| list.get(at)).and_then(key)
}

// ---- DC-P1: nonsense is never counted ----

fn p1(grader: Grader) -> Verdict {
    check(camera, move |c| grader(c).is_none() == nonsense(c))
}

#[test]
fn dc_p1_nonsense_is_never_counted() {
    assert_eq!(p1(grade), Verdict::Pass);
    // Mutant: a nonsense distance is read as "not told".
    assert_ne!(
        p1(|c| grade(&Camera {
            min_focus_diopters: c.min_focus_diopters.filter(|d| (0.0..=1000.0).contains(d)),
            ..*c
        })),
        Verdict::Pass
    );
}

// ---- DC-P2: a doubt is never sharp ----

fn p2(grader: Grader) -> Verdict {
    check(camera, move |c| {
        let proven = !nonsense(c)
            && c.has_autofocus == Some(true)
            && c.min_focus_diopters.is_some_and(|d| d >= 5.0);
        (grader(c) == Some(Grade::Sharp)) == proven
    })
}

#[test]
fn dc_p2_a_doubt_is_never_sharp() {
    assert_eq!(p2(grade), Verdict::Pass);
    // Mutant: an autofocus nobody reported is assumed to be there.
    assert_ne!(
        p2(|c| grade(&Camera {
            has_autofocus: c.has_autofocus.or(Some(true)),
            ..*c
        })),
        Verdict::Pass
    );
}

// ---- DC-P3: contradictions read cautiously ----

fn p3(grader: Grader) -> Verdict {
    check(camera, move |c| grader(c) == oracle_grade(c))
}

#[test]
fn dc_p3_contradictions_take_the_cautious_reading() {
    assert_eq!(p3(grade), Verdict::Pass);
    // Mutant: "has autofocus" outweighs a distance that says otherwise.
    assert_ne!(
        p3(|c| match grade(c) {
            Some(Grade::Fixed) if c.has_autofocus == Some(true) => Some(Grade::Sharp),
            other => other,
        }),
        Verdict::Pass
    );
}

// ---- DC-P4: the answer names a camera in the caller's list ----

fn p4(choose: Chooser) -> Verdict {
    check(cameras, move |list| match choose(list) {
        None => list.iter().all(nonsense),
        Some((at, g)) => list.get(at).and_then(oracle_grade) == Some(g),
    })
}

#[test]
fn dc_p4_the_place_is_in_the_callers_list() {
    assert_eq!(p4(best_camera), Verdict::Pass);
    // Mutant: the place is counted after nonsense cameras are dropped.
    assert_ne!(
        p4(|list| {
            let usable: Vec<Camera> = list
                .iter()
                .copied()
                .filter(|c| grade(c).is_some())
                .collect();
            best_camera(&usable)
        }),
        Verdict::Pass
    );
}

// ---- DC-P5: nothing in the list beats the answer ----

fn p5(choose: Chooser) -> Verdict {
    check(cameras, move |list| {
        chosen_key(choose, list) == list.iter().filter_map(key).min()
    })
}

#[test]
fn dc_p5_nothing_beats_the_answer() {
    assert_eq!(p5(best_camera), Verdict::Pass);
    // Mutant: facing is weighed before grade.
    assert_ne!(
        p5(|list| (0..list.len())
            .filter_map(|at| grade(&list[at]).map(|g| (at, g)))
            .min_by_key(|&(at, g)| (list[at].facing, g))),
        Verdict::Pass
    );
    // Mutant: pixels are counted in 32 bits.
    assert_ne!(
        p5(|list| (0..list.len())
            .filter_map(|at| grade(&list[at]).map(|g| (at, g)))
            .min_by_key(|&(at, g)| {
                let c = list[at];
                let pixels = c.analysis_resolution.map_or(0, |(w, h)| w.wrapping_mul(h));
                (g, c.facing, u32::MAX - pixels, !c.torch)
            })),
        Verdict::Pass
    );
}

// ---- DC-P6: of equals, the first ----

fn p6(choose: Chooser) -> Verdict {
    check(cameras, move |list| {
        let best = list.iter().filter_map(key).min();
        let first = list.iter().position(|c| best.is_some() && key(c) == best);
        choose(list).map(|(at, _)| at) == first
    })
}

#[test]
fn dc_p6_of_equals_the_first_wins() {
    assert_eq!(p6(best_camera), Verdict::Pass);
    // Mutant: the last of equals.
    assert_ne!(
        p6(|list| {
            let back: Vec<Camera> = list.iter().rev().copied().collect();
            best_camera(&back).map(|(at, g)| (list.len() - 1 - at, g))
        }),
        Verdict::Pass
    );
}

// ---- DC-P7: the order a host lists cameras in does not change the choice ----

fn p7(choose: Chooser) -> Verdict {
    check(cameras, move |list| {
        let mut turned = list.clone();
        turned.reverse();
        let back = chosen_key(choose, &turned);
        let half = turned.len() / 2;
        turned.rotate_left(half);
        chosen_key(choose, list) == back && back == chosen_key(choose, &turned)
    })
}

#[test]
fn dc_p7_list_order_does_not_change_the_choice() {
    assert_eq!(p7(best_camera), Verdict::Pass);
    // Mutant: the first usable camera.
    assert_ne!(
        p7(|list| (0..list.len()).find_map(|at| grade(&list[at]).map(|g| (at, g)))),
        Verdict::Pass
    );
}

// ---- DC-P8: a broken camera changes nothing ----

fn p8(choose: Chooser) -> Verdict {
    check(cameras, move |list| {
        let sound: Vec<Camera> = list.iter().copied().filter(|c| !nonsense(c)).collect();
        chosen_key(choose, list) == chosen_key(choose, &sound)
            && choose(list).is_some() == choose(&sound).is_some()
    })
}

#[test]
fn dc_p8_a_broken_camera_changes_nothing() {
    assert_eq!(p8(best_camera), Verdict::Pass);
    // Mutant: a broken camera still counts, as a poor one.
    assert_ne!(
        p8(|list| (0..list.len())
            .map(|at| (at, grade(&list[at]).unwrap_or(Grade::Fixed)))
            .min_by_key(|&(at, g)| (g, list[at].facing))),
        Verdict::Pass
    );
}

// ---- DC-P9: the default device claims nothing ----

fn claims_nothing(facts: &DeviceFacts) -> bool {
    facts.cameras.is_none()
        && facts.usb_host == Presence::Unknown
        && facts.bluetooth_le == Presence::Unknown
        && facts.platform_authenticator == Presence::Unknown
        && facts.network_reachable == Presence::Unknown
        && facts.form_factor == FormFactor::Unknown
}

#[test]
fn dc_p9_the_default_device_claims_nothing() {
    assert!(claims_nothing(&DeviceFacts::default()));
    // Mutants: one default per field that claims something, "no" included.
    let nothing = DeviceFacts::default;
    for claiming in [
        DeviceFacts {
            cameras: Some(vec![]),
            ..nothing()
        },
        DeviceFacts {
            usb_host: Presence::Present,
            ..nothing()
        },
        DeviceFacts {
            bluetooth_le: Presence::Absent,
            ..nothing()
        },
        DeviceFacts {
            platform_authenticator: Presence::Absent,
            ..nothing()
        },
        DeviceFacts {
            network_reachable: Presence::Absent,
            ..nothing()
        },
        DeviceFacts {
            form_factor: FormFactor::Phone,
            ..nothing()
        },
    ] {
        assert!(!claims_nothing(&claiming), "{claiming:?}");
    }
}
