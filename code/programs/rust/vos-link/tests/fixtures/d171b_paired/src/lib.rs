#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub live: bool,
    pub code: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    pub live: bool,
    pub code: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CfgB {
    pub value: u8,
}

pub struct Fixture;

pub trait Stepper {
    type State;
    const B: u8;

    fn init(cfg: u8) -> Self::State;
    fn advance(state: Self::State, mode: u8) -> (u8, Self::State);
}

impl Stepper for Fixture {
    type State = State;
    const B: u8 = 8;

    fn init(cfg: u8) -> State {
        State {
            live: cfg == 0,
            code: cfg,
        }
    }

    fn advance(state: State, mode: u8) -> (u8, State) {
        (
            0,
            State {
                live: state.live,
                code: mode,
            },
        )
    }
}

pub fn vos_ghost_init(cfg: u8) -> Image {
    let State { live, code } = <Fixture as Stepper>::init(cfg);
    Image { live, code }
}

pub fn vos_ghost_advance(s: Image, mode: u8) -> (u8, Image) {
    let (answer, State { live, code }) = <Fixture as Stepper>::advance(
        State {
            live: s.live,
            code: s.code,
        },
        mode,
    );
    (answer, Image { live, code })
}

pub fn vos_ghost_cfg_b() -> CfgB {
    CfgB {
        value: <Fixture as Stepper>::B,
    }
}
