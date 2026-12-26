//! A table row that cancels, torn after the cancel: the table must still be in
//! the row's old state, so that the redelivered input takes the row again
//! (EM-P17 for [`TableMachine`]).

use std::panic::{catch_unwind, AssertUnwindSafe};

use effect_machine::{
    run_blocking, Driver, EffectId, End, Lapsed, Machine, Outbox, TableData, TableMachine, Timed,
};
use mono_clock::Ticks;
use state_machine::table::{ErrorOf, Row, Symbol, Table, TableSpec};

macro_rules! names {
    ($name:ident { $($v:ident),+ }) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum $name { $($v),+ }
        impl Symbol for $name {
            const ALL: &'static [Self] = &[$($name::$v),+];
            fn name(self) -> &'static str {
                match self { $($name::$v => stringify!($v)),+ }
            }
        }
    };
}
names!(State {
    Idle,
    Sending,
    Stopped
});
names!(On {
    Start,
    Timeout,
    Other
});
names!(Act { Send, Stop });
names!(Check { Never });

const TABLE: Table<State, On, Check, Act> = Table {
    name: "send",
    initial: State::Idle,
    final_states: &[],
    rows: &[
        Row {
            from: State::Idle,
            on: On::Start,
            guard: None,
            to: State::Sending,
            effects: &[Act::Send],
        },
        Row {
            from: State::Sending,
            on: On::Timeout,
            guard: None,
            to: State::Stopped,
            effects: &[Act::Stop],
        },
        // A report about something the torn step queued also stops the job.
        Row {
            from: State::Sending,
            on: On::Other,
            guard: None,
            to: State::Stopped,
            effects: &[],
        },
    ],
    refusals: &[],
};

struct Send;
impl TableSpec for Send {
    type State = State;
    type Event = On;
    type Guard = Check;
    type Effect = Act;
    const TABLE: &'static Table<State, On, Check, Act> = &TABLE;
}

struct Chunk(u32);
impl Timed for Chunk {
    fn deadline(&self) -> Ticks {
        Ticks(u64::MAX)
    }
}

enum Input {
    Start,
    Timer,
    Other,
}

#[derive(Default)]
struct Job {
    now: u64,
    second: Option<EffectId>,
    /// The stopping step unwinds this many times, after its cancel.
    tears: u32,
    /// It also queues something before it unwinds.
    queues: bool,
}

impl TableData<Send> for Job {
    type Input = Input;
    type Effect = Chunk;
    type Event = ();

    fn arrived(&mut self, _: &Input, now: Ticks) {
        self.now = now.0;
    }
    fn lapsed(_: Lapsed<Input>) -> Input {
        Input::Other
    }
    fn event(input: &Input) -> On {
        match input {
            Input::Start => On::Start,
            Input::Timer => On::Timeout,
            Input::Other => On::Other,
        }
    }
    fn guard(_: Check) -> fn(&Self, &Input) -> bool {
        |_, _| false
    }
    fn effect(name: Act) -> fn(&mut Self, &Input, &mut Outbox<Chunk, ()>) {
        match name {
            Act::Send => |job, _, out| {
                out.effect(Chunk(1));
                job.second = Some(out.effect(Chunk(2)));
                out.wake_at(Ticks(job.now));
            },
            Act::Stop => |job, _, out| {
                out.cancel(job.second.expect("queued"));
                if job.queues {
                    out.effect(Chunk(3));
                }
                if job.tears > 0 {
                    job.tears -= 1;
                    panic!("injected: after the cancel");
                }
            },
        }
    }
    fn rejected(&mut self, _: ErrorOf<Send>, _: &Input, _: &mut Outbox<Chunk, ()>) {}
}

#[derive(Default)]
struct Press(Vec<u32>);

impl Driver<TableMachine<Send, Job>> for Press {
    fn now(&mut self) -> Ticks {
        Ticks(1)
    }
    fn perform(&mut self, _: EffectId, chunk: Chunk) -> Input {
        self.0.push(chunk.0);
        Input::Other
    }
    fn wait_until(&mut self, _: Ticks) -> Input {
        Input::Timer
    }
    fn event(&mut self, _: &()) {}
}

#[test]
fn a_torn_row_that_cancelled_is_taken_again() {
    for (tears, queues) in [(1, false), (3, false), (1, true), (3, true)] {
        let job = Job {
            tears,
            queues,
            ..Job::default()
        };
        let mut machine = TableMachine::<Send, _>::new(job);
        machine.set_trace_limit(8);
        let (mut press, mut out) = (Press::default(), Outbox::new());
        let mut first = Some(Input::Start);
        run_blocking(&mut machine, &mut press, &mut out, &mut first, 1);
        loop {
            let end = catch_unwind(AssertUnwindSafe(|| {
                run_blocking(&mut machine, &mut press, &mut out, &mut None, 20)
            }));
            match end {
                Ok(end) => {
                    assert_eq!(end, End::Idle);
                    break;
                }
                // Torn: the table has not moved.
                Err(_) => assert_eq!(machine.state(), State::Sending),
            }
        }
        assert_eq!(machine.state(), State::Stopped);
        // Start and the one stop that committed; no torn attempt is traced.
        assert_eq!(machine.run().trace().count(), 2);
        // The second chunk is never sent. Chunk 3 is what the committed stop
        // queued, when it queues one.
        let sent: &[u32] = if queues { &[1, 3] } else { &[1] };
        let mut got = press.0.clone();
        got.sort_unstable();
        assert_eq!(got, sent, "tears={tears} queues={queues}");
    }
}

/// Guards are asked once per step: an effect may change what its own guard
/// reads, and a second asking would then take another row.
#[test]
fn a_row_whose_effect_changes_its_guards_answer_is_still_the_row_taken() {
    names!(Phase {
        Waiting,
        Tried,
        Dead
    });
    names!(Go { Go });
    names!(Count { Up });
    names!(Left { Left });
    const COUNTING: Table<Phase, Go, Left, Count> = Table {
        name: "count",
        initial: Phase::Waiting,
        final_states: &[],
        rows: &[
            Row {
                from: Phase::Waiting,
                on: Go::Go,
                guard: Some(Left::Left),
                to: Phase::Tried,
                effects: &[Count::Up],
            },
            Row {
                from: Phase::Waiting,
                on: Go::Go,
                guard: None,
                to: Phase::Dead,
                effects: &[],
            },
        ],
        refusals: &[],
    };
    struct Counting;
    impl TableSpec for Counting {
        type State = Phase;
        type Event = Go;
        type Guard = Left;
        type Effect = Count;
        const TABLE: &'static Table<Phase, Go, Left, Count> = &COUNTING;
    }
    struct Attempts(u32);
    impl TableData<Counting> for Attempts {
        type Input = ();
        type Effect = Chunk;
        type Event = ();
        fn lapsed(_: Lapsed<()>) {}
        fn event((): &()) -> Go {
            Go::Go
        }
        fn guard(_: Left) -> fn(&Self, &()) -> bool {
            |attempts, ()| attempts.0 < 1
        }
        fn effect(_: Count) -> fn(&mut Self, &(), &mut Outbox<Chunk, ()>) {
            |attempts, (), _| attempts.0 += 1
        }
        fn rejected(&mut self, _: ErrorOf<Counting>, (): &(), _: &mut Outbox<Chunk, ()>) {}
    }
    let mut machine = TableMachine::<Counting, _>::new(Attempts(0));
    machine.set_trace_limit(4);
    machine.handle((), Ticks(0), &mut Outbox::new());
    assert_eq!((machine.state(), machine.data().0), (Phase::Tried, 1));
    let traced: Vec<Phase> = machine.run().trace().map(|step| step.to).collect();
    assert_eq!(traced, [Phase::Tried]);
}

/// A shell calls `handle` itself, so no [`run_blocking`] sorts out a torn
/// step. The machine does: what the torn call queued is withdrawn before the
/// input is handled again, so it is not queued twice.
#[test]
fn a_torn_step_driven_by_hand_does_not_queue_twice() {
    let job = Job {
        tears: 2,
        queues: true,
        ..Job::default()
    };
    let mut machine = TableMachine::<Send, _>::new(job);
    let mut out = Outbox::new();
    // Something queued and not yet taken by the shell stays.
    machine.handle(Input::Start, Ticks(1), &mut out);
    for _ in 0..2 {
        let died = catch_unwind(AssertUnwindSafe(|| {
            machine.handle(Input::Timer, Ticks(1), &mut out)
        }));
        assert!(died.is_err());
    }
    machine.handle(Input::Timer, Ticks(1), &mut out);
    let sent: Vec<u32> = out.take_effects().into_iter().map(|(_, c)| c.0).collect();
    // Chunk 1 from the start, chunk 3 once.
    assert_eq!(sent, [1, 3]);
    // Each effect that left the queue unsent is owed its one report: chunk 2,
    // cancelled, and the two withdrawn writes.
    assert_eq!(out.owed_reports(), 3);
    assert_eq!(machine.state(), State::Stopped);
}
