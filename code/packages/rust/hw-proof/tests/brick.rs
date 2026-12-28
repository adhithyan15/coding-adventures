//! Brick claims (ING05 section 2, slice K1b): the id family, the trailer, the `brick-claim` and
//! `brick-cite` lines, and what `check` refuses.
//!
//! The fixtures are real: a combinational brick (a 4-bit adder, one claim: `miter` and
//! `exhaustive`) and a sequential brick (the mod-3 counter: reset, invariant base and step, and
//! a step claim under the invariant) are proved by `gen`, the claim lines are *derived* from
//! the rows, and a chip receipt that cites the adder is built around them. Then every position
//! of every line is damaged, one at a time, and the result must be a typed error, never a panic.

mod common;
use common::*;
use hw_proof::brick::{
    claim_sha, derive_claim, parse_receipt, parse_row_line, spec_source_of_files,
    verify_chip_cites, verify_cite, verify_claims, with_lines, BrickReceipt, BrickTag, CiteLine,
    ClaimLine,
};
use hw_proof::{BrickError, BrickKind, Claim, Code, Job, Limits};

const ADDER: &str = "gate/brick/ripple-adder/width4";
const COUNTER: &str = "gate/brick/mod3-counter/states3";

fn adder_tag() -> BrickTag {
    BrickTag::new("ripple-adder", 1, "width=4", None).unwrap()
}

fn counter_tag(contract: Option<&str>) -> BrickTag {
    BrickTag::new("mod3-counter", 1, "states=3", contract).unwrap()
}

/// The adder brick receipt text (no claim line yet).
fn adder_receipt() -> String {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb(ADDER, "adder spec v1", &spec)
        .with_native(adder_native(4))
        .with_brick(adder_tag());
    let jobs = [Job { claim, net: &net }];
    hw_proof::gen("brick", &Limits::default(), &jobs)
        .unwrap()
        .text
}

/// The counter brick receipt text: reset, invariant, step under the invariant.
fn counter_receipt(contract: Option<&str>) -> String {
    let net = counter_spare(false);
    let (rst, not3, spec) = (RstInput, NotThree, CounterSpec);
    let reset = Claim::reset(
        &format!("{COUNTER}/reset"),
        "reset spec",
        &rst,
        &[false, false],
    )
    .with_brick(counter_tag(contract));
    let inv: Claim = Claim::invariant(&format!("{COUNTER}/inv"), "inv spec", &rst)
        .with_predicate(&not3)
        .into();
    let inv = inv.with_brick(counter_tag(contract));
    let step = Claim::step(&format!("{COUNTER}/step"), "counter spec", &spec)
        .with_inv(
            &format!("{COUNTER}/inv"),
            &format!("{COUNTER}/reset"),
            &not3,
        )
        .with_rst(&rst)
        .with_brick(counter_tag(contract));
    let jobs = [
        Job {
            claim: reset,
            net: &net,
        },
        Job {
            claim: inv,
            net: &net,
        },
        Job {
            claim: step,
            net: &net,
        },
    ];
    hw_proof::gen("brick", &Limits::default(), &jobs)
        .unwrap()
        .text
}

fn rows_of(text: &str) -> Vec<hw_proof::brick::RowLine> {
    parse_receipt(text).unwrap().rows
}

/// The adder receipt with its derived claim line.
fn adder_brick() -> (String, ClaimLine) {
    let text = adder_receipt();
    let claim = derive_claim(
        &rows_of(&text),
        "ripple-adder",
        1,
        "width=4",
        BrickKind::Comb,
    )
    .unwrap();
    let full = with_lines(&text, &[claim.render().unwrap()]).unwrap();
    (full, claim)
}

fn counter_brick() -> (String, ClaimLine) {
    let text = counter_receipt(None);
    let claim = derive_claim(
        &rows_of(&text),
        "mod3-counter",
        1,
        "states=3",
        BrickKind::Seq,
    )
    .unwrap();
    let full = with_lines(&text, &[claim.render().unwrap()]).unwrap();
    (full, claim)
}

/// A chip receipt (chip token `chip1`) whose rows are a plain adder claim, plus a citation.
fn chip_with_cite(claim: &ClaimLine) -> (String, CiteLine) {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let job = Job {
        claim: Claim::comb("gate/chip1/adder", "adder spec v1", &spec),
        net: &net,
    };
    let text = hw_proof::gen("chip1", &Limits::default(), &[job])
        .unwrap()
        .text;
    let cite = CiteLine {
        name: claim.name.clone(),
        version: claim.version,
        params: claim.params.clone(),
        module: "adder".into(),
        module_sha: claim.module_sha.clone(),
        claim_sha: claim.claim_sha.clone(),
        relies: claim.requires.clone(),
    };
    (with_lines(&text, &[cite.render().unwrap()]).unwrap(), cite)
}

// ------------------------------------------------------------------ the id family --

#[test]
fn the_engine_accepts_the_brick_id_family_with_chip_token_brick() {
    let text = adder_receipt();
    assert!(text.starts_with("hw-proof 1\nchip brick\n"));
    let ids: Vec<String> = rows_of(&text).into_iter().map(|r| r.id).collect();
    assert_eq!(
        ids,
        [format!("{ADDER}/miter"), format!("{ADDER}/exhaustive")]
    );
    // Every row ends with the brick trailer, and a block row prints the kind `block`.
    for line in text.lines().filter(|l| l.starts_with("claim ")) {
        assert!(
            line.ends_with(
                " kind block bounded - cites - brick ripple-adder v1 params width=4 contract -"
            ),
            "{line}"
        );
    }
}

#[test]
fn a_brick_claim_needs_the_brick_chip_and_the_chip_token_needs_a_brick_claim() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let l = Limits::default();
    let run = |chip: &str, id: &str, tag: Option<BrickTag>| {
        let c = Claim::comb(id, "s", &spec);
        let c = match tag {
            Some(t) => c.with_brick(t),
            None => c,
        };
        hw_proof::gen(
            chip,
            &l,
            &[Job {
                claim: c,
                net: &net,
            }],
        )
    };
    // A tag in a chip receipt; no tag under the chip token; an id outside the tag's prefix.
    for (chip, id, tag) in [
        ("chip1", "gate/chip1/x", Some(adder_tag())),
        ("brick", ADDER, None),
        ("brick", "gate/brick/ripple-adder/width8", Some(adder_tag())),
        ("brick", "gate/brick/other/width4", Some(adder_tag())),
        (
            "brick",
            "gate/brick/ripple-adder/width4x",
            Some(adder_tag()),
        ),
        ("brick", "gate/brick/ripple-adder", Some(adder_tag())),
    ] {
        let e = run(chip, id, tag).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{chip} {id}: {e}");
    }
    assert!(run("brick", &format!("{ADDER}/sub"), Some(adder_tag())).is_ok());
    assert!(run("brick", ADDER, Some(adder_tag())).is_ok());
}

#[test]
fn a_chip_receipt_without_bricks_is_byte_for_byte_what_it_was() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let job = Job {
        claim: Claim::comb("gate/chip1/adder", "adder spec v1", &spec),
        net: &net,
    };
    let text = hw_proof::gen("chip1", &Limits::default(), &[job])
        .unwrap()
        .text;
    assert!(
        !text.contains("brick"),
        "no brick word in a chip receipt:\n{text}"
    );
    for line in text.lines().filter(|l| l.starts_with("claim ")) {
        assert!(
            line.ends_with(" label sat-drat_checked")
                || line.ends_with("exhaustive_full")
                || !line.contains(" kind "),
            "{line}"
        );
    }
}

// ----------------------------------------------------------------------- round trips --

#[test]
fn the_comb_brick_round_trips_through_the_reader_and_the_verifier() {
    let (text, claim) = adder_brick();
    assert_eq!(
        claim.requires,
        [format!("{ADDER}/exhaustive"), format!("{ADDER}/miter")]
    );
    let parsed = parse_receipt(&text).unwrap();
    assert_eq!(parsed.chip, "brick");
    assert_eq!(parsed.claims, std::slice::from_ref(&claim));
    let verified = verify_claims(&parsed).unwrap();
    assert_eq!(verified.len(), 1);
    assert_eq!(verified[0].contract, None);
    // The line is canonical: render(parse(line)) == line.
    let line = claim.render().unwrap();
    assert_eq!(ClaimLine::parse(&line).unwrap().render().unwrap(), line);
    // claim-sha is the digest of exactly the listed rows, in id order.
    let rows = parsed.rows.iter().collect::<Vec<_>>();
    assert_eq!(claim_sha(claim.kind, &rows).unwrap(), claim.claim_sha);
    let mut reversed = rows.clone();
    reversed.reverse();
    assert_eq!(
        claim_sha(claim.kind, &reversed).unwrap(),
        claim.claim_sha,
        "order of the list is irrelevant"
    );
    assert!(
        claim_sha(claim.kind, &[rows[0], rows[0]]).is_err(),
        "a row listed twice"
    );
}

#[test]
fn the_sequential_brick_lists_reset_step_and_every_invariant_row() {
    let (text, claim) = counter_brick();
    assert_eq!(
        claim.requires,
        [
            format!("{COUNTER}/inv/base"),
            format!("{COUNTER}/inv/step"),
            format!("{COUNTER}/reset"),
            format!("{COUNTER}/step/exhaustive"),
            format!("{COUNTER}/step/miter"),
        ]
    );
    let parsed = parse_receipt(&text).unwrap();
    verify_claims(&parsed).unwrap();
    // A contract digest travels on every row and in the claim-sha.
    let digest = "ab".repeat(32);
    let with = counter_receipt(Some(&digest));
    assert!(with
        .lines()
        .filter(|l| l.starts_with("claim "))
        .all(|l| l.ends_with(&format!(" contract sha256:{digest}"))));
    let c2 = derive_claim(
        &rows_of(&with),
        "mod3-counter",
        1,
        "states=3",
        BrickKind::Seq,
    )
    .unwrap();
    assert_ne!(
        c2.claim_sha, claim.claim_sha,
        "the contract is inside the digest"
    );
    let v = verify_claims(
        &parse_receipt(&with_lines(&with, &[c2.render().unwrap()]).unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(v[0].contract.as_deref(), Some(digest.as_str()));
}

#[test]
fn a_chip_receipt_citing_the_brick_round_trips() {
    let (brick_text, claim) = adder_brick();
    let (chip_text, cite) = chip_with_cite(&claim);
    let chip = parse_receipt(&chip_text).unwrap();
    assert_eq!(chip.chip, "chip1");
    assert_eq!(chip.cites, std::slice::from_ref(&cite));
    let line = cite.render().unwrap();
    assert_eq!(CiteLine::parse(&line).unwrap(), cite);
    assert!(!line.contains("method") && !line.contains("verdict") && !line.contains("cnf"));
    let brick = parse_receipt(&brick_text).unwrap();
    verify_chip_cites(&chip, std::slice::from_ref(&brick)).unwrap();
    // A citation may rely on a subset.
    let mut part = cite.clone();
    part.relies = vec![claim.requires[1].clone()];
    let verified = verify_claims(&brick).unwrap();
    assert!(verify_cite(&part, &verified).is_ok());
}

// ------------------------------------------------------------------------ refusals --

fn rebuilt(text: &str, f: impl Fn(&mut ClaimLine)) -> BrickReceipt {
    let mut p = parse_receipt(text).unwrap();
    f(&mut p.claims[0]);
    p
}

#[test]
fn a_claim_missing_a_required_obligation_is_refused_even_with_a_matching_digest() {
    let (text, claim) = adder_brick();
    let parsed = parse_receipt(&text).unwrap();
    let rows: Vec<_> = parsed.rows.iter().collect();
    for keep in [vec![0usize], vec![1usize]] {
        let kept: Vec<_> = keep.iter().map(|&i| rows[i]).collect();
        let sha = claim_sha(claim.kind, &kept).unwrap();
        let p = rebuilt(&text, |c| {
            c.requires = kept.iter().map(|r| r.id.clone()).collect();
            c.claim_sha = sha.clone();
        });
        match verify_claims(&p) {
            Err(BrickError::MissingObligation(id)) => assert!(id.starts_with(ADDER), "{id}"),
            other => panic!("expected a missing obligation, got {other:?}"),
        }
    }
    // The sequential brick: drop each required id in turn, with the digest recomputed.
    let (ctext, cclaim) = counter_brick();
    let cparsed = parse_receipt(&ctext).unwrap();
    for drop in 0..cclaim.requires.len() {
        let kept: Vec<String> = cclaim
            .requires
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != drop)
            .map(|(_, s)| s.clone())
            .collect();
        let rows: Vec<_> = cparsed
            .rows
            .iter()
            .filter(|r| kept.contains(&r.id))
            .collect();
        let sha = claim_sha(cclaim.kind, &rows).unwrap();
        let p = rebuilt(&ctext, |c| {
            c.requires = kept.clone();
            c.claim_sha = sha.clone();
        });
        assert!(
            matches!(verify_claims(&p), Err(BrickError::MissingObligation(_))),
            "dropping {} must be refused",
            cclaim.requires[drop]
        );
    }
    let _ = claim;
}

#[test]
fn a_claim_sha_mismatch_a_module_mismatch_and_an_unknown_row_are_typed_refusals() {
    let (text, claim) = adder_brick();
    let p = rebuilt(&text, |c| c.claim_sha = "0".repeat(64));
    assert!(matches!(
        verify_claims(&p),
        Err(BrickError::ClaimShaMismatch { .. })
    ));
    let p = rebuilt(&text, |c| {
        c.module_sha = format!("hnlf-sha256:{}", "1".repeat(64))
    });
    assert!(matches!(
        verify_claims(&p),
        Err(BrickError::ModuleShaMismatch(_))
    ));
    let p = rebuilt(&text, |c| c.requires.push(format!("{ADDER}/zzz")));
    assert!(matches!(verify_claims(&p), Err(BrickError::UnknownRow(_))));
    let p = rebuilt(&text, |c| c.version = 2);
    assert!(matches!(
        verify_claims(&p),
        Err(BrickError::UnknownClaim(_))
    ));
    // A claim line for a key none of the rows has, in a receipt whose rows are uncovered.
    let mut p = parse_receipt(&text).unwrap();
    p.claims.clear();
    assert!(verify_claims(&p).is_err(), "rows that no claim line covers");
    let mut p = parse_receipt(&text).unwrap();
    p.rows.push(p.rows[0].clone());
    assert!(verify_claims(&p).is_err(), "an uncovered or repeated row");
    // A kind that contradicts the rows.
    let (ctext, _) = counter_brick();
    let p = rebuilt(&ctext, |c| c.kind = BrickKind::Comb);
    assert!(matches!(
        verify_claims(&p),
        Err(BrickError::KindMismatch(_))
    ));
    let p = rebuilt(&text, |c| c.kind = BrickKind::Seq);
    assert!(matches!(
        verify_claims(&p),
        Err(BrickError::MissingObligation(_))
    ));
    let _ = claim;
}

#[test]
fn a_citation_that_disagrees_with_its_claim_is_refused() {
    let (brick_text, claim) = adder_brick();
    let (_, cite) = chip_with_cite(&claim);
    let verified = verify_claims(&parse_receipt(&brick_text).unwrap()).unwrap();
    let mut c = cite.clone();
    c.claim_sha = "f".repeat(64);
    assert!(matches!(
        verify_cite(&c, &verified),
        Err(BrickError::ClaimShaMismatch { .. })
    ));
    let mut c = cite.clone();
    c.module_sha = format!("hnlf-sha256:{}", "2".repeat(64));
    assert!(matches!(
        verify_cite(&c, &verified),
        Err(BrickError::ModuleShaMismatch(_))
    ));
    let mut c = cite.clone();
    c.relies.push(format!("{ADDER}/zzz"));
    assert!(matches!(
        verify_cite(&c, &verified),
        Err(BrickError::RelianceNotInClaim(_))
    ));
    let mut c = cite.clone();
    c.params = "width=8".into();
    assert!(matches!(
        verify_cite(&c, &verified),
        Err(BrickError::UnknownClaim(_))
    ));
    let mut c = cite;
    c.name = "other".into();
    assert!(matches!(
        verify_cite(&c, &verified),
        Err(BrickError::UnknownClaim(_))
    ));
    // A brick receipt cannot be a citing chip; a chip receipt carries no claim.
    let b = parse_receipt(&brick_text).unwrap();
    assert!(verify_chip_cites(&b, &[]).is_err());
}

#[test]
fn receipt_level_damage_is_refused() {
    let (text, claim) = adder_brick();
    let cite_line = chip_with_cite(&claim).1.render().unwrap();
    let claim_line = claim.render().unwrap();
    let rows: Vec<&str> = text.lines().filter(|l| l.starts_with("claim ")).collect();
    let head: Vec<&str> = text.lines().take(4).collect();
    let mk = |parts: &[&str]| format!("{}\n", parts.join("\n"));
    let bad = [
        // sections out of order
        mk(&[&head[..], &[claim_line.as_str()], &rows, &["end"]].concat()),
        mk(&[
            &head[..],
            &rows,
            &[cite_line.as_str()],
            &[claim_line.as_str()],
            &["end"],
        ]
        .concat()),
        // a cite in a brick receipt, a claim line twice
        mk(&[
            &head[..],
            &rows,
            &[claim_line.as_str(), cite_line.as_str()],
            &["end"],
        ]
        .concat()),
        mk(&[
            &head[..],
            &rows,
            &[claim_line.as_str(), claim_line.as_str()],
            &["end"],
        ]
        .concat()),
        // unknown verb, no end, no newline, header damage
        mk(&[&head[..], &rows, &["bogus x"], &["end"]].concat()),
        mk(&[&head[..], &rows].concat()),
        text.trim_end().to_string(),
        text.replacen("hw-proof 1", "hw-proof 2", 1),
        text.replacen("chip brick", "chip", 1),
        text.replacen("budget", "bud", 1),
        text.replacen("enum-bits", "bits", 1),
        // a row without the trailer inside a brick receipt
        text.replacen(
            " kind block bounded - cites - brick ripple-adder v1 params width=4 contract -",
            "",
            1,
        ),
        String::new(),
        "\n".into(),
    ];
    for (k, t) in bad.iter().enumerate() {
        assert!(parse_receipt(t).is_err(), "case {k} must be refused:\n{t}");
    }
    // A chip receipt may not hold a brick-claim line or a tagged row.
    let chip_text = chip_with_cite(&claim).0;
    let without_cite = chip_text.replace(&format!("{cite_line}\n"), "");
    assert!(!without_cite.contains("brick-cite") && !without_cite.contains("\n\n"));
    assert!(parse_receipt(&without_cite).is_ok());
    let with_claim = with_lines(&without_cite, std::slice::from_ref(&claim_line)).unwrap();
    assert_eq!(
        parse_receipt(&with_claim).unwrap_err(),
        BrickError::Receipt("brick rows and brick-claim lines belong to the chip token `brick`")
    );
    let relabelled = text.replacen("chip brick", "chip chip1", 1);
    assert!(parse_receipt(&relabelled).is_err());
}

// --------------------------------------------------------- every malformed position --

/// Every way to damage `line` at every word: replaced by hostile text, deleted, duplicated, an
/// extra word added, the case flipped, a byte cut. `ok` says whether a changed line may still
/// be accepted (a list cut at a comma is a shorter list); otherwise it must be refused.
fn damage(line: &str, parse: &dyn Fn(&str) -> bool, may_stay_valid: &dyn Fn(&str) -> bool) {
    let words: Vec<&str> = line.split(' ').collect();
    let garbage = [
        "Z@",
        "",
        "-",
        "v0",
        "\u{1}",
        "ünï",
        "a b",
        "sha256:",
        "0".repeat(70).leak() as &str,
    ];
    let mut tried = 0;
    for k in 0..words.len() {
        for g in garbage {
            let mut w: Vec<&str> = words.clone();
            w[k] = g;
            let t = w.join(" ");
            if t != line && !parse(&t) {
                tried += 1;
            } else if t != line {
                assert!(
                    may_stay_valid(&t),
                    "word {k} replaced by {g:?} was accepted: {t}"
                );
            }
        }
        let mut w = words.clone();
        w.remove(k);
        assert!(!parse(&w.join(" ")), "word {k} deleted was accepted");
        let mut w = words.clone();
        w.insert(k, words[k]);
        assert!(!parse(&w.join(" ")), "word {k} duplicated was accepted");
        let mut w = words.clone();
        w.push("x");
        assert!(!parse(&w.join(" ")), "an extra word was accepted");
    }
    assert!(tried > words.len());
    // Case flip of the whole line, doubled spaces, a trailing space, a leading space, a tab.
    for t in [
        line.to_uppercase(),
        line.replacen(' ', "  ", 1),
        format!("{line} "),
        format!(" {line}"),
        line.replacen(' ', "\t", 1),
        line.replace(' ', "\n"),
        format!("{line}\n"),
    ] {
        assert!(!parse(&t), "accepted: {t:?}");
    }
    // Every prefix and every single-byte deletion: no panic, and a changed line that is still
    // accepted must be one the caller allows.
    for cut in 0..line.len() {
        if line.is_char_boundary(cut) {
            let t = &line[..cut];
            if parse(t) {
                assert!(may_stay_valid(t), "prefix accepted: {t}");
            }
        }
        let mut t = line.to_string();
        t.remove(cut);
        if parse(&t) {
            assert!(may_stay_valid(&t), "byte {cut} deleted, accepted: {t}");
        }
    }
    // Over-long lines.
    assert!(!parse(&format!("{line} {}", "x".repeat(9000))));
}

#[test]
fn every_malformed_brick_claim_line_is_refused() {
    let (_, claim) = counter_brick();
    let line = claim.render().unwrap();
    // A list cut at a comma, or a digit lost from nowhere, may still be a line: ids are free
    // text, so only the digest check (`verify_claims`) can tell. Those are the only survivors.
    let survivor = |t: &str| t.contains("requires ") && ClaimLine::parse(t).is_ok();
    damage(&line, &|t| ClaimLine::parse(t).is_ok(), &survivor);
    assert!(ClaimLine::parse(&line).is_ok());
}

#[test]
fn every_malformed_brick_cite_line_is_refused() {
    let (_, claim) = adder_brick();
    let line = chip_with_cite(&claim).1.render().unwrap();
    let survivor = |t: &str| t.contains(" relies ") && CiteLine::parse(t).is_ok();
    damage(&line, &|t| CiteLine::parse(t).is_ok(), &survivor);
}

#[test]
fn every_malformed_trailer_and_row_is_refused() {
    let digest = "cd".repeat(32);
    let text = counter_receipt(Some(&digest));
    let row = text
        .lines()
        .find(|l| l.contains("/step/miter"))
        .unwrap()
        .to_string();
    assert!(parse_row_line(&row).is_ok());
    let survivor = |t: &str| parse_row_line(t).map(|r| r.text == t).unwrap_or(false);
    damage(&row, &|t| parse_row_line(t).is_ok(), &survivor);
    // Targeted trailer damage.
    let tail = format!("brick mod3-counter v1 params states=3 contract sha256:{digest}");
    assert!(row.ends_with(&tail));
    let base = row.strip_suffix(&tail).unwrap().to_string();
    for t in [
        "brick Mod3 v1 params states=3 contract -",
        "brick mod3-counter v0 params states=3 contract -",
        "brick mod3-counter v01 params states=3 contract -",
        "brick mod3-counter vx params states=3 contract -",
        "brick mod3-counter v4294967296 params states=3 contract -",
        "brick mod3-counter v1 params states=03 contract -",
        "brick mod3-counter v1 params States=3 contract -",
        "brick mod3-counter v1 params b=1;a=2 contract -",
        "brick mod3-counter v1 params a=1;a=2 contract -",
        "brick mod3-counter v1 params a= contract -",
        "brick mod3-counter v1 params =1 contract -",
        "brick mod3-counter v1 params states=3; contract -",
        "brick mod3-counter v1 params states=3 contract sha256:xyz",
        "brick mod3-counter v1 params states=3 contract sha256:ABCDEF",
        "brick mod3-counter v1 params states=3 contract abcd",
        "brick mod3-counter v1 params states=3 contrakt -",
        "brick mod3-counter v1 parms states=3 contract -",
        "brik mod3-counter v1 params states=3 contract -",
        "brick mod3-counter v1 params states=3 other states=3 contract -",
        "brick mod3-counter v1 params states=4 contract -",
        "brick other v1 params states=3 contract -",
        "brick mod3--counter v1 params states=3 contract -",
        "brick -mod3 v1 params states=3 contract -",
        "brick mod3- v1 params states=3 contract -",
        "brick verified v1 params states=3 contract -",
    ] {
        let t = format!("{base}{t}");
        assert!(parse_row_line(&t).is_err(), "accepted: {t}");
    }
    // `kind block` is only for a brick row; a trio with a brick-less `block` kind is refused,
    // and a block kind may not carry a bound or cites.
    let plain = row.replace(&format!(" {tail}"), "");
    // Without its tag the row may not sit in the brick id family (a chip row cannot pose as a
    // brick row); under a chip's own id it is a plain slice 2 row.
    assert!(matches!(
        parse_row_line(&plain),
        Err(BrickError::IdFamily(_))
    ));
    let plain = plain.replacen("gate/brick/mod3-counter/states3/", "gate/chip1/", 1);
    assert!(parse_row_line(&plain).is_ok());
    assert!(parse_row_line(&plain.replace(" kind step-equiv", " kind block")).is_err());
    let block = text
        .lines()
        .find(|l| l.contains("kind step-equiv"))
        .unwrap();
    let as_block = block.replace(" kind step-equiv bounded -", " kind block bounded 3");
    assert!(parse_row_line(&as_block).is_err());
}

#[test]
fn the_name_params_and_slug_rules() {
    use hw_proof::brick::{canonical_params, name_grammar, params_grammar, slug};
    assert_eq!(
        canonical_params(&[
            ("write_ports", "2"),
            ("width", "4"),
            ("regs", "16"),
            ("read_ports", "1")
        ])
        .unwrap(),
        "read_ports=1;regs=16;width=4;write_ports=2"
    );
    assert_eq!(
        slug("read_ports=1;regs=16;width=4;write_ports=2").unwrap(),
        "readports1regs16width4writeports2"
    );
    // Over 40 bytes: the first 12 hex digits of sha256(params).
    let long = "image=sha256:".to_string() + &"a".repeat(64);
    let s = slug(&long).unwrap();
    assert_eq!(s.len(), 12);
    assert!(s.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(s, slug(&long).unwrap());
    for bad in [
        "",
        "a",
        "a=",
        "=a",
        "a=1;",
        ";a=1",
        "B=1",
        "a=A",
        "a=1 b=2",
        "b=1;a=1",
        "a=1;a=2",
        "a=00",
        "a=-1",
        "a=1;;b=2",
        "a.b=1",
        "a=sha256:zz",
    ] {
        assert!(params_grammar(bad).is_err(), "{bad:?}");
        assert!(slug(bad).is_err(), "{bad:?}");
    }
    assert!(canonical_params(&[]).is_err());
    assert!(canonical_params(&[("a", "1"), ("a", "2")]).is_err());
    for ok in ["a", "ripple-adder", "x1", "regfile", "a-b-c"] {
        assert!(name_grammar(ok).is_ok(), "{ok}");
    }
    for bad in [
        "",
        "A",
        "1a",
        "-a",
        "a-",
        "a--b",
        "a_b",
        "a b",
        &"a".repeat(65),
        "verified",
    ] {
        assert!(name_grammar(bad).is_err(), "{bad:?}");
    }
    assert!(BrickTag::new("a", 0, "k=1", None).is_err());
    assert!(BrickTag::new("a", 1, "k=1", Some("zz")).is_err());
    assert!(BrickTag::new("a", 1, "k=1", Some(&"0".repeat(64))).is_ok());
    // The error type is a std error and a Failure with HW10.
    let e = BrickTag::new("A", 1, "k=1", None).unwrap_err();
    assert!(!e.to_string().is_empty());
    let f: hw_proof::Failure = e.into();
    assert_eq!(f.code(), Some(Code::Hw10));
}

// ----------------------------------------------------------------------- spec digest --

#[test]
fn the_spec_digest_over_model_files_is_ordered_framed_and_leaves_the_string_api_alone() {
    let a: &[u8] = b"fn add(a, b) {}\n";
    let b: &[u8] = b"fn sub(a, b) {}\n";
    let one = spec_source_of_files(&[("b.rs", b), ("a.rs", a)]).unwrap();
    let two = spec_source_of_files(&[("a.rs", a), ("b.rs", b)]).unwrap();
    assert_eq!(one, two, "the caller's order does not matter");
    // Moving a byte across a file boundary, or swapping the names, changes the bytes.
    let moved = spec_source_of_files(&[
        ("a.rs", &a[..a.len() - 1]),
        ("b.rs", &[&a[a.len() - 1..], b].concat()),
    ])
    .unwrap();
    assert_ne!(one, moved);
    let swapped = spec_source_of_files(&[("a.rs", b), ("b.rs", a)]).unwrap();
    assert_ne!(one, swapped);
    for bad in [
        vec![],
        vec![("a.rs", a), ("a.rs", b)],
        vec![("", a)],
        vec![("a b.rs", a)],
        vec![("a\n.rs", a)],
    ] {
        assert!(matches!(
            spec_source_of_files(&bad),
            Err(BrickError::ModelFiles(_))
        ));
    }
    let many: Vec<(String, Vec<u8>)> = (0..65).map(|k| (format!("f{k}.rs"), vec![])).collect();
    let many: Vec<(&str, &[u8])> = many
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    assert!(spec_source_of_files(&many).is_err());
    let huge = vec![0u8; (4 << 20) + 1];
    assert!(spec_source_of_files(&[("a.rs", &huge)]).is_err());

    // Through a claim: a list changes the `spec` digest, the same list gives the same digest,
    // and the string constructor still hashes its string (so old receipts are unchanged).
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let spec_of = |c: Claim<'_>| {
        let text = hw_proof::gen(
            "chip1",
            &Limits::default(),
            &[Job {
                claim: c,
                net: &net,
            }],
        )
        .unwrap()
        .text;
        let line = text
            .lines()
            .find(|l| l.starts_with("claim "))
            .unwrap()
            .to_string();
        let w: Vec<&str> = line.split(' ').collect();
        w[w.iter().position(|x| *x == "spec").unwrap() + 1].to_string()
    };
    let by_string = spec_of(Claim::comb("gate/chip1/x", "adder spec v1", &spec));
    let by_files = spec_of(
        Claim::comb("gate/chip1/x", "ignored", &spec)
            .with_model_files(&[("a.rs", a), ("b.rs", b)])
            .unwrap(),
    );
    let by_files2 = spec_of(
        Claim::comb("gate/chip1/x", "other", &spec)
            .with_model_files(&[("b.rs", b), ("a.rs", a)])
            .unwrap(),
    );
    let by_other = spec_of(
        Claim::comb("gate/chip1/x", "x", &spec)
            .with_model_files(&[("a.rs", a)])
            .unwrap(),
    );
    assert_eq!(by_files, by_files2);
    assert_ne!(by_files, by_string);
    assert_ne!(by_files, by_other);
    assert_eq!(
        by_string,
        coding_adventures_sha256::sha256_hex(b"adder spec v1")
    );
    assert!(Claim::comb("gate/chip1/x", "x", &spec)
        .with_model_files(&[])
        .is_err());
}

// ----------------------------------------------- the corners of the derivation rules --

#[test]
fn every_error_has_a_message_without_a_forbidden_word() {
    let all = [
        BrickError::Name("n"),
        BrickError::Version("v"),
        BrickError::Params("p"),
        BrickError::Contract("c"),
        BrickError::RowLine("r"),
        BrickError::Trailer("t"),
        BrickError::ClaimLine("l"),
        BrickError::CiteLine("l"),
        BrickError::Receipt("r"),
        BrickError::IdFamily("gate/x".into()),
        BrickError::UnknownRow("gate/x".into()),
        BrickError::UnknownClaim("k".into()),
        BrickError::MissingObligation("gate/x".into()),
        BrickError::KindMismatch("k"),
        BrickError::ClaimShaMismatch {
            stated: "a".into(),
            computed: "b".into(),
        },
        BrickError::ModuleShaMismatch("m"),
        BrickError::RelianceNotInClaim("gate/x".into()),
        BrickError::RelianceNotClosed("gate/x".into()),
        BrickError::RelianceBelowMinimum("m"),
        BrickError::ModelFiles("f"),
    ];
    for e in all {
        let m = e.to_string();
        assert!(!m.is_empty());
        assert!(
            hw_proof::labels::forbidden_word_in(&m.to_lowercase()).is_none(),
            "{m}"
        );
        let f: hw_proof::Failure = e.into();
        assert_eq!(f.code(), Some(Code::Hw10));
    }
}

#[test]
fn a_line_that_cannot_be_read_is_not_rendered_either() {
    let (_, claim) = counter_brick();
    let bad_claims = [
        ClaimLine {
            version: 0,
            ..claim.clone()
        },
        ClaimLine {
            name: "Bad".into(),
            ..claim.clone()
        },
        ClaimLine {
            module_sha: "x".into(),
            ..claim.clone()
        },
        ClaimLine {
            claim_sha: "x".into(),
            ..claim.clone()
        },
        ClaimLine {
            requires: vec![],
            ..claim.clone()
        },
        ClaimLine {
            requires: vec!["gate/other/x/y".into()],
            ..claim.clone()
        },
        ClaimLine {
            requires: vec![format!("{COUNTER}/b"), format!("{COUNTER}/a")],
            ..claim.clone()
        },
        ClaimLine {
            requires: (0..65).map(|k| format!("{COUNTER}/r{k:03}")).collect(),
            ..claim.clone()
        },
    ];
    for c in bad_claims {
        assert!(c.render().is_err(), "{c:?}");
    }
    let (_, adder) = adder_brick();
    let (_, cite) = chip_with_cite(&adder);
    let bad_cites = [
        CiteLine {
            module: "a b".into(),
            ..cite.clone()
        },
        CiteLine {
            module_sha: "x".into(),
            ..cite.clone()
        },
        CiteLine {
            claim_sha: "x".into(),
            ..cite.clone()
        },
        CiteLine {
            relies: vec![],
            ..cite.clone()
        },
        CiteLine {
            version: 0,
            ..cite.clone()
        },
    ];
    for c in bad_cites {
        assert!(c.render().is_err(), "{c:?}");
    }
    assert_eq!(claim.key(), "mod3-counter v1 params states=3");
}

#[test]
fn the_derivation_refuses_a_brick_whose_rows_do_not_fit_its_kind() {
    let text = counter_receipt(None);
    let rows = rows_of(&text);
    let derive = |rows: &[hw_proof::brick::RowLine], kind| {
        derive_claim(rows, "mod3-counter", 1, "states=3", kind)
    };
    assert!(derive(&rows, BrickKind::Seq).is_ok());
    // A sequential brick without its reset row, without a step row, with an unpaired invariant
    // row, and with a step row that cites no reset or no invariant.
    let without = |keep: &dyn Fn(&hw_proof::brick::RowLine) -> bool| -> Vec<_> {
        rows.iter().filter(|r| keep(r)).cloned().collect()
    };
    let no_reset = without(&|r| !r.id.ends_with("/reset"));
    assert!(matches!(
        derive(&no_reset, BrickKind::Seq),
        Err(BrickError::MissingObligation(_))
    ));
    let no_step = without(&|r| !r.id.contains("/step/"));
    assert!(matches!(
        derive(&no_step, BrickKind::Seq),
        Err(BrickError::MissingObligation(_))
    ));
    let no_inv_step = without(&|r| !r.id.ends_with("/inv/step"));
    assert!(matches!(
        derive(&no_inv_step, BrickKind::Seq),
        Err(BrickError::KindMismatch(_))
    ));
    let mut no_cites = rows.clone();
    for r in &mut no_cites {
        if r.kind == Some(hw_proof::RowKind::StepEquiv) {
            r.cites.clear();
        }
    }
    assert!(matches!(
        derive(&no_cites, BrickKind::Seq),
        Err(BrickError::KindMismatch(_))
    ));
    let mut only_reset = rows.clone();
    for r in &mut only_reset {
        if r.kind == Some(hw_proof::RowKind::StepEquiv) {
            r.cites.retain(|c| c.ends_with("/reset"));
        }
    }
    assert!(matches!(
        derive(&only_reset, BrickKind::Seq),
        Err(BrickError::KindMismatch(_))
    ));
    // A comb claim over a sequential brick; an unknown key; a comb brick without its miter.
    assert!(matches!(
        derive(&rows, BrickKind::Comb),
        Err(BrickError::KindMismatch(_))
    ));
    assert!(matches!(
        derive_claim(&rows, "other", 1, "states=3", BrickKind::Seq),
        Err(BrickError::UnknownClaim(_))
    ));
    let adder_rows = rows_of(&adder_receipt());
    let no_miter: Vec<_> = adder_rows
        .iter()
        .filter(|r| !r.id.ends_with("/miter"))
        .cloned()
        .collect();
    assert!(matches!(
        derive_claim(&no_miter, "ripple-adder", 1, "width=4", BrickKind::Comb),
        Err(BrickError::MissingObligation(_))
    ));
    // Only the miter: `exhaustive` is required only where the receipt has it.
    let only_miter: Vec<_> = adder_rows
        .iter()
        .filter(|r| r.id.ends_with("/miter"))
        .cloned()
        .collect();
    let c = derive_claim(&only_miter, "ripple-adder", 1, "width=4", BrickKind::Comb).unwrap();
    assert_eq!(c.requires, [format!("{ADDER}/miter")]);
}

#[test]
fn verification_corners() {
    let (text, _) = counter_brick();
    // Rows of one claim that disagree on the contract digest.
    let mut p = parse_receipt(&text).unwrap();
    p.rows[0].brick.as_mut().unwrap().contract = Some("ab".repeat(32));
    assert!(matches!(verify_claims(&p), Err(BrickError::Contract(_))));
    // A claim of a receipt that is not a brick receipt; a duplicated row id; a claim whose rows
    // are all gone.
    let mut p = parse_receipt(&text).unwrap();
    p.chip = "chip1".into();
    assert!(verify_claims(&p).is_err());
    let mut p = parse_receipt(&text).unwrap();
    p.rows.clear();
    assert!(matches!(
        verify_claims(&p),
        Err(BrickError::UnknownClaim(_))
    ));
    // A claim line that no row of the receipt matches (another version of the key).
    let mut p = parse_receipt(&text).unwrap();
    p.claims[0].version = 2;
    assert!(verify_claims(&p).is_err());
    // `with_lines` needs the closing `end`.
    assert!(with_lines("hw-proof 1\n", &[]).is_err());
}

#[test]
fn the_reader_bounds_a_receipt() {
    let (text, _) = adder_brick();
    let head: String = text.lines().take(4).map(|l| format!("{l}\n")).collect();
    // More lines than the bound; a chip name that is too long or not printable; a doubled row.
    let many = format!("{head}{}end\n", "claim x\n".repeat(4097));
    assert!(matches!(parse_receipt(&many), Err(BrickError::Receipt(_))));
    let long_chip = text.replacen("chip brick", &format!("chip {}", "a".repeat(65)), 1);
    assert!(parse_receipt(&long_chip).is_err());
    let row = text.lines().find(|l| l.starts_with("claim ")).unwrap();
    let doubled = text.replacen(row, &format!("{row}\n{row}"), 1);
    assert!(parse_receipt(&doubled).is_err());
    // A brick receipt whose rows lack a claim line is parseable but not verifiable.
    let claim_line = text
        .lines()
        .find(|l| l.starts_with("brick-claim "))
        .unwrap();
    let bare = text.replacen(&format!("{claim_line}\n"), "", 1);
    let parsed = parse_receipt(&bare).unwrap();
    assert!(parsed.claims.is_empty() && verify_claims(&parsed).is_err());
    // A row line with a field and no value (an odd word count) and every too-short line.
    assert!(parse_row_line("claim").is_err() && parse_row_line("").is_err());
    let odd = format!("{row} x");
    assert!(parse_row_line(&odd).is_err());
}

// ------------------------------------------------ the committed Ingot-4 receipts (H1) --

/// Both committed Ingot-4 receipts are plain chip receipts: this reader must take every row of
/// them. (A first version refused `cpu.txt` because its refine rows print `method sat-drat k 2`:
/// a `k` on a row that is not an induction row.)
#[test]
fn this_reader_takes_every_row_of_both_committed_ingot4_receipts() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../programs/rust/ingot4-proofs/receipts");
    for (file, rows) in [("blocks.txt", 36), ("cpu.txt", 12)] {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        let r = parse_receipt(&text).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(r.rows.len(), rows, "{file}");
        assert!(r.claims.is_empty() && r.cites.is_empty());
        assert!(r.rows.iter().all(|row| row.brick.is_none()));
    }
}

// ------------------------------------------------- the review round: M1, M3, M4, L3 to L6 --

use hw_proof::brick::{brick_id_grammar, check_brick, gen_brick, required_ids, BrickSpec};

/// `text` with the first line containing `needle` rewritten by `f`.
fn edit_line(text: &str, needle: &str, f: impl Fn(&str) -> String) -> String {
    let line = text.lines().find(|l| l.contains(needle)).unwrap();
    text.replacen(line, &f(line), 1)
}

/// The claim lines of `text` recomputed over their listed rows (so a forged receipt is wrong in
/// one way only).
fn reclaimed(text: &str) -> BrickReceipt {
    let mut p = parse_receipt(text).unwrap();
    for c in &mut p.claims {
        let rows: Vec<_> = p
            .rows
            .iter()
            .filter(|r| c.requires.contains(&r.id))
            .collect();
        c.claim_sha = claim_sha(c.kind, &rows).unwrap();
    }
    p
}

#[test]
fn a_comb_claim_whose_miter_is_not_a_block_row_is_refused() {
    let (text, _) = adder_brick();
    assert!(verify_claims(&reclaimed(&text)).is_ok());
    let bmc_label =
        "bounded_model_check_to_4_clocks_after_reset,_DRAT_certificate_checked_by_drat-check";
    for kind in ["refine", "bmc", "reset-second-form", "reset"] {
        let forged = edit_line(&text, "/miter ", |l| {
            if kind == "bmc" {
                // A whole bmc row: the kind, the bound and the label agree.
                let (head, tail) = l.split_once(" label ").unwrap();
                let (_, tail) = tail.split_once(" kind block bounded - ").unwrap();
                format!("{head} label {bmc_label} kind bmc bounded 4 {tail}")
            } else {
                l.replacen("kind block", &format!("kind {kind}"), 1)
            }
        });
        match verify_claims(&reclaimed(&forged)) {
            Err(BrickError::KindMismatch(m)) => assert!(m.contains("block rows"), "{m}"),
            other => panic!("{kind}: {other:?}"),
        }
    }
}

#[test]
fn a_step_row_cites_every_invariant_base_and_the_kind_is_in_the_digest() {
    let text = counter_receipt(None);
    let rows = rows_of(&text);
    let prefix = COUNTER;
    let key: Vec<&hw_proof::brick::RowLine> = rows.iter().collect();
    assert!(required_ids(BrickKind::Seq, prefix, &key).is_ok());
    // A second invariant: its base and step rows appear, but the step row cites only the first.
    let mut more = rows.clone();
    for r in rows.iter().filter(|r| r.id.contains("/inv/")) {
        let mut copy = r.clone();
        copy.id = copy.id.replace("/inv/", "/inv2/");
        more.push(copy);
    }
    let key: Vec<&hw_proof::brick::RowLine> = more.iter().collect();
    match required_ids(BrickKind::Seq, prefix, &key) {
        Err(BrickError::KindMismatch(m)) => assert!(m.contains("every invariant base"), "{m}"),
        other => panic!("{other:?}"),
    }
    // Citing both bases is complete again.
    for r in &mut more {
        if r.kind == Some(hw_proof::receipt::RowKind::StepEquiv) {
            r.cites.push(format!("{COUNTER}/inv2/base"));
            r.cites.push(format!("{COUNTER}/inv2/step"));
        }
    }
    let key: Vec<&hw_proof::brick::RowLine> = more.iter().collect();
    assert!(required_ids(BrickKind::Seq, prefix, &key).is_ok());
    // The kind is part of what `claim-sha` commits to.
    let all: Vec<&hw_proof::brick::RowLine> = rows.iter().collect();
    assert_ne!(
        claim_sha(BrickKind::Comb, &all).unwrap(),
        claim_sha(BrickKind::Seq, &all).unwrap()
    );
}

#[test]
fn the_same_key_in_two_brick_receipts_is_refused() {
    let (text, claim) = adder_brick();
    let (chip, _) = chip_with_cite(&claim);
    let chip = parse_receipt(&chip).unwrap();
    let one = parse_receipt(&text).unwrap();
    assert!(verify_chip_cites(&chip, std::slice::from_ref(&one)).is_ok());
    assert!(matches!(
        verify_chip_cites(&chip, &[one.clone(), one]),
        Err(BrickError::Receipt(m)) if m.contains("two pinned brick receipts")
    ));
}

#[test]
fn brick_cite_lines_must_be_ascending_without_repeats() {
    let (_, claim) = adder_brick();
    let (chip, cite) = chip_with_cite(&claim);
    let line = cite.render().unwrap();
    assert!(parse_receipt(&chip).is_ok());
    let doubled = chip.replacen(&line, &format!("{line}\n{line}"), 1);
    assert!(matches!(
        parse_receipt(&doubled),
        Err(BrickError::Receipt(m)) if m.contains("ascending")
    ));
}

#[test]
fn the_brick_id_grammar_holds_on_read_and_at_generation() {
    assert!(brick_id_grammar("gate/brick/a/b/c").is_ok());
    for bad in [
        "gate/brick//x",
        "gate/brick/x/",
        "/gate/brick/x",
        "gate/brick/./x",
        "gate/brick/../x",
        "a/b/c/d/e/f/g/h/i/j/k/l/m/n/o/p/q",
    ] {
        assert!(brick_id_grammar(bad).is_err(), "{bad}");
    }
    assert!(brick_id_grammar("a/b/c/d/e/f/g/h/i/j/k/l/m/n/o/p").is_ok());
    // Generation: a brick claim whose id has an empty segment never gets a row.
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb(&format!("{ADDER}//deep"), "adder spec v1", &spec)
        .with_native(adder_native(4))
        .with_brick(adder_tag());
    let jobs = [Job { claim, net: &net }];
    assert!(hw_proof::gen("brick", &Limits::default(), &jobs).is_err());
    // On read: a listed id with an empty segment.
    let (text, _) = adder_brick();
    let forged = text.replace(&format!("{ADDER}/miter"), &format!("{ADDER}//miter"));
    assert!(parse_receipt(&forged).is_err());
}

#[test]
fn model_file_names_are_relative_canonical_and_the_encoding_is_separate_from_strings() {
    for bad in ["../x", "/x", "a//b", "./a", "a/", "a/./b", "a/../b", "."] {
        assert!(
            spec_source_of_files(&[(bad, b"x")]).is_err(),
            "accepted {bad}"
        );
    }
    assert!(spec_source_of_files(&[("src/a.rs", b"x"), ("b.v", b"y")]).is_ok());
    // No `&str` can start with the byte 0xFF, so no string source equals a file-list encoding.
    let bytes = spec_source_of_files(&[("a", b"x")]).unwrap();
    assert_eq!(bytes[0], 0xFF);
    assert!(std::str::from_utf8(&bytes).is_err());
}

#[test]
fn the_generator_helpers_compose_gen_derive_with_lines_and_compare() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb(ADDER, "adder spec v1", &spec)
        .with_native(adder_native(4))
        .with_brick(adder_tag());
    let jobs = [Job { claim, net: &net }];
    let spec_row = BrickSpec {
        name: "ripple-adder".into(),
        version: 1,
        params: "width=4".into(),
        kind: BrickKind::Comb,
    };
    let text = gen_brick(&Limits::default(), &jobs, std::slice::from_ref(&spec_row)).unwrap();
    assert_eq!(text, adder_brick().0);
    let verified = check_brick(
        &Limits::default(),
        &jobs,
        std::slice::from_ref(&spec_row),
        &text,
    )
    .unwrap();
    assert_eq!(verified.len(), 1);
    // A stale receipt is the usual refusal; an unclaimed key and a wrong kind are refused too.
    assert!(check_brick(
        &Limits::default(),
        &jobs,
        std::slice::from_ref(&spec_row),
        &text.replace("conflicts", "conflictz")
    )
    .is_err());
    assert!(gen_brick(&Limits::default(), &jobs, &[]).is_err());
    let seq = BrickSpec {
        kind: BrickKind::Seq,
        ..spec_row
    };
    assert!(gen_brick(&Limits::default(), &jobs, &[seq]).is_err());
}

#[test]
fn with_lines_validates_what_it_inserts() {
    let (text, claim) = adder_brick();
    let base = text.replace(&format!("{}\n", claim.render().unwrap()), "");
    let good = claim.render().unwrap();
    assert!(with_lines(&base, std::slice::from_ref(&good)).is_ok());
    // Not a brick line, a malformed one, out of order, twice, and one inserted over another.
    assert!(with_lines(&base, &["claim x".to_string()]).is_err());
    assert!(with_lines(&base, &[good.replace("kind comb", "kind other")]).is_err());
    assert!(with_lines(&base, &[good.clone(), good.clone()]).is_err());
    assert!(with_lines(&text, std::slice::from_ref(&good)).is_err());
    let (_, cite) = chip_with_cite(&claim);
    let c = cite.render().unwrap();
    assert!(with_lines(&base, &[c.clone(), good.clone()]).is_err());
    assert!(with_lines(&base, &[good, c]).is_ok());
}

#[test]
fn a_citation_shaped_line_can_carry_another_verb() {
    let (_, claim) = adder_brick();
    let (_, cite) = chip_with_cite(&claim);
    let lock = cite.render_with_verb("brick-lock").unwrap();
    assert!(lock.starts_with("brick-lock ripple-adder v1 "));
    assert_eq!(
        CiteLine::parse_with_verb(&lock, "brick-lock").unwrap(),
        cite
    );
    assert!(CiteLine::parse(&lock).is_err());
    assert!(CiteLine::parse_with_verb(&lock, "other").is_err());
    for bad in ["", "Lock", "a b", "x-", "1x"] {
        assert!(cite.render_with_verb(bad).is_err(), "{bad}");
    }
}

#[test]
fn every_head_field_has_one_value_grammar() {
    // A value in every field that the grammar must refuse, one at a time, on a real row.
    let (text, _) = counter_brick();
    let row = text
        .lines()
        .find(|l| l.contains("kind step-equiv"))
        .unwrap();
    let words: Vec<&str> = row.split(' ').collect();
    let bad = |field: &str, value: &str| {
        let at = words.iter().position(|w| *w == field).unwrap() + 1;
        let mut w = words.clone();
        w[at] = value;
        w.join(" ")
    };
    for (field, value) in [
        ("netlist", "hnlf-sha256:xyz"),
        ("module-sha", "sha256:abc"),
        ("module", "proved.x"),
        ("module", "a:b"),
        ("module", "a@b"),
        ("spec", "xyz"),
        ("abs", "xyz"),
        ("iface", "K=0"),
        ("iface", "x=1"),
        ("iface", "K=1,Bad=1"),
        ("inv", "a+b"),
        ("reset", "verified"),
        ("env", "a:b"),
        ("domain", "restricted:"),
        ("domain", "restricted:a+"),
        ("domain", "other"),
        ("collapsed", "maybe"),
        ("control", "none"),
        ("control-index", "01"),
        ("conj-controls", "1-2"),
        ("witness", "yes"),
        ("diff-start", "never"),
        ("label", "made_up_label"),
        ("and", "1.5"),
        ("vars", "-1"),
        ("clauses", "0x10"),
        ("k", "4294967296"),
        ("cites", "a,,b"),
        ("cites", "a:b"),
        ("bounded", "4294967296"),
    ] {
        assert!(
            parse_row_line(&bad(field, value)).is_err(),
            "{field} {value}"
        );
    }
    // An enumerated row needs a positive case count, `-` and `0` are refused.
    let en = text
        .lines()
        .find(|l| l.contains("method enumerated"))
        .unwrap();
    for v in ["-", "0"] {
        let w: Vec<&str> = en.split(' ').collect();
        let at = w.iter().position(|x| *x == "cases").unwrap() + 1;
        let mut w = w.clone();
        w[at] = v;
        assert!(parse_row_line(&w.join(" ")).is_err(), "cases {v}");
    }
    // The values the committed Ingot-4 rows use stay readable (see the receipts test above):
    // a `k` on a sat-drat row, a `k` of 0 on a bmc-like row, a restricted enumeration.
    assert!(parse_row_line(&bad("k", "2")).is_ok());
    assert!(parse_row_line(&bad("k", "0")).is_ok());
}

#[test]
fn a_citation_must_rely_on_the_rows_its_relied_rows_cite() {
    let (text, claim) = counter_brick();
    let brick = parse_receipt(&text).unwrap();
    let verified = verify_claims(&brick).unwrap();
    let (chip, cite) = {
        let (c, cite) = chip_with_cite(&claim);
        (parse_receipt(&c).unwrap(), cite)
    };
    let _ = chip;
    assert!(verify_cite(&cite, &verified).is_ok());
    // Drop the invariant base from `relies`: the step row still cites it.
    let base = format!("{COUNTER}/inv/base");
    let open = CiteLine {
        relies: cite
            .relies
            .iter()
            .filter(|r| **r != base)
            .cloned()
            .collect(),
        ..cite
    };
    match verify_cite(&open, &verified) {
        Err(BrickError::RelianceNotClosed(id)) => assert!(id.ends_with("/inv/base"), "{id}"),
        other => panic!("{other:?}"),
    }
}

// ----------------------------------------- one isolating negative test per refusal (round 2) --
//
// Each forges one thing and asserts the error it must get. Each was proved by deleting the check
// it names once and watching the test fail.

use hw_proof::brick::{minimum_reliance, params_grammar};
use std::collections::BTreeSet;

fn ingot4_cpu() -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../programs/rust/ingot4-proofs/receipts");
    std::fs::read_to_string(dir.join("cpu.txt")).unwrap()
}

fn counter_rows() -> Vec<hw_proof::brick::RowLine> {
    rows_of(&counter_receipt(None))
}

#[test]
fn a_row_line_has_a_length_cap_and_a_cites_cap() {
    let (text, _) = adder_brick();
    let row = text.lines().find(|l| l.contains("/miter ")).unwrap();
    assert_eq!(
        parse_row_line(&format!("{row} {}", "x".repeat(8192))).unwrap_err(),
        BrickError::RowLine("the line is too long")
    );
    // 256 cites are the most (a refine row of the committed Ingot-4 receipt).
    let cpu = ingot4_cpu();
    let refine = cpu.lines().find(|l| l.contains("kind refine")).unwrap();
    let (head, _) = refine.split_once(" cites ").unwrap();
    let many = |n: usize| {
        (0..n)
            .map(|i| format!("a{i:03}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    assert!(parse_row_line(&format!("{head} cites {}", many(256))).is_ok());
    assert_eq!(
        parse_row_line(&format!("{head} cites {}", many(257))).unwrap_err(),
        BrickError::Trailer("cites is a list of ids or -")
    );
}

#[test]
fn a_brick_claim_and_a_brick_cite_line_have_a_length_cap() {
    let (_, claim) = adder_brick();
    let line = claim.render().unwrap();
    assert!(ClaimLine::parse(&line).is_ok());
    assert_eq!(
        ClaimLine::parse(&format!("{line} {}", "x".repeat(8192))).unwrap_err(),
        BrickError::ClaimLine("the line is too long")
    );
    let cite = chip_with_cite(&claim).1.render().unwrap();
    assert_eq!(
        CiteLine::parse(&format!("{cite} {}", "x".repeat(8192))).unwrap_err(),
        BrickError::CiteLine("the line is too long")
    );
}

#[test]
fn a_chip_receipt_holds_no_brick_claim_line_and_no_tagged_row() {
    let (text, claim) = adder_brick();
    let chip = chip_with_cite(&claim).0;
    let cite_line = chip.lines().find(|l| l.starts_with("brick-cite ")).unwrap();
    let plain = chip.replace(&format!("{cite_line}\n"), "");
    let want =
        BrickError::Receipt("brick rows and brick-claim lines belong to the chip token `brick`");
    // A brick-claim line only.
    let with_claim = with_lines(&plain, &[claim.render().unwrap()]).unwrap();
    assert_eq!(parse_receipt(&with_claim).unwrap_err(), want);
    // A tagged row only.
    let tagged = text.lines().find(|l| l.contains("/miter ")).unwrap();
    let with_row = plain.replacen("\nend\n", &format!("\n{tagged}\nend\n"), 1);
    assert_eq!(parse_receipt(&with_row).unwrap_err(), want);
}

#[test]
fn a_brick_receipt_has_the_trailer_on_every_row_and_cites_nothing() {
    let (text, claim) = adder_brick();
    let cite = chip_with_cite(&claim).1.render().unwrap();
    let with_cite = text.replacen("end\n", &format!("{cite}\nend\n"), 1);
    assert_eq!(
        parse_receipt(&with_cite).unwrap_err(),
        BrickError::Receipt("a brick receipt cites nothing in this version")
    );
    let row = text.lines().find(|l| l.contains("/exhaustive ")).unwrap();
    let plain = row.rsplit_once(" kind ").unwrap().0.replacen(
        "gate/brick/ripple-adder/width4/exhaustive",
        "gate/x/exhaustive",
        1,
    );
    assert_eq!(
        parse_receipt(&text.replacen(row, &plain, 1)).unwrap_err(),
        BrickError::Receipt("every row of a brick receipt carries the brick trailer")
    );
}

#[test]
fn a_comb_miter_must_be_a_sat_drat_row() {
    let (text, _) = adder_brick();
    let rows = rows_of(&text);
    let exhaustive = rows.iter().find(|r| r.id.ends_with("/exhaustive")).unwrap();
    // The enumerated row, renamed `miter`, and the real miter gone.
    let renamed = parse_row_line(
        &exhaustive
            .text
            .replacen("width4/exhaustive", "width4/miter", 1),
    )
    .unwrap();
    assert_eq!(renamed.method, "enumerated");
    assert_eq!(
        required_ids(BrickKind::Comb, ADDER, &[&renamed]).unwrap_err(),
        BrickError::MissingObligation(format!("{ADDER}/miter"))
    );
}

#[test]
fn a_seq_step_row_cites_a_reset_and_every_base_with_its_step() {
    let rows = counter_rows();
    let refs: Vec<&hw_proof::brick::RowLine> = rows.iter().collect();
    assert!(required_ids(BrickKind::Seq, COUNTER, &refs).is_ok());
    let want = BrickError::KindMismatch(
        "a step row must cite a reset row and every invariant base with its step",
    );
    let reset = format!("{COUNTER}/reset");
    let base = format!("{COUNTER}/inv/base");
    let step = format!("{COUNTER}/inv/step");
    for drop in [&reset, &base, &step] {
        let forged: Vec<_> = rows
            .iter()
            .map(|r| {
                if r.kind == Some(hw_proof::RowKind::StepEquiv) {
                    let kept: Vec<&str> = r
                        .cites
                        .iter()
                        .map(String::as_str)
                        .filter(|c| c != drop)
                        .collect();
                    let (head, tail) = r.text.split_once(" cites ").unwrap();
                    let (_, brick) = tail.split_once(" brick ").unwrap();
                    parse_row_line(&format!("{head} cites {} brick {brick}", kept.join(",")))
                        .unwrap()
                } else {
                    r.clone()
                }
            })
            .collect();
        let refs: Vec<&hw_proof::brick::RowLine> = forged.iter().collect();
        assert_eq!(
            required_ids(BrickKind::Seq, COUNTER, &refs).unwrap_err(),
            want,
            "{drop}"
        );
    }
}

#[test]
fn a_seq_base_pairs_with_the_step_of_the_same_stem_by_exact_id() {
    let rows = counter_rows();
    // `inv/step` renamed `inw/step`: one base, one step, no pair.
    let forged: Vec<_> = rows
        .iter()
        .map(|r| {
            if r.id == format!("{COUNTER}/inv/step") {
                parse_row_line(&r.text.replacen("inv/step", "inw/step", 1)).unwrap()
            } else {
                r.clone()
            }
        })
        .collect();
    let refs: Vec<&hw_proof::brick::RowLine> = forged.iter().collect();
    assert_eq!(
        required_ids(BrickKind::Seq, COUNTER, &refs).unwrap_err(),
        BrickError::KindMismatch(
            "an invariant base has no step, or a step no base (<S>/base and <S>/step)"
        )
    );
}

#[test]
fn a_seq_step_without_its_base_is_unpaired_too() {
    let rows = counter_rows();
    let kept: Vec<_> = rows
        .iter()
        .filter(|r| r.id != format!("{COUNTER}/inv/base"))
        .cloned()
        .collect();
    let refs: Vec<&hw_proof::brick::RowLine> = kept.iter().collect();
    assert_eq!(
        required_ids(BrickKind::Seq, COUNTER, &refs).unwrap_err(),
        BrickError::KindMismatch(
            "an invariant base has no step, or a step no base (<S>/base and <S>/step)"
        )
    );
}

#[test]
fn a_seq_functional_miter_must_be_a_sat_drat_row() {
    let rows = counter_rows();
    // Only an enumerated block row named `miter` as the step row: not a SAT row.
    let enumerated = {
        let exh = rows
            .iter()
            .find(|r| r.id.ends_with("/step/exhaustive"))
            .unwrap();
        let (head, tail) = exh.text.split_once(" cites ").unwrap();
        let (_, brick) = tail.split_once(" brick ").unwrap();
        let line = format!("{head} cites - brick {brick}")
            .replacen("kind step-equiv", "kind block", 1)
            .replacen("step/exhaustive", "step/miter", 1);
        parse_row_line(&line).unwrap()
    };
    let kept: Vec<_> = rows
        .iter()
        .filter(|r| !r.id.contains("/step/"))
        .cloned()
        .chain([enumerated])
        .collect();
    let refs: Vec<&hw_proof::brick::RowLine> = kept.iter().collect();
    assert_eq!(
        required_ids(BrickKind::Seq, COUNTER, &refs).unwrap_err(),
        BrickError::MissingObligation(format!("{COUNTER}/.../miter"))
    );
}

#[test]
fn a_citation_relies_on_at_least_the_minimum_its_kind_needs() {
    let adder_rows = rows_of(&adder_brick().0);
    let set = |ids: &[&str]| -> BTreeSet<String> { ids.iter().map(|s| s.to_string()).collect() };
    let low = |m| Err(BrickError::RelianceBelowMinimum(m));
    let check = |kind, prefix: &str, rows: &[hw_proof::brick::RowLine], ids: &[&str]| {
        let owned = set(ids);
        let relied: BTreeSet<&str> = owned.iter().map(String::as_str).collect();
        minimum_reliance(kind, prefix, rows, &relied)
    };
    let miter = format!("{ADDER}/miter");
    let exh = format!("{ADDER}/exhaustive");
    assert!(check(BrickKind::Comb, ADDER, &adder_rows, &[&miter]).is_ok());
    assert_eq!(
        check(BrickKind::Comb, ADDER, &adder_rows, &[&exh]),
        low("a comb citation relies on the miter row")
    );
    let rows = counter_rows();
    let id = |t: &str| format!("{COUNTER}/{t}");
    let all = [
        id("reset"),
        id("inv/base"),
        id("inv/step"),
        id("step/miter"),
        id("step/exhaustive"),
    ];
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    assert!(check(BrickKind::Seq, COUNTER, &rows, &all).is_ok());
    let without = |gone: &[&str]| -> Vec<&str> {
        all.iter()
            .cloned()
            .filter(|i| !gone.iter().any(|g| i.ends_with(g)))
            .collect()
    };
    assert_eq!(
        check(BrickKind::Seq, COUNTER, &rows, &without(&["/reset"])),
        low("a seq citation relies on a reset row")
    );
    assert_eq!(
        check(
            BrickKind::Seq,
            COUNTER,
            &rows,
            &without(&["/step/miter", "/step/exhaustive"])
        ),
        low("a seq citation relies on a functional step row")
    );
    assert_eq!(
        check(BrickKind::Seq, COUNTER, &rows, &without(&["/inv/base"])),
        low("a seq citation relies on every invariant base and step")
    );
    assert_eq!(
        check(BrickKind::Seq, COUNTER, &rows, &without(&["/inv/step"])),
        low("a seq citation relies on every invariant base and step")
    );
}

#[test]
fn a_model_file_name_has_at_most_256_bytes() {
    let ok = "a".repeat(256);
    let long = "a".repeat(257);
    assert!(spec_source_of_files(&[(&ok, b"x")]).is_ok());
    assert!(matches!(
        spec_source_of_files(&[(&long, b"x")]),
        Err(BrickError::ModelFiles(m)) if m.contains("1 to 256 bytes")
    ));
}

#[test]
fn a_chip_name_has_no_forbidden_word() {
    let (text, _) = adder_brick();
    let want = BrickError::Receipt(
        "the chip name is 1 to 64 of [a-z0-9_-], starting with a letter or digit",
    );
    // (on a brick receipt the chip name is `brick`; the name check comes before the chip rules)
    for chip in [
        "proved-chip",
        "chip-verified",
        "silicon_chip",
        "certified-correct",
    ] {
        let forged = text.replacen("chip brick", &format!("chip {chip}"), 1);
        assert_eq!(parse_receipt(&forged).unwrap_err(), want, "{chip}");
    }
    // `improved` and `unverified` are other words: the name is read, and then the chip rules
    // refuse the brick rows, not the name.
    let forged = text.replacen("chip brick", "chip improved-chip", 1);
    assert_ne!(parse_receipt(&forged).unwrap_err(), want);
}

#[test]
fn params_have_a_512_byte_cap_and_no_forbidden_word() {
    let at = |n: usize| format!("a={}", "x".repeat(n - 2));
    assert!(params_grammar(&at(512)).is_ok());
    assert_eq!(
        params_grammar(&at(513)).unwrap_err(),
        BrickError::Params("1 to 512 bytes")
    );
    let want = BrickError::Params("carries a word a receipt never contains");
    for bad in [
        "a=proved",
        "a=1;b=verified",
        "proved=1",
        "a=certified_correct",
        "a=proof_of_correctness",
        "a=silicon",
        "a=fabricated",
        "a=shipped",
    ] {
        assert_eq!(params_grammar(bad).unwrap_err(), want, "{bad}");
    }
    assert!(params_grammar("a=improved;b=unverified").is_ok());
}

#[test]
fn a_reader_takes_at_most_4_mib_and_4096_lines_and_256_brick_receipts() {
    let (text, claim) = adder_brick();
    assert_eq!(
        parse_receipt(&format!("{text}{}", " ".repeat(4 * 1024 * 1024))).unwrap_err(),
        BrickError::Receipt("a receipt is at most 4 MiB")
    );
    let head: String = text.lines().take(4).map(|l| format!("{l}\n")).collect();
    let row = text.lines().find(|l| l.contains("/miter ")).unwrap();
    assert_eq!(
        parse_receipt(&format!("{head}{}end\n", format!("{row}\n").repeat(4097))).unwrap_err(),
        BrickError::Receipt("too many lines")
    );
    // 4096 lines pass the count and meet the duplicate row id instead.
    assert_eq!(
        parse_receipt(&format!("{head}{}end\n", format!("{row}\n").repeat(4096))).unwrap_err(),
        BrickError::Receipt("a row id appears twice")
    );
    let chip = parse_receipt(&chip_with_cite(&claim).0).unwrap();
    let brick = parse_receipt(&text).unwrap();
    let many = vec![brick.clone(); 257];
    assert_eq!(
        verify_chip_cites(&chip, &many).unwrap_err(),
        BrickError::Receipt("more than 256 brick receipts")
    );
    // Within the cap, the same key twice is the refusal.
    assert_eq!(
        verify_chip_cites(&chip, &many[..2]).unwrap_err(),
        BrickError::Receipt("the same brick key is claimed in two pinned brick receipts")
    );
}

#[test]
fn bounded_goes_with_the_kind_bmc_and_its_label() {
    let cpu = ingot4_cpu();
    let reset = cpu.lines().find(|l| l.contains(" kind reset ")).unwrap();
    let label = reset
        .split(' ')
        .skip_while(|w| *w != "label")
        .nth(1)
        .unwrap();
    let (head, _) = reset.split_once(" kind reset ").unwrap();
    let bmc_label = |n: u32| {
        format!(
            "bounded_model_check_to_{n}_clocks_after_reset,_DRAT_certificate_checked_by_drat-check"
        )
    };
    let row = |bound: &str, kind: &str, lab: &str| {
        format!(
            "{} kind {kind} bounded {bound} cites -",
            head.replacen(label, lab, 1)
        )
    };
    assert!(parse_row_line(&row("4", "bmc", &bmc_label(4))).is_ok());
    let want = BrickError::RowLine("bounded and the bmc label go with the kind bmc, and agree");
    for r in [
        row("5", "bmc", &bmc_label(4)),
        row("-", "bmc", &bmc_label(4)),
        row("4", "reset", &bmc_label(4)),
        row("4", "reset", label),
        row("4", "bmc", label),
        row("-", "bmc", label),
        row("-", "reset", &bmc_label(4)),
    ] {
        assert_eq!(parse_row_line(&r).unwrap_err(), want, "{r}");
    }
    // N = 0 is no bound: the label is not a bmc label.
    assert!(parse_row_line(&row("0", "bmc", &bmc_label(0))).is_err());
}

/// A comb brick may state more than one property of one module, each as its own claim
/// `<P>/<property>`.  Every such row is required, so none can be left off the claim line.
#[test]
fn a_comb_claim_requires_the_rows_of_every_property() {
    let (text, _) = adder_brick();
    let rows = rows_of(&text);
    let miter = rows.iter().find(|r| r.id.ends_with("/miter")).unwrap();
    let mut second = miter.clone();
    second.id = format!("{ADDER}/disjoint/miter");
    let mut third = miter.clone();
    third.id = format!("{ADDER}/disjoint/exhaustive");
    // a row that is neither a miter nor an exhaustive row is not pulled in
    let mut other = miter.clone();
    other.id = format!("{ADDER}/note");
    let key: Vec<&hw_proof::brick::RowLine> =
        rows.iter().chain([&second, &third, &other]).collect();
    let need = required_ids(BrickKind::Comb, ADDER, &key).unwrap();
    assert_eq!(need.len(), 4);
    assert!(need.contains(&second.id) && need.contains(&third.id));
    assert!(!need.contains(&other.id));
}

/// The `/miter` row of a further property is held to the rule of `<P>/miter`: it must be a SAT
/// row.  The same key with the row as `sat-drat` is accepted, so the method is the only reason.
#[test]
fn a_property_miter_row_must_be_sat_drat() {
    let (text, _) = adder_brick();
    let rows = rows_of(&text);
    let miter = rows.iter().find(|r| r.id.ends_with("/miter")).unwrap();
    let mut second = miter.clone();
    second.id = format!("{ADDER}/disjoint/miter");
    let key: Vec<&hw_proof::brick::RowLine> = rows.iter().chain([&second]).collect();
    assert!(required_ids(BrickKind::Comb, ADDER, &key)
        .unwrap()
        .contains(&second.id));
    for method in ["exhaustive", "enumerated", "bdd", ""] {
        let mut weak = second.clone();
        weak.method = method.to_string();
        let key: Vec<&hw_proof::brick::RowLine> = rows.iter().chain([&weak]).collect();
        assert_eq!(
            required_ids(BrickKind::Comb, ADDER, &key),
            Err(BrickError::MissingObligation(weak.id.clone())),
            "{method}"
        );
    }
}
