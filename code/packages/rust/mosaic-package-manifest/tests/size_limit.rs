//! # `parse_path` reads a bounded amount (UI29 §4.2.1)
//!
//! A manifest is written by hand: the largest one in this repository is under
//! 7 KB. A file past the limit is refused after reading one byte more than
//! the limit, never read whole.
//!
//! These tests use real files, under Cargo's per-package temporary directory.
//! The reader's own behaviour (short reads, errors part way, endless input) is
//! tested without files beside the code.

use std::path::PathBuf;

use mosaic_package_manifest::{parse_path, ManifestError, MAX_MANIFEST_BYTES};

/// A valid manifest padded with a comment to exactly `length` bytes.
fn padded(length: usize) -> String {
    let mut text = String::from(
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\ndescription = \"d\"\nlicense = \"MIT\"\n\
         [components]\nexports = [\"A\"]\n[kernel]\nversion = \"1\"\n#",
    );
    text.push_str(&"x".repeat(length - text.len()));
    text
}

fn written(name: &str, contents: &[u8]) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, contents).expect("temporary file");
    path
}

#[test]
fn a_file_at_the_limit_loads_and_one_byte_past_it_does_not() {
    let at = written("at-limit.toml", padded(MAX_MANIFEST_BYTES).as_bytes());
    parse_path(&at).expect("a manifest at the limit");

    let past = written("past-limit.toml", padded(MAX_MANIFEST_BYTES + 1).as_bytes());
    let error = parse_path(&past).unwrap_err();
    assert_eq!(
        error,
        ManifestError::FileTooLarge {
            limit: MAX_MANIFEST_BYTES
        }
    );
    assert_eq!(
        error.to_string(),
        "the manifest is larger than 262144 bytes"
    );
}

/// The limit is reported even when the bytes past it are not UTF-8, and a
/// small file that is not UTF-8 is still a clean error.
#[test]
fn bytes_that_are_not_utf_8_are_a_clean_error() {
    let big = written("big-binary.toml", &vec![0xff; MAX_MANIFEST_BYTES + 1]);
    assert!(matches!(
        parse_path(&big),
        Err(ManifestError::FileTooLarge { .. })
    ));
    let small = written("binary.toml", &[b'a', 0xff, 0xfe]);
    let message = parse_path(&small).unwrap_err().to_string();
    assert!(message.contains("io error reading manifest"), "{message}");
}

#[test]
fn a_missing_file_is_a_clean_error() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-such-manifest.toml");
    let message = parse_path(&path).unwrap_err().to_string();
    assert!(message.contains("io error reading manifest"), "{message}");
}

/// `parse` takes text the caller already holds, so the limit is not its job.
#[test]
fn parse_itself_has_no_file_limit() {
    mosaic_package_manifest::parse(&padded(MAX_MANIFEST_BYTES + 1)).expect("text");
}

/// Only a regular file is read. A terminal or a character device would make
/// the read wait, or never end.
#[cfg(unix)]
#[test]
fn what_is_not_a_regular_file_is_refused() {
    for path in ["/dev/null", env!("CARGO_TARGET_TMPDIR")] {
        let error = parse_path(path.as_ref()).unwrap_err();
        assert_eq!(error, ManifestError::NotARegularFile, "{path}");
    }
}
