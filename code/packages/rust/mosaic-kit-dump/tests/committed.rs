//! The committed dumps are the ones MosaicBook shows. This fails when they no
//! longer match what the kit, the checker and the reader produce.
//!
//! To regenerate, from `code/packages/rust`:
//!
//! ```text
//! cargo run --locked -p mosaic-kit-dump -- ../../programs/go/mosaicbook-server/kernel
//! ```

use std::collections::BTreeMap;
use std::path::Path;

use mosaic_kit_dump::{dump_files, FILE_MAX_BYTES, ROSTER_FILE};
use mosaic_semantics::Primitive;

fn committed() -> BTreeMap<String, String> {
    let directory =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../programs/go/mosaicbook-server/kernel");
    std::fs::read_dir(directory)
        .expect("the kernel directory")
        .map(|entry| {
            let entry = entry.expect("a directory entry");
            let name = entry.file_name().into_string().expect("an ASCII name");
            let contents = std::fs::read_to_string(entry.path()).expect("a readable dump");
            (name, contents)
        })
        .collect()
}

fn generated() -> BTreeMap<String, String> {
    dump_files().expect("a dump").into_iter().collect()
}

#[test]
fn the_committed_files_are_exactly_what_the_tool_writes() {
    let (committed, generated) = (committed(), generated());
    assert_eq!(
        committed.keys().collect::<Vec<_>>(),
        generated.keys().collect::<Vec<_>>(),
        "a file is missing or extra; regenerate (see this file's header)"
    );
    for (name, contents) in &generated {
        assert!(
            committed[name] == *contents,
            "{name} is stale; regenerate (see this file's header)"
        );
    }
}

#[test]
fn there_is_one_dump_per_primitive_and_it_is_plain_bounded_ascii() {
    let files = generated();
    assert_eq!(files.len(), Primitive::ALL.len() + 1);
    for primitive in Primitive::ALL {
        let tag = primitive.semantics().tag;
        assert!(files[&format!("{tag}.kdump")].starts_with("mosaic-kernel-dump\t1\n"));
        assert!(files[ROSTER_FILE].contains(&format!("primitive\t{tag}\n")));
    }
    for contents in files.values() {
        assert!(contents.len() <= FILE_MAX_BYTES);
        assert!(contents.ends_with("\nend\n"));
        assert!(contents
            .bytes()
            .all(|b| b == b'\n' || b == b'\t' || (b' '..=b'~').contains(&b)));
    }
}

/// The lines of one case of the button's dump.
fn case<'a>(dump: &'a str, title: &str) -> Vec<&'a str> {
    let head = format!("case\t{title}");
    dump.lines()
        .skip_while(|line| *line != head)
        .take_while(|line| *line != "endcase")
        .collect()
}

#[test]
fn the_button_has_the_four_stories_and_each_says_what_the_kit_did() {
    let dump = &generated()["HostButton.kdump"];
    for story in ["enabled", "disabled", "long-name", "hostile-name"] {
        assert!(dump.contains(&format!("\nstory\t{story}\t")), "{story}");
    }
    assert!(dump.contains("say\tSave, button\n"));
    assert!(dump.contains("say\tSave, button, dimmed\n"));
    let at_cap = case(dump, "A name at the cap");
    assert!(at_cap.contains(&"summary\t2\t1\t0"));
    let said = at_cap
        .iter()
        .find_map(|l| l.strip_prefix("say\t"))
        .expect("a line");
    // All 1,024 bytes of the name are said: nothing is cut or trimmed.
    assert_eq!(said.strip_suffix(", button").map(str::len), Some(1024));
    assert!(
        case(dump, "One byte over the cap").contains(&"refused\ttext is longer than 1024 bytes")
    );
    assert!(case(dump, "Newline and tab").contains(&"say\tDelete everything, button"));
    assert!(case(dump, "Direction marks").contains(&"say\tSave, button"));
    for refused in ["Right-to-left override", "Right-to-left isolate"] {
        let lines = case(dump, refused);
        assert!(
            lines.iter().any(|l| l.starts_with("refused\t")),
            "{refused}"
        );
        assert!(!lines.iter().any(|l| l.starts_with("node\t")), "{refused}");
    }
    assert!(case(dump, "Nothing visible").contains(&"refused\ta name cannot be empty"));
    let long = case(dump, "A very long string");
    assert!(long[1].starts_with("input\t100000\t"));
    assert!(long.contains(&"refused\ttext is longer than 65536 bytes"));
}

/// The containers' stories show reading order, a group's start and end, the
/// empty finding, and both bounds at the cap and one over it.
#[test]
fn the_containers_have_their_stories() {
    let files = generated();
    let column = &files["Column.kdump"];
    assert!(case(column, "Read top to bottom")
        .windows(3)
        .any(|w| w == ["say\tFirst line", "say\tSecond line", "say\tThird line"]));
    assert!(case(column, "Nothing in it").contains(&"finding\tempty-container\t1"));
    assert!(case(column, "An empty one inside a full one").contains(&"finding\tempty-container\t3"));
    assert!(case(column, "One child").contains(&"summary\t3\t1\t0"));
    assert!(case(column, "100 children").contains(&"summary\t102\t100\t0"));
    // The recorder's root and 63 levels, with nothing found.
    assert!(case(column, "63 levels, the cap").contains(&"summary\t64\t1\t0"));
    assert!(case(column, "64 levels, one over the cap")
        .contains(&"refused\tnested deeper than 63 levels"));
    assert!(case(column, "1,025 children, one over the cap")
        .contains(&"refused\tmore than 1024 children"));
    assert!(case(&files["Row.kdump"], "Read start to end").contains(&"say\tSave, button"));

    let group = &files["Group.kdump"];
    let nested: Vec<&str> = case(group, "A group in a group")
        .into_iter()
        .filter_map(|line| line.strip_prefix("say\t"))
        .collect();
    assert_eq!(
        nested,
        [
            "Payment, group",
            "Choose how to pay",
            "Card, group",
            "Visa",
            "Save, button",
            "Card, end of group",
            "Payment, end of group",
        ]
    );
    assert!(case(group, "A name and nothing in it").contains(&"finding\tempty-container\t1"));
    assert!(case(group, "Right-to-left override")
        .iter()
        .any(|l| l.starts_with("refused\t")));
}
