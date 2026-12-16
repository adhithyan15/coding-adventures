//! Canonical params, the slug, the brick key, and the blob encodings (ING05 2.2 and 2.3).
#![allow(clippy::unwrap_used)]

use brick_kit::blob::{
    self, image, image_bytes, table, table_bytes, MAX_IMAGE_WORDS, MAX_TABLE_RECORDS,
};
use brick_kit::{module_sha_grammar, BlobError, BrickKey, Params, TableRecord};
use hw_proof::brick::{CiteLine, ClaimLine};

fn sha(c: char) -> String {
    format!("hnlf-sha256:{}", c.to_string().repeat(64))
}

#[test]
fn params_are_canonical_whatever_the_order_they_were_added_in() {
    let a = Params::new()
        .int("width", 4)
        .int("regs", 16)
        .flag("signed", true);
    let b = Params::new()
        .flag("signed", true)
        .int("regs", 16)
        .int("width", 4);
    assert_eq!(a.canonical().unwrap(), "regs=16;signed=1;width=4");
    assert_eq!(a.canonical().unwrap(), b.canonical().unwrap());
    // The spec's own example (the field names of `RegFileCfg`).
    let rf = Params::new()
        .int("regs", 16)
        .int("width", 4)
        .int("read_ports", 1)
        .int("write_ports", 2);
    assert_eq!(
        rf.canonical().unwrap(),
        "read_ports=1;regs=16;width=4;write_ports=2"
    );
    // The defaulted parameter is still there: a default is a value like any other.
    let with_default = Params::new().int("width", 4).token("style", "ripple");
    assert_eq!(with_default.canonical().unwrap(), "style=ripple;width=4");
}

#[test]
fn params_refuse_what_the_grammar_refuses() {
    assert!(Params::new().canonical().is_err(), "at least one pair");
    assert!(Params::new().int("w", 1).int("w", 1).canonical().is_err());
    assert!(Params::new().int("W", 1).canonical().is_err());
    assert!(Params::new().int("", 1).canonical().is_err());
    assert!(Params::new().token("mode", "Fast").canonical().is_err());
    assert!(Params::new().token("mode", "a b").canonical().is_err());
    assert!(Params::new().token("mode", "a;b=c").canonical().is_err());
    assert!(Params::new().token("mode", "").canonical().is_err());
    // A word a receipt never contains, as a key or as a value.
    assert!(Params::new().token("mode", "proved").canonical().is_err());
    assert!(Params::new().int("proved", 1).canonical().is_err());
    // Leading zeros cannot be written with `int`, but can be said with `token`: refused.
    assert!(Params::new().token("w", "01").canonical().is_err());
    // Too long.
    let long = "a".repeat(600);
    assert!(Params::new().token("k", &long).canonical().is_err());
}

#[test]
fn a_blob_param_is_a_digest_value() {
    let b = image(&[1, 2, 3], 8).unwrap();
    let p = Params::new().int("data_w", 8).blob("image", &b);
    assert_eq!(
        p.canonical().unwrap(),
        "data_w=8;image=sha256:894b54ec14f8296630a966f68ce4a5407be8805ba31e0aaafea328a8753bb396"
    );
    // The slug of a long params string is the first 12 hex digits of its digest.
    let params = p.canonical().unwrap();
    let key = BrickKey::new("rom-image", 1, &params, &sha('a')).unwrap();
    let slug = key.slug();
    assert_eq!(slug.len(), 12);
    assert!(slug.bytes().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(slug, hw_proof::brick::slug(&params).unwrap());
}

#[test]
fn the_slug_is_the_pairs_without_punctuation_when_it_is_short() {
    let key = BrickKey::new(
        "regfile",
        1,
        "read_ports=1;regs=16;width=4;write_ports=2",
        &sha('b'),
    )
    .unwrap();
    assert_eq!(key.slug(), "readports1regs16width4writeports2");
    assert_eq!(
        key.claim_prefix(),
        "gate/brick/regfile/readports1regs16width4writeports2"
    );
    // Exactly 40 bytes stays literal; 41 turns into a digest.
    let forty = format!("{}=1", "a".repeat(38)); // 38 + 1 = 39 + ... = key 38, value 1 => 39
    assert_eq!(
        BrickKey::new("t", 1, &forty, &sha('c'))
            .unwrap()
            .slug()
            .len(),
        39
    );
    let k40 = format!("{}=11", "a".repeat(38));
    assert_eq!(
        BrickKey::new("t", 1, &k40, &sha('c')).unwrap().slug().len(),
        40
    );
    let k41 = format!("{}=111", "a".repeat(38));
    assert_eq!(
        BrickKey::new("t", 1, &k41, &sha('c')).unwrap().slug().len(),
        12
    );
}

#[test]
fn the_key_validates_every_part_and_orders_by_name_then_version_then_params() {
    assert!(BrickKey::new("ripple-adder", 1, "width=4", &sha('a')).is_ok());
    assert!(BrickKey::new("Ripple", 1, "width=4", &sha('a')).is_err());
    assert!(BrickKey::new("ripple-adder", 0, "width=4", &sha('a')).is_err());
    assert!(BrickKey::new("ripple-adder", 1, "width=04", &sha('a')).is_err());
    assert!(BrickKey::new("ripple-adder", 1, "width=4", "sha256:abc").is_err());
    assert!(BrickKey::new("ripple-adder", 1, "width=4", &sha('a').to_uppercase()).is_err());
    let a = BrickKey::new("a", 2, "w=1", &sha('a')).unwrap();
    let b = BrickKey::new("a", 10, "w=1", &sha('a')).unwrap();
    let c = BrickKey::new("b", 1, "w=1", &sha('a')).unwrap();
    assert!(a < b && b < c);
    assert_eq!(
        a.to_string(),
        format!("a v2 params w=1 module-sha {}", sha('a'))
    );
    assert!(module_sha_grammar(&sha('f')).is_ok());
    assert!(module_sha_grammar("hnlf-sha256:").is_err());
    assert!(module_sha_grammar(&format!("{}0", sha('f'))).is_err());
}

#[test]
fn row_ids_stay_inside_the_brick_family() {
    let key = BrickKey::new("ripple-adder", 1, "width=4", &sha('a')).unwrap();
    assert_eq!(
        key.row_id("inv/base").unwrap(),
        "gate/brick/ripple-adder/width4/inv/base"
    );
    for bad in ["", "..", "a//b", "/a", "a/", "a b", "proved", "a/../b", "."] {
        assert!(key.row_id(bad).is_err(), "{bad:?}");
    }
    // 16 segments is the cap: the prefix is 4 (`gate/brick/<name>/<slug>`).
    let twelve = ["a"; 12].join("/");
    assert!(key.row_id(&twelve).is_ok());
    let thirteen = ["a"; 13].join("/");
    assert!(key.row_id(&thirteen).is_err());
}

#[test]
fn a_key_can_be_read_from_a_claim_or_a_citation() {
    let claim = ClaimLine {
        name: "ripple-adder".to_string(),
        version: 1,
        params: "width=4".to_string(),
        module_sha: sha('a'),
        kind: hw_proof::BrickKind::Comb,
        requires: vec!["gate/brick/ripple-adder/width4/miter".to_string()],
        claim_sha: "0".repeat(64),
    };
    let cite = CiteLine {
        name: "ripple-adder".to_string(),
        version: 1,
        params: "width=4".to_string(),
        module: "adder".to_string(),
        module_sha: sha('a'),
        claim_sha: "0".repeat(64),
        relies: claim.requires.clone(),
    };
    assert_eq!(BrickKey::of_claim(&claim), BrickKey::of_cite(&cite));
}

// ------------------------------------------------------------------------------ blobs --

#[test]
fn an_image_encodes_as_little_endian_words_of_the_declared_width() {
    assert_eq!(image_bytes(&[1, 2, 3], 8).unwrap(), vec![1, 2, 3]);
    assert_eq!(
        image_bytes(&[0x0123, 0x0FFF], 12).unwrap(),
        vec![0x23, 0x01, 0xFF, 0x0F]
    );
    assert_eq!(image_bytes(&[1], 64).unwrap(), vec![1, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(image_bytes(&[u64::MAX], 64).unwrap(), vec![0xff; 8]);
    assert_eq!(image_bytes(&[0x1_0000], 17).unwrap(), vec![0, 0, 1]);
    // Known digest: sha256 of `brick-blob 1\nimage 1\n` then the bytes 01 02 03.
    assert_eq!(
        image(&[1, 2, 3], 8).unwrap().digest(),
        "894b54ec14f8296630a966f68ce4a5407be8805ba31e0aaafea328a8753bb396"
    );
    assert_eq!(
        image(&[1, 2, 3], 8).unwrap().param_value(),
        "sha256:894b54ec14f8296630a966f68ce4a5407be8805ba31e0aaafea328a8753bb396"
    );
    assert_eq!(image(&[1, 2, 3], 8).unwrap().name_tag(), "894b54ec14f8");
}

#[test]
fn trailing_zero_words_do_not_change_the_key_but_inner_ones_do() {
    let base = image(&[5, 0, 7], 8).unwrap();
    assert_eq!(base, image(&[5, 0, 7, 0, 0, 0], 8).unwrap());
    assert_ne!(base, image(&[5, 7], 8).unwrap());
    assert_ne!(base, image(&[0, 5, 0, 7], 8).unwrap());
    // An all-zero image is the empty image: it digests the empty byte string.
    assert_eq!(
        image(&[0, 0, 0], 8).unwrap().digest(),
        "1d0def50fa0eac8c87e1cb46e0601f722f041c8c4e01df0f66bdece220ecfbbe"
    );
    assert_eq!(image(&[], 8).unwrap(), image(&[0], 8).unwrap());
}

#[test]
fn an_image_that_does_not_fit_is_refused() {
    assert_eq!(image(&[1], 0).unwrap_err(), BlobError::Width);
    assert_eq!(image(&[1], 65).unwrap_err(), BlobError::Width);
    assert_eq!(image(&[1, 256], 8).unwrap_err(), BlobError::WordTooWide(1));
    assert_eq!(image(&[0x1000], 12).unwrap_err(), BlobError::WordTooWide(0));
    assert!(image(&[u64::MAX], 63).is_err());
    assert!(image(&[u64::MAX], 64).is_ok());
    let big = vec![0u64; MAX_IMAGE_WORDS + 1];
    assert_eq!(image(&big, 8).unwrap_err(), BlobError::TooLarge);
    // At the cap it is accepted (and all-zero, so it trims to nothing).
    assert!(image(&big[..MAX_IMAGE_WORDS], 8).is_ok());
}

#[test]
fn a_table_is_sorted_aligned_and_free_of_overlap() {
    let a = TableRecord {
        base: 0,
        size: 16,
        select: 1,
    };
    let b = TableRecord {
        base: 16,
        size: 16,
        select: 2,
    };
    let c = TableRecord {
        base: 64,
        size: 64,
        select: 3,
    };
    assert_eq!(table(&[a, b, c]).unwrap(), table(&[c, a, b]).unwrap());
    assert_eq!(
        table(&[a, b]).unwrap().digest(),
        "993cb6c032663209ebadc4cb6d267665535bc731f7b8b705a5b4b8391253de3b"
    );
    let bytes = table_bytes(&[b, a]).unwrap();
    assert_eq!(&bytes[..8], &0u64.to_le_bytes());
    assert_eq!(&bytes[8..16], &16u64.to_le_bytes());
    assert_eq!(&bytes[16..24], &1u64.to_le_bytes());
    assert_eq!(bytes.len(), 48);
    // A different `select` is a different table.
    let a2 = TableRecord { select: 9, ..a };
    assert_ne!(table(&[a, b]).unwrap(), table(&[a2, b]).unwrap());
    // The empty table is a table.
    assert!(table(&[]).is_ok());
}

#[test]
fn a_table_that_overlaps_or_is_misaligned_never_gets_a_key() {
    let rec = |base, size| TableRecord {
        base,
        size,
        select: 0,
    };
    // Misaligned: size 0, size not a power of two, base not a multiple of its size.
    for (i, r) in [rec(0, 0), rec(0, 3), rec(4, 8), rec(1, 2), rec(u64::MAX, 2)]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            table(&[r]).unwrap_err(),
            BlobError::Misaligned(0),
            "case {i}"
        );
    }
    assert_eq!(
        table(&[rec(0, 16), rec(7, 1)]).unwrap_err(),
        BlobError::Overlap(0, 1)
    );
}

#[test]
fn overlap_is_reported_with_the_callers_own_indices() {
    let rec = |base, size| TableRecord {
        base,
        size,
        select: 0,
    };
    // Nested.
    assert_eq!(
        table(&[rec(64, 64), rec(0, 128)]).unwrap_err(),
        BlobError::Overlap(1, 0)
    );
    // Equal.
    assert!(matches!(
        table(&[rec(0, 8), rec(0, 8)]).unwrap_err(),
        BlobError::Overlap(..)
    ));
    // A gap-free neighbour pair is fine; one address of overlap is not.
    assert!(table(&[rec(0, 8), rec(8, 8)]).is_ok());
    // The very top of the address space aligns without overflow.
    assert!(table(&[rec(u64::MAX - 7, 8), rec(0, 8)]).is_ok());
    assert!(table(&[rec(1 << 63, 1 << 63), rec(0, 1 << 63)]).is_ok());
}

#[test]
fn a_table_has_a_record_cap() {
    let recs: Vec<TableRecord> = (0..=MAX_TABLE_RECORDS as u64)
        .map(|i| TableRecord {
            base: i,
            size: 1,
            select: 0,
        })
        .collect();
    assert_eq!(table(&recs).unwrap_err(), BlobError::TooLarge);
    assert!(table(&recs[..MAX_TABLE_RECORDS]).is_ok());
}

#[test]
fn blob_errors_say_what_is_wrong() {
    for (e, word) in [
        (BlobError::Width, "1 to 64"),
        (BlobError::TooLarge, "too many"),
        (BlobError::WordTooWide(3), "word 3"),
        (BlobError::Misaligned(2), "record 2"),
        (BlobError::Overlap(0, 1), "0 and 1"),
    ] {
        assert!(e.to_string().contains(word), "{e}");
    }
    let _ = blob::MAX_TABLE_RECORDS;
}

#[test]
fn params_cannot_smuggle_a_joiner_in_a_key_or_a_value() {
    // Before the fix each of these printed as two pairs, so two parameter sets shared a string.
    let two = Params::new().int("a", 1).int("b", 2).canonical().unwrap();
    assert_eq!(two, "a=1;b=2");
    for p in [
        Params::new().int("a=1;b", 2),
        Params::new().token("mode", "a;z=c"),
        Params::new().token("mode", "a;z"),
        Params::new().token("mode", "a=b"),
        Params::new().token("a=b", "c"),
        Params::new().token("a;b", "c"),
        Params::new().token("a b", "c"),
        Params::new().token("", "c"),
    ] {
        assert!(p.canonical().is_err(), "{p:?}");
    }
    // The old test case that passed for the wrong reason (`a;b=c` fails the whole-string
    // grammar too): still refused, now by the key rule.
    assert!(Params::new().token("a;b", "c").canonical().is_err());
}

#[test]
fn the_blob_domains_are_separated() {
    // Same bytes under two word sizes.
    assert_ne!(image(&[0x0201], 16).unwrap(), image(&[1, 2], 8).unwrap());
    // An image and a table whose canonical bytes coincide.
    assert_eq!(
        image_bytes(&[0, 16, 1], 64).unwrap(),
        table_bytes(&[TableRecord {
            base: 0,
            size: 16,
            select: 1
        }])
        .unwrap()
    );
    assert_ne!(
        image(&[0, 16, 1], 64).unwrap(),
        table(&[TableRecord {
            base: 0,
            size: 16,
            select: 1
        }])
        .unwrap()
    );
    // The empty image, the empty table and sha256("") are three digests.
    let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let (i, t) = (image(&[0, 0], 8).unwrap(), table(&[]).unwrap());
    assert_ne!(i, t);
    assert_ne!(i.digest(), empty);
    assert_ne!(t.digest(), empty);
}

#[test]
fn the_version_and_digest_grammars_are_the_receipt_readers() {
    use brick_kit::key::version_word;
    assert_eq!(version_word("v1").unwrap(), 1);
    assert_eq!(version_word("v4294967295").unwrap(), u32::MAX);
    for bad in [
        "",
        "v",
        "v0",
        "v01",
        "1",
        "V1",
        "v4294967296",
        "v 1",
        "v1\n",
        "v-1",
    ] {
        assert!(version_word(bad).is_err(), "{bad:?}");
    }
    assert!(module_sha_grammar("hnlf-sha256:00 x").is_err());
    assert!(module_sha_grammar("").is_err());
}

#[test]
fn an_image_digest_binds_neither_depth_nor_exact_width() {
    // Pinned: depth and data width must be their own params keys.
    assert_eq!(image(&[1], 8).unwrap(), image(&[1, 0, 0, 0], 8).unwrap());
    assert_eq!(image(&[1], 5).unwrap(), image(&[1], 8).unwrap());
    assert_ne!(image(&[1], 8).unwrap(), image(&[1], 9).unwrap());
}
