//! Hosts that report too much, contradict themselves or change their mind.
//! Facts arrive as typed values: there is no parser and no unknown kind to
//! send, so these attack the values themselves.

use device_capabilities::*;

/// Every corner of every field.
fn corners() -> Vec<Camera> {
    let mut all = Vec::new();
    for facing in [
        Facing::Rear,
        Facing::External,
        Facing::Front,
        Facing::Unknown,
    ] {
        for has_autofocus in [None, Some(false), Some(true)] {
            for min_focus_diopters in [
                None,
                Some(f32::NAN),
                Some(-f32::MIN_POSITIVE),
                Some(0.0),
                Some(4.999_999_5),
                Some(5.0),
                Some(1000.0),
                Some(1000.0001),
            ] {
                for analysis_resolution in [None, Some((0, 1)), Some((1, 1)), Some((2, 2))] {
                    for torch in [false, true] {
                        all.push(Camera {
                            facing,
                            has_autofocus,
                            min_focus_diopters,
                            analysis_resolution,
                            torch,
                        });
                    }
                }
            }
        }
    }
    all
}

#[test]
fn every_pair_of_corner_cameras_is_ordered_the_same_way() {
    let rank = |c: &Camera| {
        let pixels = c
            .analysis_resolution
            .map_or(0, |(w, h)| u64::from(w) * u64::from(h));
        grade(c).map(|g| (g, c.facing, u64::MAX - pixels, !c.torch))
    };
    let all = corners();
    for a in &all {
        for b in &all {
            let want = match (rank(a), rank(b)) {
                (None, None) => None,
                (Some(_), None) => Some(0),
                (None, Some(_)) => Some(1),
                (Some(x), Some(y)) => Some(usize::from(y < x)),
            };
            assert_eq!(
                best_camera(&[*a, *b]).map(|(at, _)| at),
                want,
                "{a:?} {b:?}"
            );
        }
    }
}

#[test]
fn a_huge_camera_list_is_answered() {
    let broken = Camera {
        min_focus_diopters: Some(f32::NAN),
        ..Camera::default()
    };
    let mut list = vec![broken; 200_000];
    assert_eq!(best_camera(&list), None);
    list.extend(vec![Camera::default(); 200_000]);
    assert_eq!(best_camera(&list), Some((200_000, Grade::Unknown)));
}

/// A camera unplugged between two questions: a place belongs to the list it
/// was asked of, and asking again answers for what is left.
#[test]
fn a_camera_that_disappears_is_gone_from_the_next_answer() {
    let built_in = Camera {
        facing: Facing::Front,
        ..Camera::default()
    };
    let plugged = Camera {
        facing: Facing::External,
        has_autofocus: Some(true),
        min_focus_diopters: Some(10.0),
        ..Camera::default()
    };
    let mut facts = DeviceFacts {
        cameras: Some(vec![built_in, plugged]),
        ..DeviceFacts::default()
    };
    let ask = |facts: &DeviceFacts| facts.cameras.as_deref().and_then(best_camera);
    assert_eq!(ask(&facts), Some((1, Grade::Sharp)));
    let unplugged = facts
        .cameras
        .as_mut()
        .and_then(Vec::pop)
        .expect("two cameras");
    assert_eq!(ask(&facts), Some((0, Grade::Unknown)));
    facts.cameras = Some(vec![]);
    assert_eq!(ask(&facts), None);
    // The next enumeration fails: not the same as "no camera".
    facts.cameras = None;
    assert_eq!(ask(&facts), None);
    facts.cameras = Some(vec![unplugged, built_in]);
    assert_eq!(ask(&facts), Some((0, Grade::Sharp)));
}
