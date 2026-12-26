//! Parsing, naming, sources and the hand assembler.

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

use gallery_corpus::cases::{Fill, GifCase, Restart, Sampling, GIF_CASES};
use gallery_corpus::gif::{assemble, AssembleError};
use gallery_corpus::manifest::{read_verified, valid_id};
use gallery_corpus::sources::{gif_source, jpeg_source, xorshift};
use gallery_corpus::{
    check_name, read_bounded, ByteStore, CorpusError, Format, Manifest, ManifestError,
    ManifestLimits, MemoryStore, StoreError,
};
use support::line;

fn parse(text: &str) -> Result<Manifest, ManifestError> {
    Manifest::parse(text.as_bytes(), &ManifestLimits::default())
}

#[test]
fn a_good_manifest_parses_and_comments_are_ignored() {
    let text = format!("# header\n\n{}{}", line("a", "-"), line("b", "a"));
    let manifest = parse(&text).unwrap();
    assert_eq!(manifest.cases().len(), 2);
    assert_eq!(manifest.case("b").unwrap().twin.as_deref(), Some("a"));
    assert_eq!(manifest.case("z"), None);
    assert_eq!(Format::Jpeg.name(), "jpeg");
    assert_eq!(Format::Gif.name(), "gif");
    let gif = line("g", "-")
        .replace("\tjpeg\t", "\tgif\t")
        .replace("\tyes\t", "\tno\t");
    let case = parse(&gif).unwrap().cases()[0].clone();
    assert_eq!((case.format, case.supported), (Format::Gif, false));
}

#[test]
fn every_bad_column_is_named() {
    let good = line("a", "-");
    let columns: Vec<&str> = good.trim_end().split('\t').collect();
    let bad = [
        (0, "a/b", "id"),
        (1, "bmp", "format"),
        (2, "../x", "input"),
        (3, "abc", "input_sha256"),
        (4, "/etc", "reference"),
        (5, &"A".repeat(64), "reference_sha256"),
        (6, "0", "width"),
        (6, "-1", "width"),
        (7, "4097", "height"),
        (8, "maybe", "supported"),
        (9, "..", "twin"),
    ];
    for (index, value, column) in bad {
        let mut changed = columns.clone();
        changed[index] = value;
        assert_eq!(
            parse(&changed.join("\t")),
            Err(ManifestError::Field { line: 1, column }),
            "{column}"
        );
    }
}

#[test]
fn structural_errors_are_typed_and_carry_the_line() {
    let a = line("a", "-");
    assert_eq!(parse("x\ty"), Err(ManifestError::Columns { line: 1 }));
    assert_eq!(
        parse(&format!("{a}{a}")),
        Err(ManifestError::DuplicateId { line: 2 })
    );
    assert_eq!(
        parse(&line("b", "zz")),
        Err(ManifestError::UnknownTwin { line: 1 })
    );
    // A twin of another format does not count.
    let other = a.replace("\tjpeg\t", "\tgif\t");
    assert_eq!(
        parse(&format!("{other}{}", line("b", "a"))),
        Err(ManifestError::UnknownTwin { line: 2 })
    );
    assert_eq!(
        Manifest::parse(b"\xff", &ManifestLimits::default()),
        Err(ManifestError::NotUtf8)
    );
}

#[test]
fn errors_say_what_happened() {
    let manifest_errors = [
        ManifestError::TooLong,
        ManifestError::NotUtf8,
        ManifestError::TooManyCases,
        ManifestError::Columns { line: 3 },
        ManifestError::Field {
            line: 3,
            column: "id",
        },
        ManifestError::DuplicateId { line: 3 },
        ManifestError::UnknownTwin { line: 3 },
    ];
    for error in manifest_errors {
        assert!(error.to_string().contains("manifest"), "{error}");
        let wrapped = CorpusError::Manifest(error);
        assert!(wrapped.to_string().starts_with("corpus: "));
        assert!(std::error::Error::source(&wrapped).is_some());
    }
    for error in [
        StoreError::BadName,
        StoreError::NotFound,
        StoreError::TooLarge { limit: 1 },
        StoreError::Io,
    ] {
        let wrapped = CorpusError::Store(error);
        assert!(wrapped.to_string().ends_with(&error.to_string()));
        assert!(std::error::Error::source(&wrapped).is_some());
    }
    assert!(CorpusError::DigestMismatch.to_string().contains("digest"));
    assert!(std::error::Error::source(&CorpusError::DigestMismatch).is_none());
    for error in [
        AssembleError::Empty,
        AssembleError::Palette,
        AssembleError::Length,
        AssembleError::Index,
    ] {
        assert!(!error.to_string().is_empty());
    }
}

#[test]
fn names_and_the_memory_store() {
    for good in ["a", "a/b.c", "jpeg/420-r0-1x1.jpg", &"a".repeat(200)] {
        assert_eq!(check_name(good), Ok(()), "{good}");
    }
    for bad in [
        "",
        "/a",
        "a/",
        "a//b",
        "..",
        "a/..",
        ".hidden",
        "-x",
        "a\\b",
        "c:x",
        "a b",
        "é",
        &"a".repeat(201),
    ] {
        assert_eq!(check_name(bad), Err(StoreError::BadName), "{bad}");
    }
    assert!(valid_id("a-1"));
    assert!(!valid_id("a/b"));
    let mut store = MemoryStore::new();
    store.insert("k", vec![1, 2]);
    assert_eq!(store.read("k", 2), Ok(vec![1, 2]));
    assert_eq!(store.read("k", 1), Err(StoreError::TooLarge { limit: 1 }));
    assert_eq!(store.read("z", 1), Err(StoreError::NotFound));
    assert_eq!(read_bounded(&store, "..", 9), Err(StoreError::BadName));
}

#[test]
fn load_and_verified_read() {
    let store = support::small_store();
    let manifest = Manifest::load(&store, "manifest.tsv", &ManifestLimits::default()).unwrap();
    let case = &manifest.cases()[0];
    assert_eq!(
        read_verified(&store, &case.input, &case.input_sha256, 9),
        Ok(b"a".to_vec())
    );
    assert_eq!(
        read_verified(&store, &case.input, &case.reference_sha256, 9),
        Err(CorpusError::DigestMismatch)
    );
    assert_eq!(
        Manifest::load(&store, "nope", &ManifestLimits::default()),
        Err(CorpusError::Store(StoreError::NotFound))
    );
    assert_eq!(
        Manifest::load(&store, "in/a", &ManifestLimits::default()),
        Err(CorpusError::Manifest(ManifestError::Columns { line: 1 }))
    );
}

#[test]
fn case_vocabulary() {
    let cell = gallery_corpus::cases::JpegCase {
        sampling: Sampling::S420,
        restart: Restart::EveryMcu,
        width: 9,
        height: 7,
    };
    assert_eq!(cell.id(), "jpeg-420-rmcu-9x7");
    assert_eq!(cell.twin_id().as_deref(), Some("jpeg-420-r0-9x7"));
    assert_eq!(
        cell.cjpeg_args(),
        ["-quality", "90", "-sample", "2x2", "-restart", "1B"]
    );
    assert_eq!(GIF_CASES[0].id(), "gif-solid-2c-1x1");
}

#[test]
fn sources_are_the_documented_pictures() {
    let ppm = jpeg_source(2, 2).unwrap();
    assert_eq!(
        ppm,
        b"P6\n2 2\n255\n\x00\x00\x00\x07\x01\x01\x03\x01\x0b\x0a\x02\x0c"
    );
    assert_eq!(jpeg_source(0, 1), None);
    assert_eq!(jpeg_source(1, 1025), None);
    assert_ne!(xorshift(7), 7);
    let case = |fill, colours| GifCase {
        width: 4,
        height: 1,
        colours,
        fill,
    };
    assert!(gif_source(case(Fill::Ramp, 4))
        .unwrap()
        .ends_with(&[0, 85, 170, 255]));
    assert!(gif_source(case(Fill::Solid, 2))
        .unwrap()
        .ends_with(&[255; 4]));
    assert_eq!(gif_source(case(Fill::Noise, 256)).unwrap().len(), 11 + 4);
    for bad in [
        case(Fill::Noise, 1),
        case(Fill::Noise, 257),
        case(Fill::Noise, 0),
    ] {
        assert_eq!(gif_source(bad), None);
    }
    let wide = GifCase {
        width: 0,
        ..case(Fill::Ramp, 2)
    };
    assert_eq!(gif_source(wide), None);
}

#[test]
fn the_assembler_writes_the_bytes_the_standard_predicts() {
    // One pixel, two colours: clear(4) literal(1) end(5), three bits each.
    // LSB first: 4 -> 100, 1 -> 001, 5 -> 101  =  0x4C 0x01, then padding.
    let file = assemble(1, 1, &[[0, 0, 0], [255, 0, 0]], &[1]).unwrap();
    assert_eq!(&file[..13], b"GIF89a\x01\x00\x01\x00\xf0\x00\x00");
    assert_eq!(&file[13..19], &[0, 0, 0, 255, 0, 0]);
    assert_eq!(&file[19..29], b"\x2c\0\0\0\0\x01\0\x01\0\0");
    assert_eq!(file[29], 2);
    let length = usize::from(file[30]);
    assert_eq!(&file[31..33], &[0x4C, 0x01]);
    assert_eq!(&file[31 + length..], &[0, 0x3B]);
}

#[test]
fn the_assembler_refuses_what_it_cannot_hold() {
    let two = [[0; 3], [1; 3]];
    assert_eq!(assemble(0, 1, &two, &[]), Err(AssembleError::Empty));
    assert_eq!(assemble(1, 0, &two, &[]), Err(AssembleError::Empty));
    assert_eq!(assemble(1, 1, &two[..1], &[0]), Err(AssembleError::Palette));
    assert_eq!(
        assemble(1, 1, &vec![[0; 3]; 257], &[0]),
        Err(AssembleError::Palette)
    );
    assert_eq!(assemble(2, 1, &two, &[0]), Err(AssembleError::Length));
    assert_eq!(assemble(1, 1, &two, &[2]), Err(AssembleError::Index));
}
