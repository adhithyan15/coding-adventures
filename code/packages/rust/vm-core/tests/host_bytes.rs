//! The two host byte ops over injected capabilities (LANG83 A3, LANG108
//! DE11–DE13). Every stream here is a fake: vm-core has no ambient one.

use std::sync::{Arc, Mutex};

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use vm_core::{ByteInput, ByteOutput, HostError, VMCore, VMError};

/// Everything the fakes saw, in order: `R` a read reached the source, `W<b>`
/// a write, `F` a flush.
type Log = Arc<Mutex<Vec<String>>>;

struct Input {
    bytes: std::vec::IntoIter<u8>,
    log: Log,
    fail: bool,
}

impl ByteInput for Input {
    fn read_byte(&mut self) -> Result<Option<u8>, HostError> {
        self.log.lock().unwrap().push("R".into());
        if self.fail {
            return Err(HostError::ReadFailed("broken".into()));
        }
        Ok(self.bytes.next())
    }
}

/// An output that can be told to fail on writes or on flushes.
struct Output {
    log: Log,
    fail_write: bool,
    fail_flush: bool,
}

impl ByteOutput for Output {
    fn write_byte(&mut self, byte: u8) -> Result<(), HostError> {
        self.log.lock().unwrap().push(format!("W{byte}"));
        if self.fail_write {
            return Err(HostError::WriteFailed("closed pipe".into()));
        }
        Ok(())
    }
    fn flush(&mut self) -> Result<(), HostError> {
        self.log.lock().unwrap().push("F".into());
        if self.fail_flush {
            return Err(HostError::WriteFailed("full disk".into()));
        }
        Ok(())
    }
}

fn module(body: Vec<IIRInstr>) -> IIRModule {
    let mut m = IIRModule::new("host", "iir");
    m.add_or_replace(IIRFunction::new("main", vec![], "void", body));
    m.entry_point = Some("main".into());
    m
}

fn write(v: Operand) -> IIRInstr {
    IIRInstr::new("host_write_byte", None, vec![v], "void")
}

fn read(dest: &str, eof: Option<i64>, ty: &str) -> IIRInstr {
    IIRInstr::new("host_read_byte", Some(dest.into()), eof.map(Operand::Int).into_iter().collect(), ty)
}

fn ret(v: &str) -> IIRInstr {
    IIRInstr::new("ret", None, vec![Operand::Var(v.into())], "i64")
}

fn vm(input: &[u8], fail_read: bool, fail_write: bool, fail_flush: bool) -> (VMCore, Log) {
    let log: Log = Arc::default();
    let mut vm = VMCore::new();
    // A broken end of input must not spin for ever.
    vm.max_instructions = Some(10_000);
    vm.set_byte_input(Input { bytes: Vec::from(input).into_iter(), log: Arc::clone(&log), fail: fail_read });
    vm.set_byte_output(Output { log: Arc::clone(&log), fail_write, fail_flush });
    (vm, log)
}

fn entries(log: &Log) -> Vec<String> {
    log.lock().unwrap().clone()
}

#[test]
fn output_is_flushed_before_every_read_and_at_the_end() {
    let (mut vm, log) = vm(b"a", false, false, false);
    let mut m = module(vec![write(Operand::Int(1)), read("c", None, "i64"), write(Operand::Var("c".into()))]);
    vm.execute(&mut m, "main", &[]).unwrap();
    assert_eq!(entries(&log), ["W1", "F", "R", "W97", "F"]);
}

#[test]
fn end_of_input_is_sticky_and_uses_the_operand() {
    let (mut vm, log) = vm(b"", false, false, false);
    let mut m = module(vec![
        read("a", None, "i64"),
        read("b", Some(7), "u8"),
        write(Operand::Var("b".into())),
        ret("a"),
    ]);
    let result = vm.execute(&mut m, "main", &[]).unwrap();
    assert_eq!(result.and_then(|v| v.as_i64()), Some(-1));
    let log = entries(&log);
    // The source is asked once: the second read is answered by the VM.
    assert_eq!(log.iter().filter(|e| *e == "R").count(), 1, "{log:?}");
    assert!(log.contains(&"W7".to_string()), "{log:?}");
}

#[test]
fn out_of_range_and_non_integer_writes_trap() {
    for (operand, kind) in [
        (Operand::Int(256), "Trap.Overflow"),
        (Operand::Int(-1), "Trap.Overflow"),
        (Operand::Float(1.0), "Trap.Type"),
    ] {
        let (mut vm, log) = vm(b"", false, false, false);
        let mut m = module(vec![write(Operand::Int(65)), write(operand)]);
        match vm.execute(&mut m, "main", &[]) {
            Err(VMError::Trap { kind: got }) => assert_eq!(got, kind),
            other => panic!("expected {kind}, got {other:?}"),
        }
        // What was written before the trap is flushed.
        assert_eq!(entries(&log), ["W65", "F"]);
    }
}

#[test]
fn a_failed_write_is_a_typed_error_and_nothing_more_is_written() {
    let (mut vm, log) = vm(b"", false, true, false);
    let mut m = module(vec![write(Operand::Int(1)), write(Operand::Int(2))]);
    match vm.execute(&mut m, "main", &[]) {
        Err(VMError::Host(e)) => assert_eq!(e.code(), "WriteFailed"),
        other => panic!("expected WriteFailed, got {other:?}"),
    }
    assert_eq!(entries(&log), ["W1"], "no further write or flush");
}

#[test]
fn a_failed_final_flush_never_reports_success() {
    let (mut vm, _) = vm(b"", false, false, true);
    let mut m = module(vec![write(Operand::Int(1))]);
    let err = vm.execute(&mut m, "main", &[]).unwrap_err();
    assert!(matches!(&err, VMError::Host(HostError::WriteFailed(why)) if why == "full disk"), "{err:?}");
}

#[test]
fn a_failed_read_flushes_first_and_reports_the_read() {
    let (mut vm, log) = vm(b"", true, false, false);
    let mut m = module(vec![write(Operand::Int(1)), read("c", None, "i64")]);
    let err = vm.execute(&mut m, "main", &[]).unwrap_err();
    assert!(matches!(&err, VMError::Host(HostError::ReadFailed(why)) if why == "broken"), "{err:?}");
    assert_eq!(&entries(&log)[..3], ["W1", "F", "R"]);
}

#[test]
fn without_a_capability_the_call_is_denied() {
    for body in [vec![write(Operand::Int(1))], vec![read("c", None, "i64")]] {
        let err = VMCore::new().execute(&mut module(body), "main", &[]).unwrap_err();
        assert!(matches!(err, VMError::Host(HostError::Denied)), "{err:?}");
    }
}

#[test]
fn a_bad_type_hint_is_refused_before_anything_runs() {
    let (mut vm, log) = vm(b"", false, false, false);
    let mut m = module(vec![write(Operand::Int(1)), read("c", None, "u8")]);
    match vm.execute(&mut m, "main", &[]) {
        Err(VMError::InvalidModule { errors }) => assert!(errors[0].contains("BadTypeHint"), "{errors:?}"),
        other => panic!("expected InvalidModule, got {other:?}"),
    }
    assert!(entries(&log).iter().all(|e| e == "F"), "no read or write happened");
}
