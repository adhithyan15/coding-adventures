//! One test per camera rule of PRN33, plus the negative controls.

use device_capabilities::*;

fn cam(facing: Facing, af: Option<bool>, diopters: Option<f32>) -> Camera {
    Camera {
        facing,
        has_autofocus: af,
        min_focus_diopters: diopters,
        ..Camera::default()
    }
}

fn sharp() -> Camera {
    cam(Facing::Rear, Some(true), Some(10.0))
}

/// A fixed-focus lens, as a platform camera API reports it.
fn fixed() -> Camera {
    cam(Facing::Rear, Some(false), Some(0.0))
}

#[test]
fn five_diopters_is_the_line() {
    for (d, want) in [
        (0.0, Grade::Fixed),
        (-0.0, Grade::Fixed),
        (4.9, Grade::Fixed),
        (5.0, Grade::Sharp),
        (MAX_PLAUSIBLE_DIOPTERS, Grade::Sharp),
    ] {
        let camera = cam(Facing::Rear, Some(true), Some(d));
        assert_eq!(grade(&camera), Some(want), "{d}");
    }
}

#[test]
fn a_doubt_never_becomes_sharp() {
    for (af, d, want) in [
        (None, None, Grade::Unknown),
        (Some(true), None, Grade::Unknown),
        (None, Some(10.0), Grade::Unknown),
        (None, Some(0.0), Grade::Fixed),
        (Some(false), None, Grade::Fixed),
        // Contradictory facts take the cautious reading.
        (Some(false), Some(10.0), Grade::Fixed),
    ] {
        assert_eq!(grade(&cam(Facing::Rear, af, d)), Some(want), "{af:?} {d:?}");
    }
}

#[test]
fn no_camera_and_nonsense_cameras_are_never_capable() {
    let mut zero_width = sharp();
    zero_width.analysis_resolution = Some((0, 1080));
    let mut zero_height = sharp();
    zero_height.analysis_resolution = Some((1920, 0));
    let mut lists = vec![vec![], vec![zero_width], vec![zero_height]];
    for d in [
        -1.0,
        -0.001,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1000.5,
    ] {
        lists.push(vec![cam(Facing::Rear, Some(true), Some(d))]);
        // Nor may a nonsense value pass as merely "no autofocus".
        lists.push(vec![cam(Facing::Rear, Some(false), Some(d))]);
    }
    for cameras in lists {
        assert_eq!(best_camera(&cameras), None);
    }
}

#[test]
fn the_best_camera_wins() {
    let front = cam(Facing::Front, Some(true), Some(10.0));
    // Grade beats facing; rear beats front at the same grade.
    assert_eq!(best_camera(&[fixed(), front]), Some((1, Grade::Sharp)));
    assert_eq!(best_camera(&[front, sharp()]), Some((1, Grade::Sharp)));
    assert_eq!(best_camera(&[fixed(), sharp()]), Some((1, Grade::Sharp)));
    for (worse, better) in [
        (Facing::Unknown, Facing::Front),
        (Facing::Front, Facing::External),
        (Facing::External, Facing::Rear),
    ] {
        let list = [
            cam(worse, Some(true), Some(10.0)),
            cam(better, Some(true), Some(10.0)),
        ];
        assert_eq!(best_camera(&list), Some((1, Grade::Sharp)));
    }
    let mut big = sharp();
    big.analysis_resolution = Some((u32::MAX, u32::MAX));
    assert_eq!(best_camera(&[sharp(), big]), Some((1, Grade::Sharp)));
    let mut lit = sharp();
    lit.torch = true;
    assert_eq!(best_camera(&[sharp(), lit]), Some((1, Grade::Sharp)));
    assert_eq!(best_camera(&[sharp(), sharp()]), Some((0, Grade::Sharp)));
}

#[test]
fn a_device_that_proved_nothing_claims_nothing() {
    let facts = DeviceFacts::default();
    // Unknown is not "absent": nobody asked.
    for presence in [
        facts.usb_host,
        facts.bluetooth_le,
        facts.platform_authenticator,
        facts.network_reachable,
    ] {
        assert_eq!(presence, Presence::Unknown);
    }
    assert_eq!(facts.form_factor, FormFactor::Unknown);
    assert_eq!(facts.cameras, None);
}

#[test]
fn no_camera_differs_from_cameras_nobody_could_list() {
    let none = DeviceFacts {
        cameras: Some(vec![]),
        ..DeviceFacts::default()
    };
    assert_ne!(none, DeviceFacts::default());
    // One failed sub-probe leaves the other facts standing.
    let partial = DeviceFacts {
        usb_host: Presence::Present,
        ..DeviceFacts::default()
    };
    assert_eq!(partial.cameras, None);
    assert_eq!(partial.usb_host, Presence::Present);
}
