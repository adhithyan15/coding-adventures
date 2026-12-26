//! The specification's fallback for its proof candidates (PRN06, "SAT/Warrant
//! candidates"): `to_px`, the two inset formulas and the margin checks, tried on
//! **every** value up to 1 m instead of on a sample. This is exhaustive within
//! that bound, and says nothing beyond it.
//!
//! The mutants that show these statements can fail are in `property_tests.rs`
//! (ME-P1, ME-P4, ME-P5).

use print_media::{Colorants, Hmm, Margins, Media, MediaError, MediaForm, MediaLength, MediaShape};

/// 1 m in hundredths of a millimetre.
const METRE: u32 = 100_000;

fn sheet(side: u32, shape: MediaShape) -> Media {
    Media {
        width: Hmm(side),
        length: MediaLength::Fixed(Hmm(side)),
        form: MediaForm::Sheet,
        shape,
        margins: Margins::default(),
        colorants: Colorants::Black,
        name: None,
    }
}

#[test]
fn to_px_rounds_half_up_for_every_length_and_resolution_in_use() {
    let mut checked = 0u32;
    for dpi in [72u16, 180, 203, 300, 360, 600, 1200, 2400] {
        for h in 0..=METRE {
            // p is the rounding of h*dpi/2540 iff 2p - 1 <= 2*h*dpi/2540 < 2p + 1.
            let p = i64::from(Hmm(h).to_px(dpi).unwrap());
            let exact2 = 2 * i64::from(h) * i64::from(dpi);
            assert!((2 * p - 1) * 2540 <= exact2 && exact2 < (2 * p + 1) * 2540);
            checked += 1;
        }
    }
    assert_eq!(checked, 8 * (METRE + 1));
}

/// The inset depends on the radius alone, so one square per radius covers every
/// rounded rectangle up to 1 m.
#[test]
fn every_rounded_corner_inset_stays_on_the_label() {
    let mut checked = 0u32;
    for radius in 0..=METRE / 2 {
        let shape = MediaShape::RoundedRectangle {
            radius: Hmm(radius),
        };
        let area = sheet(METRE, shape).safe_area().unwrap();
        let inset = area.x.0;
        assert_eq!((area.y.0, area.width.0), (inset, METRE - 2 * inset));
        // The corner is `radius - inset` from the circle's centre on each axis.
        let d = u64::from(radius - inset);
        assert!(
            2 * d * d <= u64::from(radius) * u64::from(radius),
            "{radius}"
        );
        checked += 1;
    }
    assert_eq!(checked, METRE / 2 + 1);
}

/// Each axis is treated on its own, and `kept/size <= 1/sqrt 2` on both axes
/// puts every corner inside any ellipse, so squares cover all pairs of sides.
#[test]
fn every_ellipse_axis_is_centred_and_inscribed() {
    let mut checked = 0u32;
    for side in 1..=METRE {
        let area = sheet(side, MediaShape::Ellipse).safe_area().unwrap();
        let kept = u64::from(area.width.0);
        if side == 1 {
            // Nothing fits in 0.01 mm: the area is empty, with nothing to centre.
            assert_eq!((area.x.0, area.width.0), (0, 0));
        } else {
            assert_eq!(2 * area.x.0 + area.width.0, side);
        }
        assert!(
            2 * kept * kept <= u64::from(side) * u64::from(side),
            "{side}"
        );
        checked += 1;
    }
    assert_eq!(checked, METRE);
}

/// For every size up to 1 m, on both axes: margins that leave one unit are
/// accepted and margins that use it all are refused.
#[test]
fn margins_may_leave_one_unit_but_never_none() {
    let mut checked = 0u32;
    for side in 1..=METRE {
        let mut media = sheet(side, MediaShape::Rectangle);
        let half = side / 2;
        for (first, second, want) in [
            (half, side - half - 1, Ok(())),
            (half, side - half, Err(MediaError::MarginsExceedSize)),
        ] {
            media.margins = Margins {
                left: Hmm(first),
                right: Hmm(second),
                ..Margins::default()
            };
            assert_eq!(media.validate(), want, "{side}");
            media.margins = Margins {
                top: Hmm(first),
                bottom: Hmm(second),
                ..Margins::default()
            };
            assert_eq!(media.validate(), want, "{side}");
        }
        checked += 1;
    }
    assert_eq!(checked, METRE);
}
