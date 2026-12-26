//! ME-P1 to ME-P7 of PRN06. Each must hold for the code as built and fail for
//! the one switch that brings back the bug it is there to catch.

extern crate std;

use std::format;
use std::string::String;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use crate::pwg::parse_with;
use crate::*;

const SEED: u64 = 0x9E0D_0001;
const CASES: usize = if cfg!(debug_assertions) {
    2_000
} else {
    20_000
};
const DPIS: [u16; 8] = [72, 180, 203, 300, 360, 600, 1200, 2400];

fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: CASES,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

fn holds_and_kills<T>(
    gen: fn(&mut SplitMix64) -> T,
    prop: fn(&T, Switches) -> bool,
    mutant: Switches,
) where
    T: std::fmt::Debug + Clone + 'static + std::panic::RefUnwindSafe,
{
    let sound = check(gen, move |c| prop(c, Switches::SOUND));
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = check(gen, move |c| prop(c, mutant));
    assert!(!matches!(killed, Verdict::Pass), "the mutant survived");
}

fn below(rng: &mut SplitMix64, n: u32) -> u32 {
    rng.bounded(u64::from(n)) as u32
}

fn length_and_dpi(rng: &mut SplitMix64) -> (u32, u16) {
    (below(rng, 100_001), DPIS[below(rng, 8) as usize])
}

/// A length of at most 100 cm, at a resolution in use.
#[test]
fn me_p1_to_px_rounds_half_up() {
    holds_and_kills(
        length_and_dpi,
        |&(h, dpi), s| {
            // The exact value is h*dpi/2540; "rounded half up" is the integer
            // p with 2p - 1 <= 2*h*dpi/2540 < 2p + 1.
            let p = i64::from(Hmm(h).to_px_with(dpi, s).unwrap());
            let exact2 = 2 * i64::from(h) * i64::from(dpi);
            (2 * p - 1) * 2540 <= exact2 && exact2 < (2 * p + 1) * 2540
        },
        Switches {
            truncate_px: true,
            ..Switches::SOUND
        },
    );
}

#[test]
fn me_p2_from_px_inverts_to_px_within_a_pixel() {
    holds_and_kills(
        length_and_dpi,
        |&(h, dpi), s| {
            let Ok(back) = Hmm::from_px_with(Hmm(h).to_px(dpi).unwrap(), dpi, s) else {
                return false;
            };
            u64::from(back.0.abs_diff(h)) * u64::from(dpi) <= 2540
        },
        Switches {
            short_inch: true,
            ..Switches::SOUND
        },
    );
}

/// A valid medium of every shape, small enough that rounding matters.
fn medium(rng: &mut SplitMix64) -> Media {
    loop {
        let width = 1 + below(rng, 3_000);
        let length = 1 + below(rng, 3_000);
        let margin = |rng: &mut SplitMix64| {
            Hmm(if rng.bounded(2) == 0 {
                0
            } else {
                below(rng, width.min(length) / 3 + 1)
            })
        };
        let shape = match below(rng, 4) {
            0 => MediaShape::Rectangle,
            1 => MediaShape::RoundedRectangle {
                radius: Hmm(below(rng, width.min(length) / 2 + 1)),
            },
            2 => MediaShape::Ellipse,
            _ => MediaShape::Outline {
                safe: RectHmm {
                    x: Hmm(below(rng, width)),
                    y: Hmm(below(rng, length)),
                    width: Hmm(1 + below(rng, width)),
                    height: Hmm(1 + below(rng, length)),
                },
            },
        };
        let media = Media {
            width: Hmm(width),
            length: MediaLength::Fixed(Hmm(length)),
            form: MediaForm::Sheet,
            shape,
            margins: Margins {
                top: margin(rng),
                right: margin(rng),
                bottom: margin(rng),
                left: margin(rng),
            },
            colorants: Colorants::Black,
            name: None,
        };
        if media.validate().is_ok() {
            return media;
        }
    }
}

fn inside(inner: RectHmm, x: u32, y: u32, width: u32, height: u32) -> bool {
    inner.x.0 >= x
        && inner.y.0 >= y
        && u64::from(inner.x.0) + u64::from(inner.width.0) <= u64::from(x) + u64::from(width)
        && u64::from(inner.y.0) + u64::from(inner.height.0) <= u64::from(y) + u64::from(height)
}

#[test]
fn me_p3_safe_inside_printable_inside_the_box() {
    holds_and_kills(
        medium,
        |m, s| {
            let MediaLength::Fixed(length) = m.length else {
                return false;
            };
            let p = m.printable().unwrap();
            let safe = m.safe_area_with(s).unwrap();
            // With margins removed, the shape's own inset must also be equal
            // on opposite sides.
            let centred = match m.shape {
                MediaShape::RoundedRectangle { .. } => {
                    let mut bare = m.clone();
                    bare.margins = Margins::default();
                    let r = bare.safe_area_with(s).unwrap();
                    r.x.0 * 2 + r.width.0 == m.width.0 && r.y.0 * 2 + r.height.0 == length.0
                }
                _ => true,
            };
            centred
                && inside(p, 0, 0, m.width.0, length.0)
                && inside(safe, p.x.0, p.y.0, p.width.0, p.height.0)
        },
        Switches {
            inset_one_side: true,
            ..Switches::SOUND
        },
    );
}

/// A valid medium with no margins whose shape satisfies `wanted`. With margins
/// the safe area only shrinks, so zero margins is the hardest case.
fn bare_medium(rng: &mut SplitMix64, wanted: fn(&MediaShape) -> bool) -> Media {
    loop {
        let mut m = medium(rng);
        m.margins = Margins::default();
        if wanted(&m.shape) {
            return m;
        }
    }
}

/// Every corner of the safe area of an ellipse or rounded rectangle lies on the
/// piece. Exact integer geometry: coordinates are doubled so that centres are
/// whole numbers.
fn corners_are_on_the_label(m: &Media, s: Switches) -> bool {
    let MediaLength::Fixed(length) = m.length else {
        return false;
    };
    let r = m.safe_area_with(s).unwrap();
    if r.width.0 == 0 || r.height.0 == 0 {
        return true;
    }
    let (w, h) = (i128::from(m.width.0), i128::from(length.0));
    let xs = [r.x.0, r.x.0 + r.width.0];
    let ys = [r.y.0, r.y.0 + r.height.0];
    xs.iter().all(|&x| {
        ys.iter().all(|&y| {
            // Distance from the centre, doubled.
            let dx = (2 * i128::from(x) - w).abs();
            let dy = (2 * i128::from(y) - h).abs();
            if dx > w || dy > h {
                return false;
            }
            match m.shape {
                MediaShape::Ellipse => dx * dx * h * h + dy * dy * w * w <= w * w * h * h,
                MediaShape::RoundedRectangle { radius } => {
                    let rad = 2 * i128::from(radius.0);
                    // How far into the corner square the point is.
                    let cx = dx - (w - rad);
                    let cy = dy - (h - rad);
                    cx <= 0 || cy <= 0 || cx * cx + cy * cy <= rad * rad
                }
                _ => true,
            }
        })
    })
}

/// The two shapes are checked separately because they round in different
/// places: with one mixed generator, the ellipse's failures alone would kill
/// the mutant and nothing would show that the rounded-corner check can fail.
#[test]
fn me_p4_ellipse_corners_are_on_the_label() {
    holds_and_kills(
        |rng| bare_medium(rng, |s| matches!(s, MediaShape::Ellipse)),
        corners_are_on_the_label,
        Switches {
            round_outward: true,
            ..Switches::SOUND
        },
    );
}

#[test]
fn me_p4_rounded_corners_are_on_the_label() {
    holds_and_kills(
        |rng| bare_medium(rng, |s| matches!(s, MediaShape::RoundedRectangle { .. })),
        corners_are_on_the_label,
        Switches {
            round_outward: true,
            ..Switches::SOUND
        },
    );
}

/// Any medium, valid or not, with small numbers so every boundary is hit.
fn any_medium(rng: &mut SplitMix64) -> Media {
    let n = |rng: &mut SplitMix64| {
        Hmm(match rng.bounded(12) {
            0 => Hmm::MAX.0,
            1 => Hmm::MAX.0 + 1,
            2 => u32::MAX,
            _ => below(rng, 5),
        })
    };
    let length = if rng.bounded(3) == 0 {
        MediaLength::Continuous {
            min: n(rng),
            max: n(rng),
        }
    } else {
        MediaLength::Fixed(n(rng))
    };
    let form = match below(rng, 5) {
        0 => MediaForm::Sheet,
        1 => MediaForm::ContinuousRoll,
        2 => MediaForm::DieCutRoll { gap: n(rng) },
        3 => MediaForm::MarkedRoll,
        _ => MediaForm::FanFold,
    };
    let shape = match below(rng, 4) {
        0 => MediaShape::Rectangle,
        1 => MediaShape::RoundedRectangle { radius: n(rng) },
        2 => MediaShape::Ellipse,
        _ => MediaShape::Outline {
            safe: RectHmm {
                x: n(rng),
                y: n(rng),
                width: n(rng),
                height: n(rng),
            },
        },
    };
    Media {
        width: n(rng),
        length,
        form,
        shape,
        margins: Margins {
            top: n(rng),
            right: n(rng),
            bottom: n(rng),
            left: n(rng),
        },
        colorants: Colorants::Black,
        name: None,
    }
}

/// The rules of the specification, written a second time as one predicate.
fn rules(m: &Media) -> bool {
    let w = u64::from(m.width.0);
    let max = u64::from(Hmm::MAX.0);
    let (length, shortest, continuous) = match m.length {
        MediaLength::Fixed(l) => (u64::from(l.0), u64::from(l.0), false),
        MediaLength::Continuous { min, max } => {
            if min > max {
                return false;
            }
            (u64::from(max.0), u64::from(min.0), true)
        }
    };
    let g = m.margins;
    let sizes = (1..=max).contains(&w) && (1..=max).contains(&length) && shortest >= 1;
    let margins = u64::from(g.left.0) + u64::from(g.right.0) < w
        && u64::from(g.top.0) + u64::from(g.bottom.0) < shortest;
    let form = match m.form {
        MediaForm::DieCutRoll { gap } => !continuous && (1..=max).contains(&u64::from(gap.0)),
        MediaForm::ContinuousRoll | MediaForm::MarkedRoll => true,
        _ => !continuous,
    };
    let shape = match m.shape {
        MediaShape::Rectangle => true,
        _ if continuous => false,
        MediaShape::Ellipse => true,
        MediaShape::RoundedRectangle { radius } => u64::from(radius.0) * 2 <= w.min(length),
        MediaShape::Outline { safe } => {
            safe.width.0 > 0
                && safe.height.0 > 0
                && u64::from(safe.x.0) + u64::from(safe.width.0) <= w
                && u64::from(safe.y.0) + u64::from(safe.height.0) <= length
        }
    };
    sizes && margins && form && shape
}

#[test]
fn me_p5_validate_is_exactly_the_rules() {
    holds_and_kills(
        any_medium,
        |m, s| m.validate_with(s).is_ok() == rules(m),
        Switches {
            margins_may_fill: true,
            ..Switches::SOUND
        },
    );
}

/// Writes a length back in the name's own unit.
fn written(value: u32, per: u32) -> String {
    let (whole, part) = (value / per, value % per);
    if part == 0 {
        format!("{whole}")
    } else {
        format!("{whole}.{part:0>width$}", width = per.ilog10() as usize)
    }
}

#[test]
fn me_p6_a_formatted_size_parses_back() {
    holds_and_kills(
        |rng| {
            (
                1 + below(rng, 200_000),
                1 + below(rng, 200_000),
                rng.bounded(2) == 0,
            )
        },
        |&(a, b, inches), s| {
            // Metric sizes are given in hundredths of a mm; imperial ones in
            // thousandths of an inch.
            let (per, unit) = if inches { (1000, "in") } else { (100, "mm") };
            let want = |v: u32| {
                if inches {
                    ((u64::from(v) * 2540 + 500) / 1000) as u32
                } else {
                    v
                }
            };
            let name = format!("x_y_{}x{}{unit}", written(a, per), written(b, per));
            parse_with(&name, s)
                .is_ok_and(|(n, w, l)| n.as_str() == name && w.0 == want(a) && l.0 == want(b))
        },
        Switches {
            inches_as_mm: true,
            ..Switches::SOUND
        },
    );
}

#[test]
fn me_p7_a_medium_matches_its_own_requests() {
    fn gen(rng: &mut SplitMix64) -> Media {
        let mut m = medium(rng);
        m.name = MediaName::new("a_b").ok();
        if rng.bounded(4) == 0 {
            m = standard::continuous_roll(m.width, Hmm(1), Hmm(5_000));
            m.name = MediaName::new("a_b").ok();
        }
        m
    }
    holds_and_kills(
        gen,
        |m, s| {
            let length = match m.length {
                MediaLength::Fixed(l) => Some(l),
                MediaLength::Continuous { .. } => None,
            };
            // A device that reports whole millimetres is at most 1 mm out.
            let near = |h: Hmm| Hmm(h.0 + 100);
            let requests = [
                MediaRequest::Loaded,
                MediaRequest::Exact(m.clone()),
                MediaRequest::Named(m.name.clone().unwrap()),
                MediaRequest::Size {
                    width: m.width,
                    length,
                },
                MediaRequest::Size {
                    width: near(m.width),
                    length: length.map(near),
                },
            ];
            requests.iter().all(|r| r.matches_with(m, s))
        },
        Switches {
            tolerance_width_only: true,
            ..Switches::SOUND
        },
    );
}
