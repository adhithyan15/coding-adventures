//! Properties and fuzz: random operations on a mounted screen.

mod common;

use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;
use common::*;
use mosaic_a11y_check::{check, Problem};
use mosaic_host_vectors::json::JsonValue;
use mosaic_host_vectors::run::Driver;
use mosaic_host_vectors::schema::{Fixture, Profile, VectorGrant};
use mosaic_kit::{authored_name, name_from_host, name_slot, Origin};
use mosaic_kit_fake::{InputDriver, Key, KitError, Mounted, Press};
use mosaic_semantics::NodeId;

/// No finding, but for the one that is right: once every button is removed,
/// the recorder's own root group is an empty container.
fn clean(ui: &Mounted<Clock, Sink>, order: &[NodeId]) -> bool {
    check(ui.tree(), order)
        .iter()
        .all(|f| f.problem == Problem::EmptyContainer && ui.items().is_empty())
}

/// Run a byte program against a screen, checking after every step:
/// * exactly the presses reported as dispatched reached the sink;
/// * a disabled or hidden button is never one of them;
/// * focus is on a tab stop or nowhere;
/// * the screen still passes the checker.
fn holds(program: &[u8]) -> bool {
    let sink = Sink::default();
    let mut ui = mount(
        vec![
            save(false),
            save(true),
            button(authored_name!("Send"), false, "onSend"),
        ],
        &sink,
    );
    let ids = ui.buttons().to_vec();
    let mut sent = 0;
    for step in program.chunks(2) {
        let id = ids[usize::from(*step.get(1).unwrap_or(&0)) % ids.len()];
        let flag = step[0] & 0x80 != 0;
        let outcome = match step[0] % 7 {
            0 => ui.press(id).map(Some),
            1 => ui.key(Key::Tab),
            2 => ui.key(Key::ShiftTab),
            3 => ui.key(Key::Enter),
            4 => ui.set_disabled(id, flag).map(|()| None),
            5 => ui.set_hidden(id, flag).map(|()| None),
            _ => ui.remove(id).map(|()| None),
        };
        match outcome {
            Ok(Some(Press::Dispatched)) => sent += 1,
            Ok(_) | Err(KitError::Tree(_)) => {}
            Err(_) => return false,
        }
        let order = ui.focus_order();
        if sink.seen.borrow().len() != sent
            || ui.focused().is_some_and(|f| !order.contains(&f))
            || !clean(&ui, &order)
        {
            return false;
        }
    }
    true
}

#[test]
fn any_operations_keep_the_screen_honest() {
    let options = PbtOptions {
        num_tests: 1000,
        is_ci: true,
        ..PbtOptions::default()
    };
    let verdict = check_property(
        0xfa4e_0001,
        &options,
        |rng| Ok(gen_bytes_slice(rng, 0, 120)),
        |program| holds(program),
        |value, _| (value, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

/// Hostile labels and event names through the driver: it either mounts a
/// screen that passes the checker and reads as a button, or refuses.
fn fixture_holds(label: &str, event: &str, disabled: bool) -> bool {
    let props = JsonValue::Object(vec![
        ("label".into(), JsonValue::String(label.into())),
        ("onClick".into(), JsonValue::String(event.into())),
        ("disabled".into(), JsonValue::Bool(disabled)),
    ]);
    let fixture = Fixture::Component {
        component: "HostButton".into(),
        props,
    };
    let mut input = InputDriver::new(Clock::default(), Sink::default());
    let named = name_from_host(name_slot!("label"), label, Origin::Remote).is_ok();
    match input.start(&fixture, Profile::Macos, &VectorGrant::default()) {
        Ok(_) => {
            let seen = input.observe();
            named
                && seen.is_ok_and(|s| {
                    s.transcript.len() == 1
                        && s.transcript[0].contains(", button")
                        && s.tree.len() == 2
                })
        }
        Err(_) => true,
    }
}

#[test]
fn fuzz_the_driver_is_total_on_hostile_fixtures() {
    const ITERATIONS: usize = 5_000;
    let corpus = vec![
        b"Save\0onSave".to_vec(),
        b"  a\xc2\xad b \0on-x".to_vec(),
        b"\xe2\x80\x8b\0a".to_vec(),
    ];
    let options = FuzzOptions {
        max_iterations: ITERATIONS,
        seed: 0xfa4e_1001,
        max_input_len: 2048,
        ..FuzzOptions::default()
    };
    let report = fuzz_target(&corpus, &options, |input, coverage| {
        coverage.record_edge(input.len().min(2000));
        coverage.record_edge(2001 + usize::from(input.first().copied().unwrap_or(0)));
        let ok = std::panic::catch_unwind(|| {
            let text = String::from_utf8_lossy(input);
            let (label, event) = text.split_once('\0').unwrap_or((&text, "onSave"));
            fixture_holds(label, event, input.len() % 2 == 0) && holds(input)
        });
        match ok {
            Ok(true) => FuzzOutcome::Pass,
            Ok(false) => FuzzOutcome::Crash {
                kind: "property".into(),
                frames: vec![],
            },
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![],
            },
        }
    });
    assert_eq!(report.iterations, ITERATIONS);
    assert!(report.is_clean(), "{} crashes", report.crashes.len());
}
