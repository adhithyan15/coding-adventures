//! Citation spans that must be the cited page's own characters
//! (`adj-facts-stdlib`, issues #15324, #15354, #15151, #14070).
//!
//! Each case asks one row and requires the answer to carry exactly the span the
//! table ships for it. The values are written here as they appear on the page:
//! a no-break space (U+00A0) before "mm", TeX for angle values, a curly
//! apostrophe. JSON output escapes only the backslash, so that is the single
//! rewrite applied before matching.

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

use std::path::PathBuf;
use std::process::Command;

/// Run one query against a shipped library and return the CLI's JSON.
fn ask(library: &str, query: &str) -> String {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../specs/data/adj-facts-stdlib")
        .join(library);
    let name = src.file_name().unwrap().to_str().unwrap().to_owned();
    let dir = scratch("spanfidelity");
    std::fs::copy(&src, dir.join(&name)).expect("copy shipped library");
    std::fs::write(dir.join("case.adj"), format!("import \"{name}\"\n? {query}\n")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(dir.join("case.adj"))
        .output()
        .expect("run adj-lang-cli");
    assert!(out.status.success(), "cli should succeed for {query}");
    String::from_utf8(out.stdout).unwrap()
}

fn assert_cites(library: &str, cases: &[(&str, &str)]) {
    for (query, span) in cases {
        let out = ask(library, query);
        let wanted = format!("\"source\":\"{}\"", span.replace('\\', "\\\\"));
        assert!(out.contains(&wanted), "{query} must cite {span:?}: {out}");
    }
}

#[test]
fn soil_rows_keep_the_no_break_space() {
    assert_cites(
        "earth-science/soil-texture-class.adj",
        &[
            ("soil_texture_class(clay, $D)", "The smallest particles are clay particles and are classified as having diameters of less than 0.002\u{a0}mm."),
            ("soil_texture_class(silt, $D)", "The next smallest particles are silt particles and have diameters between 0.002\u{a0}mm and 0.05\u{a0}mm (in USDA Soil Taxonomy)."),
            ("soil_texture_class(sand, $D)", "The largest particles are sand particles and are larger than 0.05\u{a0}mm in diameter."),
        ],
    );
}

#[test]
fn angle_rows_quote_the_page_tex() {
    assert_cites(
        "geometry/angle-types.adj",
        &[
            ("angle_condition(acute, $C)", r"An acute angle is an angle whose measure is between \(0^{\circ}\) and \(90^{\circ}\)."),
            ("angle_condition(right, $C)", r"A right angle is an angle whose measure is \(90^{\circ}\)."),
            ("angle_condition(obtuse, $C)", r"An obtuse angle is an angle whose measure is between \(90^{\circ}\) and \(180^{\circ}\)."),
            ("angle_condition(straight, $C)", r"A straight angle is an angle whose measure is \(180^{\circ}\)."),
            ("angle_condition(reflex, $C)", r"A reflex angle is an angle whose measure is greater than \(180^{\circ}\)."),
        ],
    );
    assert_cites(
        "geometry/angle-pairs.adj",
        &[
            ("angle_pair(complementary, $C)", r"Two angles are complementary if the sum of their measures equals \(90^{\circ}\)."),
            ("angle_pair(supplementary, $C)", r"Two angles are supplementary if the sum of their measures equals \(180^{\circ}\)."),
            ("angle_pair(vertical, $C)", "When two lines intersect, the opposite angles are called vertical angles, and vertical angles have equal measure."),
            ("angle_pair(adjacent, $C)", "Two angles with the same starting point or vertex and one common side are called adjacent angles."),
        ],
    );
}

#[test]
fn lab_rows_cite_their_own_description() {
    assert_cites(
        "chemistry/lab-equipment.adj",
        &[
            ("equipment_use(beaker, $U)", "Used to hold varying volumes of liquid"),
            ("equipment_use(graduated_cylinder, $U)", "Used for measuring many different volumes"),
            ("equipment_use(bunsen_burner, $U)", "Used to heat things"),
            ("equipment_use(test_tube, $U)", "Used to hold and mix small samples"),
            ("equipment_use(funnel, $U)", "Used to aide in the transfer of liquids"),
            ("equipment_use(buret, $U)", "Often used for titrations or dispensing specific volumes of liquids"),
            ("equipment_use(watch_glass, $U)", "Used to evaporate a liquid, to heat small portions of a substance"),
        ],
    );
}

#[test]
fn composed_digests_are_replaced_by_page_sentences() {
    assert_cites(
        "language/contraction.adj",
        &[("contraction(dont, $E)", "Contractions are a unique type of word that combines two or more other words in a shortened form, usually with an apostrophe.")],
    );
    assert_cites(
        "chemistry/acids-bases.adj",
        &[("acid_or_base(nitric_acid, $C)", r"As it turns out, there are very few strong acids, which are given in Table \(\PageIndex{1}\). If an acid is not listed here, it is a weak acid.")],
    );
    assert_cites(
        "chemistry/ph-scale.adj",
        &[("substance_ph(lemon_juice, $P)", r"Table \(\PageIndex{1}\) gives the typical pH values of some common substances.")],
    );
}
