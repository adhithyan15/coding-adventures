//! Fail closed: a document the reader does not understand is an error, never a pass. And the
//! reason P9 cannot be stated in Warrant today, pinned so it is noticed when it changes.

use hw_proof::{BvDomain, Concrete, Lanes, Replay};
use ingotg1_warrant::backend::DomainBackend;
use ingotg1_warrant::document::{
    interpret_init, interpret_step, lower_init, lower_step, with_document, DOCUMENT,
};
use ingotg1_warrant::layout::{INPUTS, INPUT_BITS, STATE, STATE_BITS};
use ingotg1_warrant::prove_machine;
use ingotg1_warrant::rust_model::rust_step;
use ingotg1_warrant::system::WarrantSystem;
use warrant_bitblast::Backend;

fn zeros(d: &mut Concrete, fields: &[(&str, usize)]) -> Vec<Lanes> {
    fields.iter().map(|&(_, w)| d.constant(w, 0)).collect()
}

/// Lower `source`'s step and init on zeros; the error text of the first failure.
fn lower_error(source: &str) -> String {
    let mut d = Concrete::new();
    let s = zeros(&mut d, &STATE);
    let e = zeros(&mut d, &INPUTS);
    lower_step(&mut d, source, &s, &e)
        .and_then(|_| lower_init(&mut d, source, &s))
        .expect_err("the document must be refused")
}

fn edit(from: &str, to: &str) -> String {
    assert!(DOCUMENT.contains(from), "{from}");
    DOCUMENT.replacen(from, to, 1)
}

#[test]
fn the_widths_add_up() {
    let sum = |f: &[(&str, usize)]| f.iter().map(|x| x.1).sum::<usize>();
    assert_eq!((sum(&STATE), sum(&INPUTS)), (STATE_BITS, INPUT_BITS));
}

#[test]
fn a_document_that_is_not_warrant_is_refused() {
    assert!(lower_error("not a document").contains("does not parse"));
    let ill_typed = "warrant t v1 profile machine\n  model m(x: Bits<8>) -> Bool = x\n";
    assert!(
        lower_error(ill_typed).contains("W03"),
        "{}",
        lower_error(ill_typed)
    );
    assert!(with_document("\0", |_, _| Ok(())).is_err());
}

#[test]
fn a_missing_machine_or_row_is_refused() {
    let no_machine = DOCUMENT.split("  machine LaneMachine:").next().unwrap();
    assert!(lower_error(no_machine).contains("no machine"));
    let other = edit("machine LaneMachine:", "machine Other:");
    assert!(lower_error(&other).contains("no machine"));
    assert!(interpret_step(&other, &[0; 8], &[0; 6]).is_err());
    assert!(interpret_init(&other, &[0; 8]).is_err());
}

#[test]
fn records_that_differ_from_the_bit_layout_are_refused() {
    // Renaming the field everywhere keeps the document well typed.
    let renamed = DOCUMENT.replace("lane_id", "lane_no");
    assert!(lower_error(&renamed).contains("expected"));
}

#[test]
fn a_step_that_is_not_plain_wiring_is_refused() {
    let next_done = "next_done(s.done, e.byte, e.t)))";
    for (bad, why) in [
        // an argument computed in the step itself
        (
            "next_done(s.done, e.byte, bits<4>(0))))",
            "not a record field",
        ),
        // a call of a built-in is not a model of the document
        ("bit_not(s.done)))", "bit_not"),
    ] {
        let source = edit(next_done, bad);
        let got = lower_error(&source);
        assert!(got.contains(why), "{bad}: {got}");
    }
    // the whole body is not a constructor
    let body_is_a_call = edit(
        "-> LaneState = (\n    LaneState(",
        "-> LaneState = (\n    id_state(",
    );
    let body_is_a_call = body_is_a_call.replacen(
        "  model lane_step(",
        "  model id_state(a: Bits<8>, b: Bits<8>, c: Bits<8>, d: Bits<8>, e: Bits<1>, f: Bits<6>, g: Bits<6>, h: Bits<1>) -> LaneState = LaneState(a, b, c, d, e, f, g, h)\n\n  model lane_step(",
        1,
    );
    assert!(lower_error(&body_is_a_call).contains("step must be"));
}

#[test]
fn an_init_that_is_not_a_scalar_call_is_refused() {
    let source = edit(
        "lane_init(s: LaneState) -> Bool = all_zero(s.r0, s.r1, s.r2, s.r3, s.moff, s.c, s.d, s.done)",
        "lane_init(s: LaneState) -> Bool = s.moff == bits<1>(0)",
    );
    assert!(lower_error(&source).contains("call"));
}

#[test]
fn wrong_numbers_of_values_are_refused() {
    let mut d = Concrete::new();
    let s = zeros(&mut d, &STATE);
    let e = zeros(&mut d, &INPUTS);
    assert!(lower_step(&mut d, DOCUMENT, &s[..7], &e).is_err());
    assert!(lower_step(&mut d, DOCUMENT, &s, &e[..5]).is_err());
    assert!(rust_step(&mut d, &s[..7], &e).is_err());
    let narrow = vec![d.constant(1, 0); 8];
    assert!(rust_step(&mut d, &narrow, &e).is_err());
}

#[test]
fn the_replay_refuses_a_state_of_the_wrong_width() {
    let system = WarrantSystem::new(DOCUMENT).unwrap();
    assert!(system.run(&[false; 3], &[]).is_err());
    assert!(system.init(&[false; STATE_BITS]).unwrap());
    assert!(WarrantSystem::new("nonsense").is_err());
    assert!(prove_machine("nonsense").is_err());
}

#[test]
fn the_backend_reports_the_width_of_what_it_holds() {
    let mut d = Concrete::new();
    let mut b = DomainBackend::new(&mut d);
    let v = b.constant(5, 3);
    assert_eq!(b.width(&v), 5);
    let w = b.xor(&v, &v);
    assert_eq!(b.width(&w), 5);
}

#[test]
fn a_missing_record_and_a_wrong_state_record_are_refused() {
    let renamed = DOCUMENT.replace("LaneState", "Other");
    assert!(lower_error(&renamed).contains("no record"));
    assert!(interpret_step(&renamed, &[0; 8], &[0; 6]).is_err());
    let renamed_input = DOCUMENT.replace("LaneIn", "Other");
    assert!(lower_error(&renamed_input).contains("no record"));
}

/// **Why P9 is `pending`.** GPU00 writes it `refines(ig1_lane, lane_machine, ..)` with a
/// netlist as the implementation. In Warrant v1 `impl` must be a `machine`; the word
/// `netlist` is reserved until #20812 and refused. When this test starts failing, the netlist
/// binding has arrived and P9 can be stated.
#[test]
fn warrant_cannot_yet_state_a_refinement_of_a_netlist() {
    let source = format!(
        "{DOCUMENT}\n  refines Lane:\n    impl netlist ig1_lane\n    spec LaneMachine\n    abs lane_abs\n    steps 1\n"
    );
    let why = with_document(&source, |_, _| Ok(())).expect_err("netlist impl is reserved");
    assert!(why.contains("W0816"), "{why}");
}
