use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape, TensorId};
use matrix_vulkan::{
    AddDriver, CommandError, DriverError, F32MulExecutor, F32MulPlan, FenceState, I32AddPlan,
    MulDriver, MulError, Readback,
};

fn graph(dtype: DType, shape: Shape) -> Graph {
    let mut builder = GraphBuilder::new();
    let first = builder.input(dtype, shape.clone());
    let second = builder.input(dtype, shape);
    let result = builder.mul(&first, &second);
    builder.output(&result);
    builder.build().unwrap()
}

fn vector(size: u32) -> Graph {
    graph(DType::F32, Shape::from(&[size]))
}

const REFUSED: DriverError = DriverError::Call {
    operation: "injected fault",
    code: -2,
};

#[derive(Default)]
struct History {
    calls: Vec<&'static str>,
    reject_submit: bool,
    short_read: bool,
    waits: VecDeque<Result<FenceState, DriverError>>,
}

struct Fake(Rc<RefCell<History>>);

struct Command {
    history: Rc<RefCell<History>>,
    bytes: [u8; 4],
}

impl Drop for Command {
    fn drop(&mut self) {
        self.history.borrow_mut().calls.push("release");
    }
}

impl AddDriver for Fake {
    type Command = Command;

    fn prepare(&mut self, _: I32AddPlan, _: [&[u8]; 2]) -> Result<Command, DriverError> {
        panic!("F32 Mul selected I32 Add");
    }

    fn submit(&mut self, _: &mut Command) -> Result<(), DriverError> {
        let mut history = self.0.borrow_mut();
        history.calls.push("submit");
        if history.reject_submit {
            return Err(REFUSED);
        }
        Ok(())
    }

    fn wait(&mut self, _: &mut Command, _: u64) -> Result<FenceState, DriverError> {
        let mut history = self.0.borrow_mut();
        history.calls.push("wait");
        history
            .waits
            .pop_front()
            .unwrap_or(Ok(FenceState::Complete))
    }

    fn readback(&mut self, command: &mut Command, output: &mut [u8]) -> Result<usize, DriverError> {
        let mut history = self.0.borrow_mut();
        history.calls.push("readback");
        output.copy_from_slice(&command.bytes);
        Ok(output.len() - usize::from(history.short_read))
    }
}

impl MulDriver for Fake {
    fn prepare_mul(
        &mut self,
        plan: F32MulPlan,
        inputs: [&[u8]; 2],
    ) -> Result<Command, DriverError> {
        self.0.borrow_mut().calls.push("prepare Mul");
        assert_eq!(plan.byte_len(), 4);
        let [first, second] = inputs.map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()));
        Ok(Command {
            history: Rc::clone(&self.0),
            bytes: ((f64::from(first) * f64::from(second)) as f32).to_le_bytes(),
        })
    }
}

#[test]
fn typed_mul_admission_and_payload_validation_precede_driver_access() {
    assert_eq!(
        F32MulPlan::from_graph(&vector(65_536))
            .unwrap()
            .word_count(),
        65_536
    );
    assert_eq!(
        F32MulPlan::from_graph(&vector(65_536)).unwrap().byte_len(),
        262_144
    );
    let mut add = vector(2);
    add.ops[0] = Op::Add {
        lhs: TensorId(0),
        rhs: TensorId(1),
        output: TensorId(2),
    };
    let mut misleading_table = vector(2);
    misleading_table.tensors[1].shape = Shape::from(&[1, 2]);
    let mut repeated_operand = vector(2);
    repeated_operand.ops[0] = Op::Mul {
        lhs: TensorId(0),
        rhs: TensorId(0),
        output: TensorId(2),
    };
    for rejected in [
        add,
        misleading_table,
        repeated_operand,
        vector(0),
        vector(65_537),
        graph(DType::I32, Shape::from(&[2])),
        graph(DType::F32, Shape::from(&[1, 2])),
    ] {
        assert_eq!(
            F32MulPlan::from_graph(&rejected),
            Err(MulError::InvalidGraph)
        );
    }
    let calls = Rc::new(RefCell::new(History::default()));
    let mut executor = F32MulExecutor::new(Fake(Rc::clone(&calls)));
    let plan = F32MulPlan::from_graph(&vector(1)).unwrap();
    assert_eq!(
        executor.submit(plan, [&[0; 4], &[0; 3]]),
        Err(MulError::Command(CommandError::InputLength {
            input: 1,
            expected: 4,
            actual: 3
        }))
    );
    assert!(calls.borrow().calls.is_empty());
}

#[test]
fn multiply_faults_preserve_ownership_and_withhold_provisional_readback() {
    let calls = Rc::new(RefCell::new(History::default()));
    let mut executor = F32MulExecutor::new(Fake(Rc::clone(&calls)));
    let plan = F32MulPlan::from_graph(&vector(1)).unwrap();
    let inputs: [&[u8]; 2] = [&(-2.0f32).to_le_bytes(), &3.0f32.to_le_bytes()];
    calls.borrow_mut().reject_submit = true;
    assert_eq!(
        executor.submit(plan, inputs),
        Err(MulError::Command(CommandError::Submit(REFUSED)))
    );
    assert_eq!(calls.borrow().calls, ["prepare Mul", "submit", "release"]);
    calls.borrow_mut().calls.clear();
    calls.borrow_mut().reject_submit = false;
    calls.borrow_mut().short_read = true;
    calls.borrow_mut().waits.extend([
        Ok(FenceState::Pending),
        Err(REFUSED),
        Ok(FenceState::Complete),
    ]);
    executor.submit(plan, inputs).unwrap();
    assert_eq!(executor.wait(0), Ok(Readback::Pending));
    assert_eq!(
        executor.submit(plan, inputs),
        Err(MulError::Command(CommandError::Busy))
    );
    assert_eq!(
        executor.wait(0),
        Err(MulError::Command(CommandError::Wait(REFUSED)))
    );
    assert_eq!(
        calls.borrow().calls,
        ["prepare Mul", "submit", "wait", "wait"]
    );
    assert_eq!(
        executor.wait(0),
        Err(MulError::Command(CommandError::ReadbackLength {
            expected: 4,
            actual: 3
        }))
    );
    assert_eq!(calls.borrow().calls.last(), Some(&"release"));
    calls.borrow_mut().short_read = false;
    executor.submit(plan, inputs).unwrap();
    assert_eq!(
        executor.wait(0),
        Ok(Readback::Complete((-6f32).to_le_bytes().to_vec()))
    );
    executor.submit(plan, inputs).unwrap();
    calls
        .borrow_mut()
        .waits
        .push_back(Err(DriverError::DeviceLost));
    assert_eq!(
        executor.wait(0),
        Err(MulError::Command(CommandError::Wait(
            DriverError::DeviceLost
        )))
    );
    assert_eq!(calls.borrow().calls.last(), Some(&"release"));
    assert_eq!(
        executor.submit(plan, inputs),
        Err(MulError::Command(CommandError::Retired))
    );
}
