use super::strict_compile::{compile_safe_precise, StrictOptions};
use crate::{MetalError, SafePreciseCompileError};
use std::cell::RefCell;

const SELECTORS: [&str; 4] = [
    "setMathMode:",
    "mathMode",
    "setMathFloatingPointFunctions:",
    "mathFloatingPointFunctions",
];

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Probe(&'static str),
    Set(&'static str, isize),
    Read(&'static str),
    Compile,
}

#[derive(Default)]
struct Fake {
    trace: RefCell<Vec<Call>>,
    missing: Option<&'static str>,
    wrong_readback: Option<&'static str>,
    values: [isize; 2],
}

impl StrictOptions for &mut Fake {
    fn responds_to(&self, name: &'static str) -> bool {
        self.trace.borrow_mut().push(Call::Probe(name));
        self.missing != Some(name)
    }

    fn set(&mut self, name: &'static str, value: isize) {
        self.trace.borrow_mut().push(Call::Set(name, value));
        self.values[match name {
            "setMathMode:" => 0,
            "setMathFloatingPointFunctions:" => 1,
            _ => unreachable!(),
        }] = value;
    }

    fn get(&self, name: &'static str) -> isize {
        self.trace.borrow_mut().push(Call::Read(name));
        if self.wrong_readback == Some(name) {
            return -1;
        }
        self.values[match name {
            "mathMode" => 0,
            "mathFloatingPointFunctions" => 1,
            _ => unreachable!(),
        }]
    }
}

fn refuse_compile(_: &&mut Fake) -> Result<(), MetalError> {
    panic!("the compiler must not receive absent, partial, or rejected options")
}

#[test]
fn request_and_verify_values_before_the_only_compiler_call() {
    let mut fake = Fake {
        values: [2, 0],
        ..Fake::default()
    };
    let output = compile_safe_precise(Some(&mut fake), |options| {
        assert_eq!(options.values, [0, 1]);
        options.trace.borrow_mut().push(Call::Compile);
        Ok(17)
    })
    .unwrap();
    assert_eq!(output, 17);
    assert_eq!(
        fake.trace.into_inner(),
        [
            Call::Probe("setMathMode:"),
            Call::Probe("mathMode"),
            Call::Probe("setMathFloatingPointFunctions:"),
            Call::Probe("mathFloatingPointFunctions"),
            Call::Set("setMathMode:", 0),
            Call::Set("setMathFloatingPointFunctions:", 1),
            Call::Read("mathMode"),
            Call::Read("mathFloatingPointFunctions"),
            Call::Compile,
        ]
    );
}

#[test]
fn absent_object_cannot_downgrade_to_ordinary_compile() {
    assert!(matches!(
        compile_safe_precise(None::<&mut Fake>, refuse_compile),
        Err(SafePreciseCompileError::OptionsUnavailable)
    ));
}

#[test]
fn each_missing_accessor_refuses_before_configuration() {
    for (position, selector) in SELECTORS.into_iter().enumerate() {
        let mut fake = Fake {
            missing: Some(selector),
            ..Fake::default()
        };
        let result = compile_safe_precise(Some(&mut fake), refuse_compile);
        assert!(matches!(
            result,
            Err(SafePreciseCompileError::MissingSelector(name)) if name == selector
        ));
        let expected: Vec<_> = SELECTORS[..=position]
            .iter()
            .copied()
            .map(Call::Probe)
            .collect();
        assert_eq!(fake.trace.into_inner(), expected);
    }
}

#[test]
fn each_incorrect_readback_refuses_without_compiling() {
    for (getter, expected) in [("mathMode", 0), ("mathFloatingPointFunctions", 1)] {
        let mut fake = Fake {
            wrong_readback: Some(getter),
            ..Fake::default()
        };
        let result = compile_safe_precise(Some(&mut fake), refuse_compile);
        assert!(matches!(
            result,
            Err(SafePreciseCompileError::RejectedSetting {
                getter: name,
                expected: requested,
                actual: -1,
            }) if name == getter && requested == expected
        ));
        let events = fake.trace.into_inner();
        assert_eq!(events[4], Call::Set("setMathMode:", 0));
        assert_eq!(events[5], Call::Set("setMathFloatingPointFunctions:", 1));
        assert_eq!(events.last(), Some(&Call::Read(getter)));
    }
}

#[test]
fn shader_failure_retains_the_driver_diagnostic_without_retry() {
    let mut fake = Fake::default();
    let result: Result<(), _> = compile_safe_precise(Some(&mut fake), |options| {
        options.trace.borrow_mut().push(Call::Compile);
        Err(MetalError::CompileFailed("driver detail".into()))
    });
    assert!(matches!(
        result,
        Err(SafePreciseCompileError::Compiler(MetalError::CompileFailed(message)))
            if message == "driver detail"
    ));
    let events = fake.trace.into_inner();
    assert_eq!(
        events.iter().filter(|call| **call == Call::Compile).count(),
        1
    );
}

#[test]
fn option_errors_explain_the_refusal_and_shader_error_exposes_its_cause() {
    use std::error::Error;

    for (error, message) in [
        (
            SafePreciseCompileError::OptionsUnavailable,
            "Metal compile options are unavailable",
        ),
        (
            SafePreciseCompileError::MissingSelector("setMathMode:"),
            "Metal compile option selector setMathMode: is unavailable",
        ),
        (
            SafePreciseCompileError::RejectedSetting {
                getter: "mathMode",
                expected: 0,
                actual: 2,
            },
            "Metal compile option mathMode returned 2, expected 0",
        ),
    ] {
        assert_eq!(error.to_string(), message);
        assert!(error.source().is_none());
    }
    let error =
        SafePreciseCompileError::Compiler(MetalError::CompileFailed("driver detail".into()));
    assert_eq!(error.to_string(), "MSL compilation failed: driver detail");
    assert!(matches!(
        error.source().and_then(|source| source.downcast_ref::<MetalError>()),
        Some(MetalError::CompileFailed(message)) if message == "driver detail"
    ));
}
