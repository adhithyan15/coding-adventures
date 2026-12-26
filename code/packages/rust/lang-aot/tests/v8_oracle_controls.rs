//! Controls for the V8 oracle itself (#23711): an oracle that cannot reject,
//! or that skips silently, would pass for the wrong reason.

#[path = "v8_oracle_support/mod.rs"]
mod v8_oracle_support;

use v8_oracle_support::{
    assert_all_valid, check_emitted, rejections, NodeProcess, OracleError, ScriptOutput, ScriptRunner,
};

/// A runner that answers with canned output, or reports the tool missing.
struct Fake(Option<&'static str>);

impl ScriptRunner for Fake {
    fn run(&self, _script: &str, _stdin: &[u8]) -> Result<ScriptOutput, OracleError> {
        match self.0 {
            None => Err(OracleError::ToolMissing("node".into())),
            Some(stdout) => Ok(ScriptOutput { success: true, stdout: stdout.into(), stderr: String::new() }),
        }
    }
}

fn two_modules() -> Vec<(String, Vec<u8>)> {
    // The empty module, and a `[] -> [i32]` function with an empty body.
    let valid = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    let mut invalid = valid.clone();
    invalid.extend([0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7F]); // types
    invalid.extend([0x03, 0x02, 0x01, 0x00]); // functions
    invalid.extend([0x0A, 0x04, 0x01, 0x02, 0x00, 0x0B]); // code
    vec![("valid".into(), valid), ("invalid".into(), invalid)]
}

#[test]
fn a_missing_engine_is_reported_as_not_run() {
    let mut log = Vec::new();
    assert_all_valid(&Fake(None), &mut log, "some_test", &two_modules());
    assert_eq!(String::from_utf8(log).unwrap(), "not-run (tool missing: node): some_test\n");
}

#[test]
fn an_answer_that_stops_early_is_an_error_not_a_pass() {
    for stdout in ["", "checked 1\n", "7\twhy\nchecked 2\n"] {
        let answer = rejections(&Fake(Some(stdout)), &two_modules());
        assert!(matches!(answer, Err(OracleError::Protocol(_))), "{stdout:?}");
    }
}

#[test]
fn a_rejection_is_attributed_to_its_module() {
    let answer = rejections(&Fake(Some("1\tbad\nchecked 2\n")), &two_modules()).unwrap();
    assert_eq!((answer.len(), answer[0].name.as_str()), (1, "invalid"));
}

/// The real engine, when present, refuses the invalid module and only it.
#[test]
fn the_real_engine_rejects_an_invalid_module() {
    match rejections(&NodeProcess { program: "node".into() }, &two_modules()) {
        Err(OracleError::ToolMissing(_)) => {
            assert_all_valid(&Fake(None), &mut std::io::stderr(), "the_real_engine_rejects_an_invalid_module", &[]);
        }
        answer => {
            let refused = answer.expect("node answers");
            assert_eq!(refused.len(), 1, "{refused:?}");
            assert_eq!(refused[0].name, "invalid");
        }
    }
}

#[test]
fn a_missing_engine_is_logged_once_for_many_emitted_modules() {
    let (mut log, once) = (Vec::new(), std::sync::Once::new());
    for _ in 0..3 {
        assert_eq!(check_emitted(&Fake(None), &mut log, &once, "column", &[0]), Ok(()));
    }
    assert_eq!(String::from_utf8(log).unwrap(), "not-run (tool missing: node): column\n");
}

#[test]
fn an_emitted_module_the_engine_refuses_is_an_error() {
    let once = std::sync::Once::new();
    let answer = check_emitted(&Fake(Some("0\tbad\nchecked 1\n")), &mut Vec::new(), &once, "column", &[0]);
    assert_eq!(answer, Err("bad".to_string()));
}
