//! BR10 exploit tests for gallery-corpus. Each attacks the public API with the
//! canonical hostile input of one weakness class and shows a safe failure.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic_in_result_fn
)]

mod support;

use std::cell::RefCell;

use gallery_corpus::gif::{assemble, AssembleError};
use gallery_corpus::manifest::read_verified;
use gallery_corpus::sources::{gif_source, jpeg_source};
use gallery_corpus::{
    cases::{Fill, GifCase},
    check_name, read_bounded, ByteStore, CorpusError, Manifest, ManifestError, ManifestLimits,
    MemoryStore, StoreError,
};
use support::line;

const TWO: [[u8; 3]; 2] = [[0; 3], [255; 3]];

fn parse(text: &str) -> Result<Manifest, ManifestError> {
    Manifest::parse(text.as_bytes(), &ManifestLimits::default())
}

fn with_width(width: &str) -> String {
    line("a", "-").replace("\t1\t1\tyes", &format!("\t{width}\t1\tyes"))
}

#[test]
fn cwe_248_every_prefix_and_byte_change_returns() {
    let text = (line("a", "-") + &line("b", "a")).into_bytes();
    let limits = ManifestLimits::default();
    for end in 0..text.len() {
        let _ = Manifest::parse(&text[..end], &limits);
        for value in [0, b'\t', b'\n', b'9', 0xFF] {
            let mut changed = text.clone();
            changed[end] = value;
            let _ = Manifest::parse(&changed, &limits);
        }
    }
    let _ = assemble(u16::MAX, u16::MAX, &TWO, &[]);
}

#[test]
fn cwe_190_sizes_whose_product_overflows_are_refused() {
    // Unguarded, 65535 x 65535 wraps a u16 and nearly fills a u32.
    assert_eq!(u16::MAX.wrapping_mul(u16::MAX), 1);
    assert_eq!(
        assemble(u16::MAX, u16::MAX, &TWO, &[0]),
        Err(AssembleError::Length)
    );
    assert_eq!(
        parse(&with_width("4294967296")),
        Err(ManifestError::Field {
            line: 1,
            column: "width"
        })
    );
}

#[test]
fn cwe_197_a_size_is_never_truncated_to_a_small_one() {
    assert_eq!(65537u32 as u16, 1); // what truncation would give
    assert_eq!(
        parse(&with_width("65537")),
        Err(ManifestError::Field {
            line: 1,
            column: "width"
        })
    );
    assert_eq!(jpeg_source(65537, 1), None);
}

#[test]
fn cwe_1335_every_palette_size_shifts_within_range() {
    // The palette size drives two shifts in the assembler.
    for colours in 2..=256 {
        let palette = vec![[0; 3]; colours];
        assert!(assemble(1, 1, &palette, &[0]).is_ok(), "{colours}");
    }
    assert_eq!(
        assemble(1, 1, &vec![[0; 3]; 1 << 16], &[0]),
        Err(AssembleError::Palette)
    );
}

#[test]
fn cwe_369_one_colour_would_divide_by_zero_and_is_refused() {
    let case = |colours| GifCase {
        width: 1,
        height: 1,
        colours,
        fill: Fill::Noise,
    };
    assert_eq!(255u32.checked_div(1 - 1), None); // the unguarded divisor
    assert_eq!(gif_source(case(1)), None);
    assert_eq!(gif_source(case(0)), None);
}

#[test]
fn cwe_129_an_index_past_the_palette_is_refused() {
    assert_eq!(TWO.get(2), None);
    assert_eq!(assemble(1, 1, &TWO, &[2]), Err(AssembleError::Index));
    assert!(assemble(1, 1, &TWO, &[1]).is_ok());
}

#[test]
fn cwe_20_inconsistent_arguments_are_refused() {
    assert_eq!(assemble(2, 2, &TWO, &[0; 3]), Err(AssembleError::Length));
    assert_eq!(assemble(0, 0, &TWO, &[]), Err(AssembleError::Empty));
    assert_eq!(jpeg_source(0, 0), None);
    let zero = ManifestLimits {
        max_manifest_bytes: 0,
        max_cases: 0,
        max_dimension: 0,
        max_file_bytes: 0,
    };
    assert_eq!(Manifest::parse(b"x", &zero), Err(ManifestError::TooLong));
    assert!(Manifest::parse(b"", &zero).is_ok());
}

#[test]
fn cwe_400_manifest_bytes_and_case_count_are_limited() {
    let text = line("a", "-") + &line("b", "-");
    let limits = |bytes, cases| ManifestLimits {
        max_manifest_bytes: bytes,
        max_cases: cases,
        ..ManifestLimits::default()
    };
    let parse = |l: ManifestLimits| Manifest::parse(text.as_bytes(), &l).map(|m| m.cases().len());
    assert_eq!(
        parse(limits(text.len() - 1, 2)),
        Err(ManifestError::TooLong)
    );
    assert_eq!(parse(limits(text.len(), 2)), Ok(2));
    assert_eq!(parse(limits(text.len() + 1, 3)), Ok(2));
    assert_eq!(
        parse(limits(text.len(), 1)),
        Err(ManifestError::TooManyCases)
    );
}

#[test]
fn cwe_789_a_huge_declared_size_allocates_nothing() {
    // 2^64 bytes would be needed; refusal comes before any allocation, or the
    // test process would abort here.
    assert_eq!(jpeg_source(u32::MAX, u32::MAX), None);
    assert_eq!(
        assemble(u16::MAX, u16::MAX, &TWO, &[]),
        Err(AssembleError::Length)
    );
}

#[test]
fn cwe_834_work_is_linear_in_the_input() {
    // The smallest palette forces a clear every two pixels: the worst case.
    let indices = vec![1; 100 * 100];
    let file = assemble(100, 100, &TWO, &indices).unwrap();
    assert!(file.len() < indices.len() * 2);
    let blank = "\n".repeat(100_000);
    assert_eq!(parse(&blank).unwrap().cases().len(), 0);
}

#[test]
fn cwe_674_a_long_twin_chain_needs_no_stack() {
    let mut text = line("c0", "-");
    for i in 1..4096 {
        text += &line(&format!("c{i}"), &format!("c{}", i - 1));
    }
    let worker = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || parse(&text).unwrap().cases().len())
        .unwrap();
    assert_eq!(worker.join().unwrap(), 4096);
}

#[test]
fn cwe_252_a_short_read_is_never_accepted_as_the_file() {
    let mut store = MemoryStore::new();
    let digest = coding_adventures_sha256::sha256_hex(b"pixels");
    store.insert("f", b"pixel".to_vec());
    assert_eq!(
        read_verified(&store, "f", &digest, 99),
        Err(CorpusError::DigestMismatch)
    );
    // A manifest cut inside a line is an error, not a shorter corpus.
    let text = line("a", "-");
    assert!(parse(&text[..text.len() - 3]).is_err());
}

#[test]
fn cwe_209_errors_never_quote_the_input() {
    let secret = "SECRET-7f3a";
    let good = line("a", "-");
    for column in 0..10 {
        let mut columns: Vec<String> = good.trim_end().split('\t').map(String::from).collect();
        columns[column] = format!("{secret}/../{secret}");
        let error = parse(&columns.join("\t")).unwrap_err();
        assert!(!format!("{error} {error:?}").contains(secret));
    }
}

#[test]
fn cwe_436_two_lines_for_one_id_are_not_silently_merged() {
    let first = line("a", "-");
    let second = first.replace("\tyes\t", "\tno\t");
    assert!(parse(&first).is_ok() && parse(&second).is_ok());
    assert_eq!(
        parse(&(first + &second)),
        Err(ManifestError::DuplicateId { line: 2 })
    );
}

#[test]
fn cwe_172_bytes_that_are_not_utf8_are_refused() {
    let mut text = line("a", "-").into_bytes();
    text[0] = 0xC0; // overlong lead byte
    assert_eq!(
        Manifest::parse(&text, &ManifestLimits::default()),
        Err(ManifestError::NotUtf8)
    );
}

#[test]
fn cwe_1287_an_unknown_format_tag_is_refused() {
    assert!(parse(&line("a", "-")).is_ok());
    assert_eq!(
        parse(&line("a", "-").replace("\tjpeg\t", "\tpng\t")),
        Err(ManifestError::Field {
            line: 1,
            column: "format"
        })
    );
}

/// Records which names reach the store.
struct Recording(RefCell<Vec<String>>);

impl ByteStore for Recording {
    fn read(&self, name: &str, _: usize) -> Result<Vec<u8>, StoreError> {
        self.0.borrow_mut().push(name.to_string());
        Ok(Vec::new())
    }
}

#[test]
fn cwe_22_traversal_names_never_reach_the_store() {
    // Unguarded, a join climbs out of the root.
    assert!(std::path::Path::new("/corpus")
        .join("../etc/passwd")
        .components()
        .any(|c| c == std::path::Component::ParentDir));
    let store = Recording(RefCell::new(Vec::new()));
    for name in [
        "../x",
        "/etc/passwd",
        "a/../../x",
        "..\\x",
        "%2e%2e/x",
        "a\0b",
        "C:\\x",
        "file::$DATA",
    ] {
        assert_eq!(
            read_bounded(&store, name, 1),
            Err(StoreError::BadName),
            "{name}"
        );
        assert_eq!(check_name(name), Err(StoreError::BadName));
        assert!(parse(&line("a", "-").replace("in/a", name)).is_err());
    }
    assert!(store.0.borrow().is_empty());
}

#[test]
fn cwe_354_a_tampered_fixture_is_refused() {
    let mut store = MemoryStore::new();
    let digest = coding_adventures_sha256::sha256_hex(b"truth");
    store.insert("ref", b"trutj".to_vec());
    // Without the digest the tampered bytes would be the new truth.
    assert_eq!(read_bounded(&store, "ref", 9), Ok(b"trutj".to_vec()));
    assert_eq!(
        read_verified(&store, "ref", &digest, 9),
        Err(CorpusError::DigestMismatch)
    );
}
