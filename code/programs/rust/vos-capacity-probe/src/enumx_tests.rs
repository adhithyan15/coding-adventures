use super::*;
use crate::row::{Knob, Kv};

fn spec(exp: &str, knob: Knob) -> RowSpec {
    RowSpec {
        experiment: exp.into(),
        knob,
        mode: "enum".into(),
        seed: 1,
        seeds: 5,
        tier: "quick".into(),
    }
}

#[test]
fn the_real_scheduler_harness_runs_and_its_control_is_caught() {
    let knob = Knob::of(&[
        ("claim", Kv::S("dispatch_policy".into())),
        ("fixture", Kv::S("vos-sched-fp-bitmap".into())),
        ("binders", Kv::I(256)),
    ]);
    let r = e1_row(&spec("E1", knob));
    assert_eq!(r.result, "pass", "{}", r.note);
    assert_eq!(r.metric("cases"), Some(256.0));
    assert!(r.control.ok(), "{:?}", r.control);
}

#[test]
fn every_fixture_claim_runs_with_the_published_binder_product() {
    for (claim, fixture, binders, _) in E1_KNOBS {
        if *fixture == "refusal" {
            continue;
        }
        let knob = Knob::of(&[
            ("claim", Kv::S(claim.to_string())),
            ("fixture", Kv::S(fixture.to_string())),
            ("binders", Kv::I(*binders)),
        ]);
        let r = e1_row(&spec("E1", knob));
        assert_eq!(r.result, "pass", "{claim}: {}", r.note);
        assert!(r.control.ok(), "{claim}: {:?}", r.control);
        assert_eq!(
            r.metric("cases").unwrap() as i64 + r.metric("discarded").unwrap() as i64,
            *binders,
            "{claim}"
        );
    }
}

#[test]
fn an_unknown_claim_is_reported_not_run() {
    let knob = Knob::of(&[
        ("claim", Kv::S("nope".into())),
        ("fixture", Kv::S("vos-probe-ready".into())),
        ("binders", Kv::I(1)),
    ]);
    let r = e1_row(&spec("E1", knob));
    assert_eq!(r.result, "crashed");
    assert!(r.note.contains("no claim"));
}

#[test]
fn n_eleven_is_refused_with_w0706_and_n_ten_is_the_control() {
    let knob = Knob::of(&[
        ("claim", Kv::S("insert_n11".into())),
        ("fixture", Kv::S("refusal".into())),
        ("binders", Kv::I(524_288)),
    ]);
    let r = e1_row(&spec("E1", knob));
    assert_eq!(r.result, "refused", "{}", r.note);
    assert!(r.note.contains("W0706"));
    assert!(r.control.ok());
    assert_eq!(r.metric("control_binder_product"), Some(262_144.0));
    // A mismatched expectation is not silently accepted.
    let knob = Knob::of(&[
        ("claim", Kv::S("insert_n11".into())),
        ("fixture", Kv::S("refusal".into())),
        ("binders", Kv::I(1)),
    ]);
    assert_eq!(e1_row(&spec("E1", knob)).result, "crashed");
}

#[test]
fn e2_one_byte_binders_enumerate_all_256_values() {
    // The closed form 4 + 3W would say 7 values; the generator's domain for Bytes<1> is 256.
    let two = e2_row(&spec(
        "E2",
        Knob::of(&[("width", Kv::I(1)), ("binders", Kv::I(2))]),
    ));
    assert_eq!(
        (two.result.as_str(), two.metric("binder_product")),
        ("pass", Some(65_536.0)),
        "{}",
        two.note
    );
    let three = e2_row(&spec(
        "E2",
        Knob::of(&[("width", Kv::I(1)), ("binders", Kv::I(3))]),
    ));
    assert_eq!(three.result, "refused", "{}", three.note);
    assert_eq!(three.metric("binder_product"), Some(16_777_216.0));
}

#[test]
fn e2_accepts_what_fits_and_refuses_what_does_not() {
    let fits = e2_row(&spec(
        "E2",
        Knob::of(&[("width", Kv::I(8)), ("binders", Kv::I(2))]),
    ));
    assert_eq!(fits.result, "pass", "{}", fits.note);
    assert_eq!(fits.metric("binder_product"), Some(784.0));
    assert_eq!(fits.metric("enumerated"), Some(784.0));
    assert!(fits.control.ok());
    let over = e2_row(&spec(
        "E2",
        Knob::of(&[("width", Kv::I(256)), ("binders", Kv::I(2))]),
    ));
    assert_eq!(over.result, "refused");
    assert!(
        over.note.contains("W0706") && over.note.contains("case budget"),
        "{}",
        over.note
    );
    let wide = e2_row(&spec(
        "E2",
        Knob::of(&[("width", Kv::I(4096)), ("binders", Kv::I(1))]),
    ));
    assert_eq!(wide.result, "pass", "{}", wide.note);
    assert!(wide.metric("domain_bytes").unwrap() < 64.0 * 1024.0 * 1024.0);
}

#[test]
fn a_document_that_does_not_parse_is_an_error_not_a_panic() {
    assert!(account("not a warrant document", false).is_err());
    assert!(account("warrant t v1\n  model m() -> U8 = 1u8\n", false).is_err());
}
