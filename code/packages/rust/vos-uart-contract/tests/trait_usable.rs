//! Prove that an unrelated crate can name and implement the contract trait.

use vos_uart_contract::{GetReply, PutReply, RxReply, Uart, UartCmd};

struct Example;

impl Uart for Example {
    type State = (u8, u8);

    fn init() -> Self::State {
        (0, 0)
    }

    fn put(state: Self::State, _byte: u8) -> (PutReply, Self::State) {
        (PutReply::TxFull, state)
    }

    fn on_tx_ready(state: Self::State) -> (UartCmd, Self::State) {
        (UartCmd::NoEmit, state)
    }

    fn on_rx(state: Self::State, _byte: u8) -> (RxReply, Self::State) {
        (RxReply::RxOverrun, state)
    }

    fn get(state: Self::State) -> (GetReply, Self::State) {
        (GetReply::RxEmpty, state)
    }
}

#[test]
fn the_trait_is_usable() {
    let s = Example::init();
    assert_eq!(Example::put(s, 0), (PutReply::TxFull, s));
    assert_eq!(Example::on_tx_ready(s), (UartCmd::NoEmit, s));
    assert_eq!(Example::get(s), (GetReply::RxEmpty, s));
}
