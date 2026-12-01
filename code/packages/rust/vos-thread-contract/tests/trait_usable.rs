//! Prove that an unrelated crate can name and implement the contract trait.

use vos_thread_contract::{Config, Reply, RunTarget, ThreadTable};

struct Example;

impl ThreadTable for Example {
    type State = (u8, u8);

    const T: u8 = 2;

    fn init(_cfg: Config) -> Self::State {
        (0, 0)
    }

    fn create(state: Self::State, _id: u8) -> (Reply, Self::State) {
        (Reply::InvalidTransition, state)
    }

    fn exit(state: Self::State, _id: u8) -> (Reply, Self::State) {
        (Reply::InvalidTransition, state)
    }

    fn block(state: Self::State, _id: u8) -> (Reply, Self::State) {
        (Reply::InvalidTransition, state)
    }

    fn unblock(state: Self::State, _id: u8) -> (Reply, Self::State) {
        (Reply::InvalidTransition, state)
    }

    fn run(state: Self::State, _target: RunTarget) -> (Reply, Self::State) {
        (Reply::Unchanged, state)
    }
}

#[test]
fn external_code_can_implement_the_trait() {
    assert_eq!(Example::T, 2);
    let config = Config {
        high0: false,
        tag0: false,
        tag1: true,
    };
    let state = Example::init(config);
    assert_eq!(
        Example::create(state, 0),
        (Reply::InvalidTransition, (0, 0))
    );
    assert_eq!(
        Example::run(state, RunTarget::NoSlot),
        (Reply::Unchanged, (0, 0))
    );
}
