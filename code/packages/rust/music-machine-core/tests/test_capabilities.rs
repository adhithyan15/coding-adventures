//! The library's injected capabilities, with in-memory fakes and fault
//! injection, followed by the file-backed adapter's grants.

use std::fs;
use std::path::PathBuf;

use music_machine_core::host::ScoreFileSource;
use music_machine_core::{
    parse_portable_score_file, parse_score, parse_score_file, render_portable_score_to_wav_file,
    render_score_to_wav_file, MusicMachineError, ScoreSource, DEFAULT_MAX_SAMPLE_COUNT,
    MAX_SCORE_BYTES,
};
use wav_sink::{WavByteSink, WavSinkError};

/// A score source answering with a fixed result.
struct MemoryScore(Result<Vec<u8>, MusicMachineError>);

impl ScoreSource for MemoryScore {
    fn read_bytes(&mut self, _limit: usize) -> Result<Vec<u8>, MusicMachineError> {
        self.0.clone()
    }
}

#[derive(Default)]
struct MemorySink {
    content: Vec<u8>,
    fail: bool,
}

impl WavByteSink for MemorySink {
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), WavSinkError> {
        if self.fail {
            return Err(WavSinkError::InvalidPath("injected".into()));
        }
        self.content = bytes.to_vec();
        Ok(())
    }
}

const PORTABLE: &str = "format: music-machine-score/v2\n\
title: T\n\
ppq: 480\n\
tempo 0 120\n\
meter 0 4/4\n\
instrument lead kind=sine\n\
track m instrument=lead\n\
event m 0 480 note C5\n";

#[test]
fn scores_load_from_any_source() {
    let mut text = MemoryScore(Ok(b"A4/q B4/q".to_vec()));
    assert_eq!(parse_score_file(&mut text).unwrap().events.len(), 2);
    let mut portable = MemoryScore(Ok(PORTABLE.as_bytes().to_vec()));
    assert!(parse_portable_score_file(&mut portable).is_ok());
}

#[test]
fn hostile_and_failing_sources_are_refused() {
    let mut big = MemoryScore(Ok(vec![b' '; MAX_SCORE_BYTES + 1]));
    assert!(matches!(
        parse_score_file(&mut big),
        Err(MusicMachineError::BudgetExceeded(_))
    ));
    let mut binary = MemoryScore(Ok(vec![0xff, 0xfe]));
    assert!(matches!(
        parse_score_file(&mut binary),
        Err(MusicMachineError::Io(_))
    ));
    let mut broken = MemoryScore(Err(MusicMachineError::Io("injected".into())));
    assert!(matches!(
        parse_portable_score_file(&mut broken),
        Err(MusicMachineError::Io(_))
    ));
}

#[test]
fn renders_go_to_the_injected_sink_and_faults_propagate() {
    let score = parse_score("A4/q").unwrap();
    let portable =
        parse_portable_score_file(&mut MemoryScore(Ok(PORTABLE.as_bytes().to_vec()))).unwrap();
    let mut sink = MemorySink::default();
    let written = render_score_to_wav_file(&score, &mut sink, DEFAULT_MAX_SAMPLE_COUNT).unwrap();
    assert_eq!(written, sink.content.len());
    assert!(sink.content.starts_with(b"RIFF"));
    let written =
        render_portable_score_to_wav_file(&portable, &mut sink, DEFAULT_MAX_SAMPLE_COUNT).unwrap();
    assert_eq!(written, sink.content.len());

    let mut broken = MemorySink {
        fail: true,
        ..MemorySink::default()
    };
    assert!(render_score_to_wav_file(&score, &mut broken, DEFAULT_MAX_SAMPLE_COUNT).is_err());
}

#[test]
fn a_score_file_grant_reads_one_file_within_its_limit() {
    // Canonicalized so a symlinked OS temp directory does not trip CWE-22.
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("mm-core-capabilities-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // `canonicalize` yields a verbatim path on Windows; strip that prefix so
    // the validator sees an ordinary one.
    let dir = PathBuf::from(dir.to_string_lossy().trim_start_matches(r"\\?\"));
    let file = dir.join("one.score");
    fs::write(&file, "A4/q").unwrap();

    let mut source = ScoreFileSource::new(&file).unwrap();
    assert_eq!(source.path(), file);
    assert_eq!(source.read_bytes(3).unwrap(), b"A4/");
    assert_eq!(parse_score_file(&mut source).unwrap().events.len(), 1);
    assert!(ScoreFileSource::new(&dir).is_err());
    assert!(ScoreFileSource::new(dir.join("missing")).is_err());

    // A file removed after the grant is an error, not a panic.
    fs::remove_file(&file).unwrap();
    assert!(source.read_bytes(3).is_err());
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn score_grants_refuse_symlinks_null_bytes_and_oversized_files() {
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("mm-core-hostile-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let real = dir.join("real.score");
    fs::write(&real, "A4/q").unwrap();
    let link = dir.join("link.score");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    assert!(ScoreFileSource::new(&link).is_err());
    assert!(ScoreFileSource::new("a\0b").is_err());
    // A path through a regular file cannot be inspected at all.
    assert!(ScoreFileSource::new(real.join("x")).is_err());

    let big = dir.join("big.score");
    fs::File::create(&big)
        .unwrap()
        .set_len(MAX_SCORE_BYTES as u64 + 1)
        .unwrap();
    assert!(matches!(
        ScoreFileSource::new(&big),
        Err(MusicMachineError::BudgetExceeded(_))
    ));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn library_modules_reach_no_host_service() {
    let sources = [
        include_str!("../src/io.rs"),
        include_str!("../src/lib.rs"),
        include_str!("../src/render.rs"),
    ];
    for source in sources {
        for banned in ["std::fs", "std::env", "std::process", "std::net", "File::"] {
            assert!(!source.contains(banned), "library source mentions {banned}");
        }
    }
}
