//! One test per rule, and the standard-size table.

use print_media::{
    parse_pwg_name, standard, Colorants, Hmm, Margins, Media, MediaError, MediaForm, MediaLength,
    MediaName, MediaRequest, MediaShape, Orientation, RectHmm, ResolvedMedia, Sides,
};

fn label(width: u32, length: u32, shape: MediaShape) -> Media {
    Media {
        width: Hmm(width),
        length: MediaLength::Fixed(Hmm(length)),
        form: MediaForm::DieCutRoll { gap: Hmm(300) },
        shape,
        margins: Margins::default(),
        colorants: Colorants::Black,
        name: None,
    }
}

fn rect(x: u32, y: u32, width: u32, height: u32) -> RectHmm {
    RectHmm {
        x: Hmm(x),
        y: Hmm(y),
        width: Hmm(width),
        height: Hmm(height),
    }
}

#[test]
fn every_standard_name_parses_to_its_size() {
    let table = [
        standard::iso_a4(),
        standard::iso_a5(),
        standard::iso_a6(),
        standard::na_letter(),
        standard::na_legal(),
    ];
    for media in table {
        media.validate().unwrap();
        let name = media.name.clone().expect("sheets are named");
        let (parsed, width, length) = parse_pwg_name(name.as_str()).unwrap();
        assert_eq!((parsed, width), (name, media.width));
        assert_eq!(media.length, MediaLength::Fixed(length));
    }
}

#[test]
fn areas_of_each_shape() {
    let mut m = label(6_200, 2_900, MediaShape::Rectangle);
    m.margins = Margins {
        top: Hmm(100),
        right: Hmm(150),
        bottom: Hmm(200),
        left: Hmm(150),
    };
    assert_eq!(m.printable().unwrap(), rect(150, 100, 5_900, 2_600));
    assert_eq!(m.safe_area().unwrap(), m.printable().unwrap());

    let round = label(
        1_000,
        1_000,
        MediaShape::RoundedRectangle { radius: Hmm(100) },
    );
    assert_eq!(round.safe_area().unwrap(), rect(30, 30, 940, 940));

    let circle = label(1_000, 1_000, MediaShape::Ellipse);
    assert_eq!(circle.safe_area().unwrap(), rect(147, 147, 706, 706));

    let safe = rect(10, 20, 30, 40);
    let odd = label(100, 100, MediaShape::Outline { safe });
    assert_eq!(odd.safe_area().unwrap(), safe);

    let roll = standard::continuous_roll(Hmm(6_200), Hmm(1_270), Hmm(100_000));
    assert_eq!(roll.printable().unwrap(), rect(0, 0, 6_200, 100_000));
}

#[test]
fn margins_and_shape_that_do_not_meet_leave_an_empty_area() {
    let mut m = label(
        100,
        100,
        MediaShape::Outline {
            safe: rect(90, 90, 10, 10),
        },
    );
    m.margins.right = Hmm(50);
    m.margins.bottom = Hmm(50);
    assert_eq!(m.safe_area().unwrap(), rect(50, 50, 0, 0));
}

#[test]
fn each_rule_has_its_error() {
    let base = label(100, 100, MediaShape::Rectangle);
    let with = |edit: &dyn Fn(&mut Media)| {
        let mut m = base.clone();
        edit(&mut m);
        assert_eq!(m.printable().err(), m.validate().err());
        assert_eq!(m.safe_area().err(), m.validate().err());
        m.validate()
    };
    use MediaError::*;
    assert_eq!(with(&|_| {}), Ok(()));
    assert_eq!(with(&|m| m.width = Hmm(0)), Err(ZeroSize));
    assert_eq!(with(&|m| m.width = Hmm(u32::MAX)), Err(TooLarge));
    assert_eq!(
        with(&|m| m.length = MediaLength::Fixed(Hmm(0))),
        Err(ZeroSize)
    );
    assert_eq!(
        with(&|m| {
            m.length = MediaLength::Continuous {
                min: Hmm(2),
                max: Hmm(1),
            }
        }),
        Err(BadLengthRange)
    );
    assert_eq!(
        with(&|m| {
            m.length = MediaLength::Continuous {
                min: Hmm(1),
                max: Hmm(2),
            }
        }),
        Err(FormMismatch)
    );
    assert_eq!(with(&|m| m.margins.left = Hmm(100)), Err(MarginsExceedSize));
    assert_eq!(
        with(&|m| {
            m.margins.top = Hmm(u32::MAX);
            m.margins.bottom = Hmm(u32::MAX);
        }),
        Err(MarginsExceedSize)
    );
    assert_eq!(
        with(&|m| m.form = MediaForm::DieCutRoll { gap: Hmm(0) }),
        Err(BadGap)
    );
    assert_eq!(
        with(&|m| m.form = MediaForm::DieCutRoll { gap: Hmm(u32::MAX) }),
        Err(TooLarge)
    );
    assert_eq!(
        with(&|m| m.shape = MediaShape::RoundedRectangle { radius: Hmm(51) }),
        Err(BadRadius)
    );
    assert_eq!(
        with(&|m| {
            m.shape = MediaShape::Outline {
                safe: rect(1, 0, 100, 100),
            }
        }),
        Err(BadSafeArea)
    );
}

#[test]
fn requests() {
    let a4 = standard::iso_a4();
    let roll = standard::continuous_roll(Hmm(6_200), Hmm(1_270), Hmm(100_000));
    let size = |width: u32, length: Option<u32>| MediaRequest::Size {
        width: Hmm(width),
        length: length.map(Hmm),
    };
    assert!(size(21_100, Some(29_600)).matches(&a4));
    assert!(!size(21_101, Some(29_700)).matches(&a4));
    assert!(!size(21_000, Some(29_801)).matches(&a4));
    assert!(!size(21_000, None).matches(&a4));
    assert!(size(6_200, None).matches(&roll));
    assert!(size(6_200, Some(1_270)).matches(&roll));
    assert!(!size(6_200, Some(1_269)).matches(&roll));
    assert!(!MediaRequest::Named(MediaName::new("x").unwrap()).matches(&a4));
    assert!(!MediaRequest::Exact(a4.clone()).matches(&roll));
}

#[test]
fn units_and_orientation() {
    assert_eq!(Hmm(6_200).to_px(300), Ok(732));
    assert_eq!(Hmm(2540).to_px(203), Ok(203));
    assert_eq!(Hmm(u32::MAX).to_px(u16::MAX), Ok(u32::MAX));
    assert_eq!(Hmm(1_000).to_px(0), Err(MediaError::ZeroDpi));
    assert_eq!(Hmm::from_px(300, 300), Ok(Hmm(2540)));
    assert_eq!(Hmm::from_px(1, 0), Err(MediaError::ZeroDpi));
    assert_eq!(Hmm::from_px(u32::MAX, 1), Err(MediaError::TooLarge));
    assert!(Orientation::Landscape.swaps_axes() && Orientation::ReverseLandscape.swaps_axes());
    assert!(!Orientation::default().swaps_axes() && !Orientation::ReversePortrait.swaps_axes());
    assert_eq!(Sides::default(), Sides::One);
    // A driver's table entry is plain data.
    let entry = ResolvedMedia {
        media: standard::iso_a6(),
        dpi_x: 300,
        dpi_y: 300,
        printable_width_px: 1,
        printable_height_px: None,
        min_length_px: 1,
        max_length_px: 1,
        offset_x_px: 0,
        offset_y_px: 0,
    };
    assert_eq!(entry.clone(), entry);
}

#[test]
fn a_rolls_shortest_piece_holds_more_than_its_margins() {
    let roll = |min: u32| {
        let mut m = standard::continuous_roll(Hmm(6_200), Hmm(min), Hmm(10_000));
        m.margins.top = Hmm(100);
        m.margins.bottom = Hmm(200);
        m.validate()
    };
    // A piece of no length, and one the margins use up, cannot be printed.
    assert_eq!(roll(0), Err(MediaError::ZeroSize));
    assert_eq!(roll(300), Err(MediaError::MarginsExceedSize));
    assert_eq!(roll(301), Ok(()));
    let bare = standard::continuous_roll(Hmm(6_200), Hmm(0), Hmm(10_000));
    assert_eq!(bare.validate(), Err(MediaError::ZeroSize));
}

/// 62 by 29 mm at 300 dpi: 732 by 343 dots.
fn resolved_label() -> ResolvedMedia {
    ResolvedMedia {
        media: label(6_200, 2_900, MediaShape::Rectangle),
        dpi_x: 300,
        dpi_y: 300,
        printable_width_px: 696,
        printable_height_px: Some(271),
        min_length_px: 343,
        max_length_px: 343,
        offset_x_px: 36,
        offset_y_px: 72,
    }
}

/// A roll of 12.7 to 100 mm at 300 dpi: 150 to 1181 dots.
fn resolved_roll() -> ResolvedMedia {
    ResolvedMedia {
        media: standard::continuous_roll(Hmm(6_200), Hmm(1_270), Hmm(10_000)),
        printable_height_px: None,
        min_length_px: 150,
        max_length_px: 1_181,
        offset_y_px: 35,
        ..resolved_label()
    }
}

#[test]
fn resolved_media_must_lie_on_the_medium() {
    use MediaError::*;
    type Edit = fn(&mut ResolvedMedia);
    assert_eq!(resolved_label().validate(), Ok(()));
    assert_eq!(resolved_roll().validate(), Ok(()));
    let label_cases: [(Edit, MediaError); 14] = [
        (|r| r.dpi_x = 0, ZeroDpi),
        (|r| r.dpi_y = 0, ZeroDpi),
        (|r| r.media.width = Hmm(0), ZeroSize),
        (|r| r.printable_width_px = 0, ZeroSize),
        (|r| r.printable_height_px = Some(0), ZeroSize),
        (|r| r.offset_x_px = 37, OutsideMedium),
        (|r| r.offset_x_px = u32::MAX, OutsideMedium),
        (|r| r.offset_y_px = 73, OutsideMedium),
        (|r| r.printable_height_px = Some(u32::MAX), OutsideMedium),
        (|r| r.min_length_px = 344, BadLengthRange),
        (|r| r.min_length_px = 342, BadLengthRange),
        (
            |r| (r.min_length_px, r.max_length_px) = (344, 344),
            OutsideMedium,
        ),
        (|r| r.printable_height_px = None, FormMismatch),
        // 271 printable rows on a piece said to be 1 dot long.
        (
            |r| (r.min_length_px, r.max_length_px) = (1, 1),
            OutsideMedium,
        ),
    ];
    for (i, (edit, error)) in label_cases.into_iter().enumerate() {
        let mut r = resolved_label();
        edit(&mut r);
        assert_eq!(r.validate(), Err(error), "label case {i}");
    }
    let roll_cases: [(Edit, MediaError); 6] = [
        (|r| r.printable_height_px = Some(1), FormMismatch),
        (|r| r.min_length_px = 0, ZeroSize),
        (|r| r.min_length_px = 149, OutsideMedium),
        (|r| r.max_length_px = 1_182, OutsideMedium),
        (|r| r.max_length_px = 149, BadLengthRange),
        (|r| r.offset_y_px = 1_181, OutsideMedium),
    ];
    for (i, (edit, error)) in roll_cases.into_iter().enumerate() {
        let mut r = resolved_roll();
        edit(&mut r);
        assert_eq!(r.validate(), Err(error), "roll case {i}");
    }
}
