//! Plain reference-model tests for the public UART driver trait.
//!
//! The state fields are private, so the tests observe behavior only through
//! the public operations, checked against an independent queue model. Test
//! setup uses only public operations.

use vos_uart_contract::{GetReply, PutReply, RxReply, Uart, UartCmd};
use vos_uart_poll::{PollState, UartPoll};

type U = UartPoll;

/// The independent model: two optional bytes plus the sticky flag.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
struct Model {
    tx: Option<u8>,
    rx: Option<u8>,
    overrun: bool,
}

fn check(state: PollState, model: &Model, byte: u8) {
    // put the byte, drain it, expect it back on the wire.
    let (r, s1) = U::put(state, byte);
    if model.tx.is_some() {
        assert_eq!(r, PutReply::TxFull);
    } else {
        assert_eq!(r, PutReply::Accepted);
        let (c, s2) = U::on_tx_ready(s1);
        assert_eq!(c, UartCmd::Emit(byte));
        let (g, _) = U::get(s2);
        assert_eq!(g, GetReply::RxEmpty);
    }
    // receive the byte, expect it back from get.
    let (r, s3) = U::on_rx(state, byte);
    if model.rx.is_some() {
        assert_eq!(r, RxReply::RxOverrun);
    } else {
        assert_eq!(r, RxReply::RxAccepted);
        let (g, _) = U::get(s3);
        assert_eq!(g, GetReply::Got(byte));
    }
}

#[test]
fn public_behavior_matches_the_queue_model() {
    let s = U::init();
    let m = Model::default();
    for byte in [0u8, 1, 2, 3] {
        check(s, &m, byte);
    }
    // Full TX refuses; the state is unchanged.
    let (r, s1) = U::put(s, 1);
    assert_eq!(r, PutReply::Accepted);
    let (r, s2) = U::put(s1, 2);
    assert_eq!(r, PutReply::TxFull);
    let (c, _) = U::on_tx_ready(s2);
    assert_eq!(c, UartCmd::Emit(1));
    // Out-of-alphabet bytes are refused with no change.
    let (r, s3) = U::put(s, 4);
    assert_eq!(r, PutReply::OutOfRange);
    let (c, _) = U::on_tx_ready(s3);
    assert_eq!(c, UartCmd::NoEmit);
}
