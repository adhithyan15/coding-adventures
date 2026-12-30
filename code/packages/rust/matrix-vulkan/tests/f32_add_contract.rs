use std::{cell::RefCell, rc::Rc};

use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape, TensorId};
use matrix_vulkan::{
    AddDriver, CommandError, DriverError, F32AddDriver, F32AddError, F32AddExecutor, F32AddPlan,
    F32AffineDriver, F32AffineError, F32AffineExecutor, F32AffinePlan, FenceState, I32AddPlan,
    Readback,
};

const REJECTED: DriverError = DriverError::Call {
    operation: "injected dependency failure",
    code: -2,
};

fn graph(dtype: DType, shape: Shape) -> Graph {
    let mut builder = GraphBuilder::new();
    let left = builder.input(dtype, shape.clone());
    let right = builder.input(dtype, shape);
    let sum = builder.add(&left, &right);
    builder.output(&sum);
    builder.build().unwrap()
}

fn vector(words: u32) -> Graph {
    graph(DType::F32, Shape::from(&[words]))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Prepare,
    Submit,
    Wait,
    Readback,
}

#[derive(Default)]
struct State {
    events: Vec<&'static str>,
    failure: Option<(Stage, DriverError)>,
    timeout: bool,
    read_count: Option<usize>,
}

impl State {
    fn visit(&mut self, stage: Stage, label: &'static str) -> Result<(), DriverError> {
        self.events.push(label);
        if self.failure.is_some_and(|(at, _)| at == stage) {
            let (_, failure) = self.failure.take().unwrap();
            return Err(failure);
        }
        Ok(())
    }
}

struct Fake(Rc<RefCell<State>>);

struct Command {
    state: Rc<RefCell<State>>,
    result: [u8; 4],
}

impl Drop for Command {
    fn drop(&mut self) {
        self.state.borrow_mut().events.push("release");
    }
}

impl AddDriver for Fake {
    type Command = Command;

    fn prepare(&mut self, _: I32AddPlan, _: [&[u8]; 2]) -> Result<Command, DriverError> {
        panic!("F32 Add used the I32 preparation hook");
    }

    fn submit(&mut self, _: &mut Command) -> Result<(), DriverError> {
        self.0.borrow_mut().visit(Stage::Submit, "submit")
    }

    fn wait(&mut self, _: &mut Command, _: u64) -> Result<FenceState, DriverError> {
        let mut state = self.0.borrow_mut();
        state.visit(Stage::Wait, "wait")?;
        if std::mem::take(&mut state.timeout) {
            Ok(FenceState::Pending)
        } else {
            Ok(FenceState::Complete)
        }
    }

    fn readback(&mut self, command: &mut Command, out: &mut [u8]) -> Result<usize, DriverError> {
        out.copy_from_slice(&command.result);
        let mut state = self.0.borrow_mut();
        state.visit(Stage::Readback, "readback")?;
        Ok(state.read_count.unwrap_or(out.len()))
    }
}

impl F32AddDriver for Fake {
    fn prepare_f32_add(
        &mut self,
        plan: F32AddPlan,
        inputs: [&[u8]; 2],
    ) -> Result<Command, DriverError> {
        self.0
            .borrow_mut()
            .visit(Stage::Prepare, "prepare F32 Add")?;
        assert_eq!(plan.word_count(), 1);
        let [a, b] = inputs.map(|word| f32::from_le_bytes(word.try_into().unwrap()));
        Ok(Command {
            state: Rc::clone(&self.0),
            result: (a + b).to_le_bytes(),
        })
    }
}

impl F32AffineDriver for Fake {
    fn prepare_affine(
        &mut self,
        plan: F32AffinePlan,
        inputs: [&[u8]; 3],
    ) -> Result<Command, DriverError> {
        self.0
            .borrow_mut()
            .visit(Stage::Prepare, "prepare F32 Affine")?;
        assert_eq!(plan.word_count(), 1);
        let [sample, coefficient, intercept] =
            inputs.map(|word| f32::from_le_bytes(word.try_into().unwrap()));
        let scaled = sample * coefficient;
        Ok(Command {
            state: Rc::clone(&self.0),
            result: (scaled + intercept).to_le_bytes(),
        })
    }
}

fn harness() -> (Rc<RefCell<State>>, F32AddExecutor<Fake>, F32AddPlan) {
    let state = Rc::new(RefCell::new(State::default()));
    let executor = F32AddExecutor::new(Fake(Rc::clone(&state)));
    (state, executor, F32AddPlan::from_graph(&vector(1)).unwrap())
}

const FIRST: [u8; 4] = 1.5f32.to_le_bytes();
const SECOND: [u8; 4] = 0.25f32.to_le_bytes();
const INPUTS: [&[u8]; 2] = [&FIRST, &SECOND];

#[test]
fn add_plan_requires_f32_equal_vector_declarations_and_exact_payloads() {
    let plan = F32AddPlan::from_graph(&vector(65_536)).unwrap();
    assert_eq!(plan.word_count(), 65_536);
    assert_eq!(plan.byte_len(), 262_144);
    let mut wrong_operator = vector(2);
    wrong_operator.ops[0] = Op::Mul {
        lhs: TensorId(0),
        rhs: TensorId(1),
        output: TensorId(2),
    };
    let mut mismatch = vector(2);
    mismatch.tensors[1].shape = Shape::from(&[1, 2]);
    let mut forged_output = vector(2);
    forged_output.outputs[0] = TensorId(0);
    for bad in [
        wrong_operator,
        mismatch,
        forged_output,
        vector(0),
        vector(65_537),
        graph(DType::I32, Shape::from(&[2])),
        graph(DType::F32, Shape::from(&[1, 2])),
    ] {
        assert_eq!(F32AddPlan::from_graph(&bad), Err(F32AddError::InvalidGraph));
    }
    let (calls, mut executor, plan) = harness();
    assert_eq!(
        executor.submit(plan, [&FIRST, &[0; 5]]),
        Err(F32AddError::Command(CommandError::InputLength {
            input: 1,
            expected: 4,
            actual: 5
        }))
    );
    assert!(calls.borrow().events.is_empty());
}

#[test]
fn rejected_stages_and_device_loss_publish_nothing_and_release_as_appropriate() {
    type StageError = fn(DriverError) -> CommandError;
    let stages: [(Stage, StageError); 4] = [
        (Stage::Prepare, CommandError::Prepare),
        (Stage::Submit, CommandError::Submit),
        (Stage::Wait, CommandError::Wait),
        (Stage::Readback, CommandError::Readback),
    ];
    for (stage, expected) in stages {
        for failure in [REJECTED, DriverError::DeviceLost] {
            let (calls, mut executor, plan) = harness();
            calls.borrow_mut().failure = Some((stage, failure));
            let result = executor
                .submit(plan, INPUTS)
                .and_then(|()| executor.wait(0));
            assert_eq!(result, Err(F32AddError::Command(expected(failure))));
            let retains = stage == Stage::Wait && failure == REJECTED;
            let prepared = stage != Stage::Prepare;
            assert_eq!(
                calls.borrow().events.contains(&"release"),
                prepared && !retains
            );
            if failure == DriverError::DeviceLost {
                assert_eq!(
                    executor.submit(plan, INPUTS),
                    Err(F32AddError::Command(CommandError::Retired))
                );
            } else {
                if !retains {
                    executor.submit(plan, INPUTS).unwrap();
                }
                assert_eq!(
                    executor.wait(0),
                    Ok(Readback::Complete(1.75f32.to_le_bytes().to_vec()))
                );
                assert_eq!(
                    executor.wait(0),
                    Err(F32AddError::Command(CommandError::Idle))
                );
            }
        }
    }
}

#[test]
fn busy_timeout_and_mismatched_readback_keep_the_single_command_boundary() {
    let (calls, mut executor, plan) = harness();
    for reported in [3, 5] {
        calls.borrow_mut().timeout = true;
        calls.borrow_mut().read_count = Some(reported);
        executor.submit(plan, INPUTS).unwrap();
        assert_eq!(executor.wait(0), Ok(Readback::Pending));
        assert_eq!(
            executor.submit(plan, INPUTS),
            Err(F32AddError::Command(CommandError::Busy))
        );
        assert_eq!(
            executor.wait(0),
            Err(F32AddError::Command(CommandError::ReadbackLength {
                expected: 4,
                actual: reported
            }))
        );
        assert_eq!(calls.borrow().events.last(), Some(&"release"));
    }
    calls.borrow_mut().read_count = None;
    executor.submit(plan, INPUTS).unwrap();
    assert_eq!(
        executor.wait(0),
        Ok(Readback::Complete(1.75f32.to_le_bytes().to_vec()))
    );
}

fn affine(words: u32) -> Graph {
    let mut builder = GraphBuilder::new();
    let shape = Shape::from(&[words]);
    let sample = builder.input(DType::F32, shape.clone());
    let coefficient = builder.input(DType::F32, shape.clone());
    let intercept = builder.input(DType::F32, shape);
    let scaled = builder.mul(&sample, &coefficient);
    let prediction = builder.add(&scaled, &intercept);
    builder.output(&prediction);
    builder.build().unwrap()
}

#[test]
fn affine_validates_all_declarations_and_payloads_before_recording() {
    assert_eq!(
        F32AffinePlan::from_graph(&affine(65_536))
            .unwrap()
            .byte_len(),
        262_144
    );
    for malformed in [
        affine(0),
        affine(65_537),
        {
            let mut graph = affine(3);
            graph.outputs.push(TensorId(3));
            graph
        },
        {
            let mut graph = affine(3);
            graph.inputs[2].shape = Shape::from(&[1, 3]);
            graph
        },
        {
            let mut graph = affine(3);
            graph.ops[1] = Op::Add {
                lhs: TensorId(0),
                rhs: TensorId(2),
                output: TensorId(4),
            };
            graph
        },
    ] {
        assert_eq!(
            F32AffinePlan::from_graph(&malformed),
            Err(F32AffineError::InvalidGraph)
        );
    }
    let calls = Rc::new(RefCell::new(State::default()));
    let mut executor = F32AffineExecutor::new(Fake(Rc::clone(&calls)));
    let plan = F32AffinePlan::from_graph(&affine(1)).unwrap();
    for index in 0..3 {
        let mut inputs: [&[u8]; 3] = [&FIRST, &SECOND, &FIRST];
        inputs[index] = &[0; 3];
        assert_eq!(
            executor.submit(plan, inputs),
            Err(F32AffineError::Command(CommandError::InputLength {
                input: index,
                expected: 4,
                actual: 3
            }))
        );
    }
    assert!(calls.borrow().events.is_empty());
}

#[test]
fn affine_reuses_pending_and_retired_command_rules() {
    let calls = Rc::new(RefCell::new(State::default()));
    let mut executor = F32AffineExecutor::new(Fake(Rc::clone(&calls)));
    let plan = F32AffinePlan::from_graph(&affine(1)).unwrap();
    let inputs: [&[u8]; 3] = [&FIRST, &SECOND, &FIRST];
    calls.borrow_mut().failure = Some((Stage::Prepare, REJECTED));
    assert_eq!(
        executor.submit(plan, inputs),
        Err(F32AffineError::Command(CommandError::Prepare(REJECTED)))
    );
    assert_eq!(calls.borrow().events, ["prepare F32 Affine"]);
    calls.borrow_mut().timeout = true;
    executor.submit(plan, inputs).unwrap();
    assert_eq!(executor.wait(0), Ok(Readback::Pending));
    assert_eq!(
        executor.submit(plan, inputs),
        Err(F32AffineError::Command(CommandError::Busy))
    );
    assert_eq!(
        executor.wait(0),
        Ok(Readback::Complete(1.875f32.to_le_bytes().to_vec()))
    );
    executor.submit(plan, inputs).unwrap();
    calls.borrow_mut().failure = Some((Stage::Wait, DriverError::DeviceLost));
    assert_eq!(
        executor.wait(0),
        Err(F32AffineError::Command(CommandError::Wait(
            DriverError::DeviceLost
        )))
    );
    assert_eq!(calls.borrow().events.last(), Some(&"release"));
    assert_eq!(
        executor.submit(plan, inputs),
        Err(F32AffineError::Command(CommandError::Retired))
    );
}
