//! VER18 section 3.8: the mod-3 counter as a golden test.
//!
//! ```text
//!   state  q1 q0 | D1=q0  D0=NOR(q1,q0) | next q1 q0
//!     0     0  0 |   0        1         |   0  1      (0 -> 1)
//!     1     0  1 |   1        0         |   1  0      (1 -> 2)
//!     2     1  0 |   0        0         |   0  0      (2 -> 0)
//!     3     1  1 |   1        0         |   1  0      (3 -> 2, unreachable)
//! ```
//! With `rst = 1` the next state is 0 from every state.

mod common;
use common::*;
use hnl_aig::import;
use hnl_flat::{read, Limits};

/// The spec's counter: flop 0 is q0 (id 4, D = NOR2(q1, q0) = id 6), flop 1
/// is q1 (id 5, D = BUF(q0) = id 7); both `DFF_R` with R = rst (id 3).
fn mod3_bytes() -> Vec<u8> {
    b"hnlf 1 mod3 2 2 1 2 2 2 2\n\
i clk 1\n\
i rst 1\n\
o q 2 4 5\n\
f DFF_R 6 2 3\n\
f DFF_R 7 2 3\n\
c NOR2 5 4\n\
c BUF 4\n\
n 4 q 0\n\
n 5 q 1\n\
end\n"
        .to_vec()
}

#[test]
fn the_counter_cuts_to_the_spec_formulas() {
    let net = read(&mod3_bytes(), &Limits::default()).unwrap();
    let cut = import(&net).unwrap();
    // i = [rst], s = [q0, q1]
    assert_eq!(
        (cut.i.len(), cut.s.len(), cut.d.len(), cut.o.len()),
        (1, 2, 2, 2)
    );
    assert_eq!(cut.i_ids, vec![3]);
    let w = |b: bool| if b { !0u64 } else { 0 };
    for state in 0..4u8 {
        let (q0, q1) = (state & 1 == 1, state >> 1 & 1 == 1);
        for rst in [false, true] {
            let st = cut.step64(&[w(rst)], &[w(q0), w(q1)]).unwrap();
            // d1 = !rst & q0_eff ; d0 = !rst & NOR(q1_eff, q0_eff), q_eff = !rst & q
            let (e0, e1) = (!rst & q0, !rst & q1);
            let d1 = !rst & e0;
            let d0 = !rst & !(e1 | e0);
            assert_eq!(st.d[0] & 1 == 1, d0, "state {state} rst {rst}: d0");
            assert_eq!(st.d[1] & 1 == 1, d1, "state {state} rst {rst}: d1");
            // outputs are q_eff
            assert_eq!((st.o[0] & 1 == 1, st.o[1] & 1 == 1), (e0, e1));
        }
    }
    // The table of section 3.8, with rst = 0, as the next *state number*.
    let next_of = |s: u8| -> u8 {
        let w = |b: bool| if b { !0u64 } else { 0 };
        let st = cut
            .step64(&[0], &[w(s & 1 == 1), w(s >> 1 & 1 == 1)])
            .unwrap();
        ((st.d[0] & 1) | (st.d[1] & 1) << 1) as u8
    };
    assert_eq!(
        [next_of(0), next_of(1), next_of(2), next_of(3)],
        [1, 2, 0, 2]
    );
    // Init-image: with rst = 1, d(s, i) = 0 for every s.
    for s in 0..4u8 {
        let st = cut
            .step64(&[!0], &[w(s & 1 == 1), w(s >> 1 & 1 == 1)])
            .unwrap();
        assert_eq!((st.d[0], st.d[1]), (0, 0), "reset image from state {s}");
    }
    // Inv(s) = !(q1 & q0) is inductive: from 0, 1, 2 the next state is not 3.
    for s in 0..3u8 {
        for rst in [false, true] {
            let st = cut
                .step64(&[w(rst)], &[w(s & 1 == 1), w(s >> 1 & 1 == 1)])
                .unwrap();
            assert!(st.d[0] & st.d[1] & 1 == 0, "state {s} rst {rst} reaches 3");
        }
    }
    // Symbols on flops resolve to the flop index.
    assert_eq!(hnl_aig::state_index(&net, "q", 0), Ok(0));
    assert_eq!(hnl_aig::state_index(&net, "q", 1), Ok(1));
    assert!(hnl_aig::state_index(&net, "q", 2).is_err());
}

#[test]
fn the_counter_agrees_with_the_reference_machine() {
    let net = read(&mod3_bytes(), &Limits::default()).unwrap();
    let cut = import(&net).unwrap();
    let mut rng = Rng::new(3);
    let probs = probs_by_name(&net, &cut);
    diff_machine(&net, &cut, &mut rng, 500, 64, &probs);
}
