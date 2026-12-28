//! Rules every committed vector obeys. This reads the `vectors` directory of
//! this package, so that a file nobody embedded cannot slip past.

use std::collections::BTreeSet;

use mosaic_host_vectors::corpus::{AGENT, COUNTER, DRIVE_EXCEPTIONS, HOST_BUTTON};
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::schema::{Drive, Step, StepOutcome, Vector};

/// Every `(file stem, source)` under `vectors/`.
fn committed() -> Vec<(String, String)> {
    let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors");
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            assert_eq!(
                path.extension().and_then(|e| e.to_str()),
                Some("json"),
                "only vectors belong here: {path:?}"
            );
            let stem = path.file_stem().unwrap().to_str().unwrap().to_string();
            (stem, std::fs::read_to_string(&path).unwrap())
        })
        .collect()
}

/// What is wrong with a corpus's use of `drive`, given the exception table.
fn drive_problems(vectors: &[Vector], table: &[(&str, &str)]) -> Vec<String> {
    let narrowed: BTreeSet<&str> = vectors
        .iter()
        .filter(|v| v.drive != Drive::Both)
        .map(|v| v.name.as_str())
        .collect();
    let listed: BTreeSet<&str> = table.iter().map(|(name, _)| *name).collect();
    let mut problems = Vec::new();
    for name in narrowed.difference(&listed) {
        problems.push(format!("{name}: narrows drive with no listed reason"));
    }
    for name in listed.difference(&narrowed) {
        problems.push(format!("{name}: listed, but no vector narrows drive"));
    }
    for (name, reason) in table {
        if reason.trim().is_empty() {
            problems.push(format!("{name}: the reason is empty"));
        }
    }
    problems
}

#[test]
fn every_committed_vector_parses_is_named_for_its_file_and_is_in_the_corpus() {
    let embedded: BTreeSet<&str> = COUNTER
        .iter()
        .chain(&HOST_BUTTON)
        .chain(&AGENT)
        .map(|(name, _)| *name)
        .collect();
    let files = committed();
    assert_eq!(files.len(), embedded.len());
    for (stem, source) in files {
        assert_eq!(parse(source.as_bytes()).unwrap().name, stem);
        assert!(embedded.contains(stem.as_str()), "{stem} is not embedded");
    }
}

#[test]
fn every_narrowed_drive_has_a_listed_reason() {
    let vectors: Vec<Vector> = committed()
        .iter()
        .map(|(_, source)| parse(source.as_bytes()).unwrap())
        .collect();
    assert_eq!(drive_problems(&vectors, DRIVE_EXCEPTIONS), [""; 0]);
}

/// The check itself refuses what it is there to refuse.
#[test]
fn the_drive_check_catches_each_mistake() {
    let narrowed = parse(
        br#"{"schema":1,"vector":"narrow","profiles":["all"],
        "fixture":{"component":"C","props":{}},"steps":[],
        "expect":{"dispatched":[],"portCalls":[],"props":{}},
        "realizable":true,"drive":"input","origin":"profile"}"#,
    )
    .unwrap();
    let one = [narrowed];
    assert_eq!(drive_problems(&one, &[]).len(), 1);
    assert_eq!(drive_problems(&one, &[("narrow", " ")]).len(), 1);
    assert_eq!(drive_problems(&[], &[("narrow", "why")]).len(), 1);
    assert!(drive_problems(&one, &[("narrow", "why")]).is_empty());
}

/// A refusal says the screen was left alone; the agent's own view says what it
/// was looking at. Every vector with a refusal states both.
#[test]
fn every_refusal_vector_states_the_agents_snapshot() {
    for (stem, source) in committed() {
        let vector = parse(source.as_bytes()).unwrap();
        let refused = vector
            .steps
            .iter()
            .any(|step| matches!(step, Step::Act { outcome, .. } if *outcome != StepOutcome::Done));
        if refused && vector.drive != Drive::Input {
            assert!(vector.expect.snapshot.is_some(), "{stem}");
        }
    }
}
