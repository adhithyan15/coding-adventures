//! Rows that used to inherit a citation to a page or sentence about something
//! else (`adj-facts-stdlib`, issues #15311, #15173, #15135, #13931).
//!
//! Each case asks one row and requires the answer to carry that row's own
//! sentence and page, adjacent in the citation object.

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
    let dir = scratch("rowsources");
    std::fs::copy(&src, dir.join(&name)).expect("copy shipped library");
    std::fs::write(
        dir.join("case.adj"),
        format!("import \"{name}\"\n? {query}\n"),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(dir.join("case.adj"))
        .output()
        .expect("run adj-lang-cli");
    assert!(out.status.success(), "cli should succeed for {query}");
    String::from_utf8(out.stdout).unwrap()
}

/// JSON escapes the backslash and the double quote in these spans.
fn json(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn assert_cites(library: &str, cases: &[(&str, &str, &str)]) {
    for (query, span, locator) in cases {
        let out = ask(library, query);
        let wanted = format!("\"source\":\"{}\",\"locator\":\"{locator}\"", json(span));
        assert!(out.contains(&wanted), "{query} must cite {span:?}: {out}");
    }
}

#[test]
fn major_organs_rows_cite_their_own_sentence() {
    assert_cites(
        "biology/major-organs.adj",
        &[
            (
                "organ_function(lungs, $V)",
                r#"At the same time, carbon dioxide, a waste gas, moves from your blood to the lungs and is exhaled (breathed out). This process, called gas exchange, is essential to life."#,
                "https://www.nhlbi.nih.gov/health/lungs",
            ),
            (
                "organ_function(liver, $V)",
                r#"Your liver is the largest organ inside your body. It helps your body digest food, store energy, and remove poisons."#,
                "https://medlineplus.gov/liverdiseases.html",
            ),
            (
                "organ_function(kidneys, $V)",
                r#"You have two kidneys that filter your blood, removing wastes and extra water to make urine."#,
                "https://www.niddk.nih.gov/health-information/kidney-disease/kidneys-how-they-work",
            ),
            (
                "organ_function(brain, $V)",
                r#"Your brain is the control center of your body."#,
                "https://medlineplus.gov/braindiseases.html",
            ),
            (
                "organ_function(stomach, $V)",
                r#"Your stomach is an organ between your esophagus and small intestine. It is where digestion of protein begins. The stomach has three tasks. It stores swallowed food. It mixes the food with stomach acids. Then it sends the mixture on to the small intestine."#,
                "https://medlineplus.gov/stomachdisorders.html",
            ),
        ],
    );
}

#[test]
fn body_systems_rows_cite_their_own_sentence() {
    assert_cites(
        "biology/body-systems.adj",
        &[
            (
                "body_system_function(respiratory, $V)",
                r#"When the respiratory system is mentioned, people generally think of breathing, but breathing is only one of the activities of the respiratory system."#,
                "https://training.seer.cancer.gov/anatomy/respiratory/",
            ),
            (
                "body_system_function(circulatory, $V)",
                r#"Your heart is at the center of your circulatory system. This system is a network of blood vessels, such as arteries, veins, and capillaries, that carries blood to and from all areas of your body."#,
                "https://www.nhlbi.nih.gov/health/heart",
            ),
            (
                "body_system_function(nervous, $V)",
                r#"Together, your brain and spinal cord serve as the main "processing center" for the entire nervous system, and control all the functions of your body."#,
                "https://medlineplus.gov/ency/article/007456.htm",
            ),
            (
                "body_system_function(skeletal, $V)",
                r#"The bones of the skeleton provide support for the soft tissues."#,
                "https://medlineplus.gov/ency/imagepages/9065.htm",
            ),
            (
                "body_system_function(muscular, $V)",
                r#"Muscle tissue is composed primarily of contractile cells. Contractile cells have the ability to produce movement."#,
                "https://medlineplus.gov/ency/imagepages/9676.htm",
            ),
        ],
    );
}

#[test]
fn kidney_parts_rows_cite_their_own_sentence() {
    assert_cites(
        "anatomy/kidney-parts.adj",
        &[
            (
                "kidney_part(renal_cortex, $V)",
                r#"The outer, reddish region, next to the capsule, is the renal cortex."#,
                "https://training.seer.cancer.gov/anatomy/urinary/components/kidney.html",
            ),
            (
                "kidney_part(nephron, $V)",
                r#"Each of your kidneys is made up of about a million filtering units called nephrons."#,
                "https://www.niddk.nih.gov/health-information/kidney-disease/kidneys-how-they-work",
            ),
            (
                "kidney_part(ureter, $V)",
                r#"The urine flows from the kidneys to the bladder through two thin tubes of muscle called ureters, one on each side of your bladder."#,
                "https://www.niddk.nih.gov/health-information/kidney-disease/kidneys-how-they-work",
            ),
        ],
    );
}

#[test]
fn skin_layer_function_rows_cite_their_own_sentence() {
    assert_cites(
        "anatomy/skin-layer-function.adj",
        &[
            (
                "skin_layer_function($L, insulator)",
                r#"The subcutis is also known as the hypodermis or subcutaneous layer, and functions as both an insulator, conserving the body's heat, and as a shock-absorber, protecting the inner organs."#,
                "https://training.seer.cancer.gov/melanoma/anatomy/layers.html",
            ),
            (
                "skin_layer_function($L, shock_absorber)",
                r#"The subcutis is also known as the hypodermis or subcutaneous layer, and functions as both an insulator, conserving the body's heat, and as a shock-absorber, protecting the inner organs."#,
                "https://training.seer.cancer.gov/melanoma/anatomy/layers.html",
            ),
        ],
    );
}

/// The row the cited page did not state is gone, so the library abstains.
#[test]
fn renal_medulla_abstains() {
    let out = ask(
        "anatomy/kidney-parts.adj",
        "kidney_part(renal_medulla, $Role)",
    );
    assert!(
        out.contains("\"abstained\":true"),
        "renal_medulla abstains: {out}"
    );
}
