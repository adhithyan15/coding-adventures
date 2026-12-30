use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape, TensorId};
use matrix_vulkan::{
    AddDriver, AddError, DriverError, FenceState, I32AddExecutor, I32AddPlan, Readback,
};

fn graph(words: u32) -> Graph {
    let mut builder = GraphBuilder::new();
    let shape = Shape::from(&[words]);
    let lhs = builder.input(DType::I32, shape.clone());
    let rhs = builder.input(DType::I32, shape);
    let output = builder.add(&lhs, &rhs);
    builder.output(&output);
    builder.build().unwrap()
}

fn bytes(values: &[i32]) -> Vec<u8> {
    values.iter().flat_map(|word| word.to_le_bytes()).collect()
}

const REJECTED: DriverError = DriverError::Call {
    operation: "injected fault",
    code: -2,
};

#[derive(Default)]
struct Calls {
    events: Vec<&'static str>,
    prepare_error: Option<DriverError>,
    submit_error: Option<DriverError>,
    waits: VecDeque<Result<FenceState, DriverError>>,
    read_error: Option<DriverError>,
    short: bool,
}

struct Fake(Rc<RefCell<Calls>>);

struct Command {
    calls: Rc<RefCell<Calls>>,
    expected: Vec<u8>,
}

impl Drop for Command {
    fn drop(&mut self) {
        self.calls.borrow_mut().events.push("release");
    }
}

impl AddDriver for Fake {
    type Command = Command;

    fn prepare(&mut self, plan: I32AddPlan, inputs: [&[u8]; 2]) -> Result<Command, DriverError> {
        let mut calls = self.0.borrow_mut();
        calls.events.push("prepare");
        if let Some(error) = calls.prepare_error.take() {
            return Err(error);
        }
        assert_eq!(plan.byte_len(), inputs[0].len());
        let (left, _) = inputs[0].as_chunks::<4>();
        let (right, _) = inputs[1].as_chunks::<4>();
        let expected = left
            .iter()
            .zip(right)
            .flat_map(|(&a, &b)| {
                let a = i32::from_le_bytes(a);
                let b = i32::from_le_bytes(b);
                a.wrapping_add(b).to_le_bytes()
            })
            .collect();
        Ok(Command {
            calls: Rc::clone(&self.0),
            expected,
        })
    }

    fn submit(&mut self, _: &mut Command) -> Result<(), DriverError> {
        let mut calls = self.0.borrow_mut();
        calls.events.push("submit");
        calls.submit_error.take().map_or(Ok(()), Err)
    }

    fn wait(&mut self, _: &mut Command, _: u64) -> Result<FenceState, DriverError> {
        let mut calls = self.0.borrow_mut();
        calls.events.push("wait");
        calls.waits.pop_front().unwrap_or(Ok(FenceState::Complete))
    }

    fn readback(&mut self, command: &mut Command, output: &mut [u8]) -> Result<usize, DriverError> {
        let mut calls = self.0.borrow_mut();
        calls.events.push("readback");
        if let Some(error) = calls.read_error.take() {
            return Err(error);
        }
        output.copy_from_slice(&command.expected);
        Ok(output.len() - usize::from(calls.short))
    }
}

fn setup() -> (Rc<RefCell<Calls>>, I32AddExecutor<Fake>) {
    let calls = Rc::new(RefCell::new(Calls::default()));
    (Rc::clone(&calls), I32AddExecutor::new(Fake(calls)))
}

#[test]
fn plan_validates_shape_operator_declarations_and_payload_before_io() {
    assert_eq!(I32AddPlan::from_graph(&graph(1)).unwrap().word_count(), 1);
    assert_eq!(
        I32AddPlan::from_graph(&graph(65_536)).unwrap().byte_len(),
        262_144
    );
    for size in [0, 65_537] {
        assert_eq!(
            I32AddPlan::from_graph(&graph(size)),
            Err(AddError::InvalidGraph)
        );
    }
    let mut wrong = graph(3);
    wrong.tensors[0].shape = Shape::from(&[1, 3]);
    assert_eq!(I32AddPlan::from_graph(&wrong), Err(AddError::InvalidGraph));
    wrong = graph(3);
    wrong.ops[0] = Op::Add {
        lhs: TensorId(0),
        rhs: TensorId(u32::MAX),
        output: TensorId(2),
    };
    assert_eq!(I32AddPlan::from_graph(&wrong), Err(AddError::InvalidGraph));
    wrong = graph(3);
    wrong.ops[0] = Op::Sub {
        lhs: TensorId(0),
        rhs: TensorId(1),
        output: TensorId(2),
    };
    assert_eq!(I32AddPlan::from_graph(&wrong), Err(AddError::InvalidGraph));
    let (calls, mut executor) = setup();
    let plan = I32AddPlan::from_graph(&graph(2)).unwrap();
    assert_eq!(
        executor.submit(plan, [&[0; 8], &[0; 7]]),
        Err(AddError::InputLength {
            input: 1,
            expected: 8,
            actual: 7
        })
    );
    assert!(calls.borrow().events.is_empty());
}

#[test]
fn bounded_wait_keeps_owner_and_withholds_output_until_a_signal() {
    let (calls, mut executor) = setup();
    let plan = I32AddPlan::from_graph(&graph(3)).unwrap();
    calls.borrow_mut().waits.extend([
        Ok(FenceState::Pending),
        Err(REJECTED),
        Ok(FenceState::Complete),
    ]);
    let a = bytes(&[i32::MIN, i32::MAX, -1]);
    let b = bytes(&[-1, 1, 1]);
    executor.submit(plan, [&a, &b]).unwrap();
    assert_eq!(executor.wait(1), Ok(Readback::Pending));
    assert_eq!(executor.submit(plan, [&a, &b]), Err(AddError::Busy));
    assert_eq!(executor.wait(1), Err(AddError::Wait(REJECTED)));
    assert_eq!(calls.borrow().events, ["prepare", "submit", "wait", "wait"]);
    assert_eq!(
        executor.wait(1),
        Ok(Readback::Complete(bytes(&[i32::MAX, i32::MIN, 0])))
    );
    assert_eq!(
        calls.borrow().events,
        ["prepare", "submit", "wait", "wait", "wait", "readback", "release"]
    );
    assert_eq!(executor.wait(1), Err(AddError::Idle));
}

#[test]
fn ordinary_failures_and_short_readback_can_retry_after_release() {
    let (calls, mut executor) = setup();
    let plan = I32AddPlan::from_graph(&graph(1)).unwrap();
    let inputs: [&[u8]; 2] = [&1_i32.to_le_bytes(), &2_i32.to_le_bytes()];
    calls.borrow_mut().prepare_error = Some(REJECTED);
    assert_eq!(
        executor.submit(plan, inputs),
        Err(AddError::Prepare(REJECTED))
    );
    assert_eq!(calls.borrow().events, ["prepare"]);
    calls.borrow_mut().submit_error = Some(REJECTED);
    assert_eq!(
        executor.submit(plan, inputs),
        Err(AddError::Submit(REJECTED))
    );
    assert_eq!(
        calls.borrow().events,
        ["prepare", "prepare", "submit", "release"]
    );
    calls.borrow_mut().read_error = Some(REJECTED);
    executor.submit(plan, inputs).unwrap();
    assert_eq!(executor.wait(1), Err(AddError::Readback(REJECTED)));
    calls.borrow_mut().short = true;
    executor.submit(plan, inputs).unwrap();
    assert_eq!(
        executor.wait(1),
        Err(AddError::ReadbackLength {
            expected: 4,
            actual: 3
        })
    );
    calls.borrow_mut().short = false;
    executor.submit(plan, inputs).unwrap();
    assert_eq!(executor.wait(1), Ok(Readback::Complete(bytes(&[3]))));
    assert_eq!(
        calls
            .borrow()
            .events
            .iter()
            .filter(|&&event| event == "release")
            .count(),
        4
    );
}

#[test]
fn device_loss_retires_the_executor_and_prevents_publication() {
    let (calls, mut executor) = setup();
    let plan = I32AddPlan::from_graph(&graph(1)).unwrap();
    let inputs: [&[u8]; 2] = [&1_i32.to_le_bytes(), &2_i32.to_le_bytes()];
    calls
        .borrow_mut()
        .waits
        .push_back(Err(DriverError::DeviceLost));
    executor.submit(plan, inputs).unwrap();
    assert_eq!(
        executor.wait(1),
        Err(AddError::Wait(DriverError::DeviceLost))
    );
    assert_eq!(executor.submit(plan, inputs), Err(AddError::Retired));
    assert_eq!(
        calls.borrow().events,
        ["prepare", "submit", "wait", "release"]
    );
}
