//! A minimal implementation proves the public contract trait can be named and
//! implemented by an independent crate. Behavioral obligations live in Warrant.

use vos_pool_contract::{Alloc, Free, Pool};

struct Example;

impl Pool for Example {
    type State = u8;

    const B: u8 = 8;

    fn init() -> Self::State {
        0
    }

    fn alloc(state: Self::State) -> (Alloc, Self::State) {
        (Alloc::Empty, state)
    }

    fn free(state: Self::State, _id: u8) -> (Free, Self::State) {
        (Free::Unchanged, state)
    }
}

#[test]
fn external_code_can_implement_the_trait() {
    assert_eq!(Example::B, 8);
    let state = Example::init();
    assert_eq!(Example::alloc(state), (Alloc::Empty, 0));
    assert_eq!(Example::free(state, 0), (Free::Unchanged, 0));
}
