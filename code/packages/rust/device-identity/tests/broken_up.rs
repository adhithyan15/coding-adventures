//! A serial broken up by characters that do not show as letters or digits,
//! length headers that look like letters, and list values. All text is made up.

use device_identity::*;

const SERIAL: &str = "ZQXJ48213977";

fn shown(id: &[u8], name: &str) -> Option<String> {
    let id = (!id.is_empty()).then_some(id);
    admit_name(id, name).map(|t| t.as_str().to_string())
}

/// Each character of the serial (or of a short number) with `separator` between.
fn broken(text: &str, separator: &str) -> String {
    let parts: Vec<String> = text.chars().map(String::from).collect();
    parts.join(separator)
}

/// Combining marks (Mn, Me, including ones Rust calls alphabetic), variation
/// selectors, Mongolian and Khmer invisibles, zero-width characters, fillers,
/// spaces and punctuation.
const SEPARATORS: [&str; 24] = [
    "\u{301}",
    "\u{20dd}",
    "\u{345}",
    "\u{93a}",
    "\u{fe00}",
    "\u{fe0f}",
    "\u{e0100}",
    "\u{e01ef}",
    "\u{180b}",
    "\u{180f}",
    "\u{17b4}",
    "\u{17b5}",
    "\u{200b}",
    "\u{200d}",
    "\u{2060}",
    "\u{feff}",
    "\u{115f}",
    "\u{ffa0}",
    " ",
    "-",
    ".",
    "_",
    "/",
    "\u{b7}",
];

#[test]
fn a_broken_up_serial_is_still_serial_shaped() {
    for separator in SEPARATORS {
        // The long form, and six digits that only the run rule catches.
        for serial in [SERIAL, "482139"] {
            let name = format!("Box {}", broken(serial, separator));
            assert_eq!(shown(b"", &name), None, "{separator:?} {serial}");
        }
    }
    assert_eq!(shown(b"", "Box ZQXJ-4821-3977"), None);
}

#[test]
fn ordinary_model_names_are_still_shown() {
    for name in ["Box LP-800", "Acme TM-T88 VI", "Maker QL-820NWB", "X1234AB"] {
        assert_eq!(shown(b"", name).as_deref(), Some(name));
    }
}

/// A list of command sets is judged one command at a time: its digits do not
/// add up to a serial number.
#[test]
fn a_command_list_is_judged_item_by_item() {
    let list = "PCL5e,PCL6,POSTSCRIPT3,1284.4";
    let id = parse_device_id(format!("MDL:Box;CMD:{list};").as_bytes()).unwrap();
    assert_eq!(id.command_sets.len(), 4);
    assert_eq!(id.fields[1].1, list);
    let id = parse_device_id(b"MDL:Box;CMD:PCL,4 8 2 1 3 9;").unwrap();
    assert!(id.command_sets.is_empty());
    assert_eq!(id.fields[1].1, "<redacted>");
}

fn framed(length: u16, text: &str) -> Vec<u8> {
    [&length.to_be_bytes()[..], text.as_bytes()].concat()
}

/// A first length byte of 0x20 or more (8192 bytes announced, or more) is a
/// header like any other: what did not arrive may be the rest of a serial.
#[test]
fn a_long_announced_length_is_a_cut_whatever_its_bytes() {
    for length in [0x2000, 0x2041, 0x4142, 0x7e7e, 0xffff] {
        let id = framed(length, "MDL:Box;REV:ZQ;");
        assert_eq!(shown(&id, "Box ZQ"), None, "{length:#x}");
        // NUL padding after the last pair does not hide it.
        let padded = framed(length, "MDL:Box;REV:ZQ;\0\0;\0");
        assert_eq!(shown(&padded, "Box ZQ"), None, "{length:#x}");
        // A name that is not the cut value stays.
        assert_eq!(shown(&id, "Box").as_deref(), Some("Box"), "{length:#x}");
    }
    // Text with no header, starting with a key we know, is read as text.
    assert_eq!(
        shown(b"MDL:Box;REV:ZQ;", "Box ZQ").as_deref(),
        Some("Box ZQ")
    );
}

/// A full-width serial key behind a single stray NUL, which the header reading
/// would split in the middle.
#[test]
fn a_stray_nul_before_a_full_width_key_hides_the_serial_ending() {
    let id = format!("\0ＳＮ:{SERIAL};");
    assert_eq!(shown(id.as_bytes(), "Box 3977"), None);
}

/// Six digits are enough, whatever invisible "letter" stands among them.
#[test]
fn a_mark_that_counts_as_a_letter_does_not_end_a_run_of_digits() {
    assert_eq!(shown(b"", "482\u{345}139"), None);
    assert_eq!(shown(b"", "482\u{115f}139"), None);
}

/// A header's length is applied even when the text behind it does not parse.
#[test]
fn a_wrong_length_is_a_cut_even_when_the_text_is_damaged() {
    for length in [100, 0x4142] {
        let id = framed(length, "junk;REV:ZQ;");
        assert_eq!(shown(&id, "Box ZQ"), None, "{length:#x}");
    }
}

/// The announced end falls inside a value: what stands before it counts.
#[test]
fn a_short_announced_length_counts_the_half_value_before_it() {
    let text = "MDL:Box;XID:QZXWV;";
    let announced = 2 + "MDL:Box;XID:QZ".len() as u16;
    assert_eq!(shown(&framed(announced, text), "Box QZ"), None);
}

/// A length that cannot count its own two bytes is a cut too.
#[test]
fn an_impossible_length_is_a_cut() {
    for length in [0, 1] {
        let id = framed(length, "MDL:Box;REV:ZQ;");
        assert_eq!(shown(&id, "Box ZQ"), None, "{length}");
    }
}

/// An exact length and damaged text: the parser refuses, and the last pair,
/// which no `;` closes, still counts.
#[test]
fn a_damaged_answer_behind_an_exact_length_still_hides_its_last_value() {
    let text = "junk;REV:ZQ";
    let id = framed(2 + text.len() as u16, text);
    assert_eq!(shown(&id, "Box ZQ"), None);
}

/// A command list is checked for what the ID gave away, as a whole.
#[test]
fn a_known_serial_in_a_command_list_is_not_kept() {
    let id = parse_device_id(b"SN:ZQXJKWVM;CMD:PCL,ZQXJKWVM;").unwrap();
    assert!(id.command_sets.iter().all(|c| c != "ZQXJKWVM"));
    assert!(id.fields.iter().all(|(_, value)| !value.contains("ZQXJ")));
}

/// `text` with each digit and capital letter as its enclosed form.
fn enclosed(text: &str, digits: [u32; 10], capitals: u32) -> String {
    text.chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => char::from_u32(digits[d as usize]).unwrap(),
            None => char::from_u32(capitals + u32::from(c) - u32::from('A')).unwrap(),
        })
        .collect()
}

/// Zero and then one to nine, the first of which stands apart.
fn run(zero: u32, one: u32) -> [u32; 10] {
    std::array::from_fn(|i| if i == 0 { zero } else { one + i as u32 - 1 })
}

#[test]
fn enclosed_letters_and_digits_are_read_as_plain() {
    let digit_styles = [
        run(0x24ea, 0x2460),   // circled
        run(0x24ff, 0x2474),   // parenthesized
        run(0x1f100, 0x2488),  // with a full stop
        run(0x24ea, 0x24f5),   // double circled
        run(0x1f10b, 0x2776),  // dingbat negative
        run(0x1f10b, 0x2780),  // dingbat sans-serif
        run(0x1f10c, 0x278a),  // dingbat negative sans-serif
        run(0x1f101, 0x1f102), // with a comma
        run(0x1fbf0, 0x1fbf1), // segmented
    ];
    let capital_styles = [
        0x249c, 0x24b6, 0x24d0, 0x1f110, 0x1f130, 0x1f150, 0x1f170, 0x1f1e6,
    ];
    let id = b"SN:ZQXJKWVM;";
    for capitals in capital_styles {
        let copy = enclosed("ZQXJKWVM", run(0, 0), capitals);
        assert_eq!(shown(id, &copy), None, "{capitals:#x} {copy}");
        // And the other way round: the ID enclosed, the name plain.
        let id = format!("SN:{copy};");
        assert_eq!(shown(id.as_bytes(), "Box ZQXJKWVM"), None, "{copy}");
    }
    for digits in digit_styles {
        let copy = enclosed("48203977", digits, 0x24b6);
        assert_eq!(shown(b"", &copy), None, "{copy}");
        assert_eq!(shown(b"SN:48203977;", &copy), None, "{copy}");
        let id = format!("SN:{copy};");
        assert_eq!(shown(id.as_bytes(), "Box 48203977"), None, "{copy}");
        // Each digit is its own, not merely some digit.
        let id = format!("SN:ZQ{};", enclosed("0123456789", digits, 0x24b6));
        assert_eq!(shown(id.as_bytes(), "Box 6789"), None, "{copy}");
    }
}

#[test]
fn superscript_and_subscript_letters_are_read_as_plain() {
    let id = b"SN:ZQXJKWVM;";
    for copy in [
        "\u{1dbb}\u{a7f4}\u{2e3}\u{2b2}\u{1d37}\u{1d42}\u{2c7d}\u{1d39}",
        "Box \u{1d4f}\u{2b7}\u{1d5b}\u{1d50}",
        "Box \u{2096}\u{2b7}\u{1d65}\u{2098}",
    ] {
        assert_eq!(shown(id, copy), None, "{copy}");
    }
    // Every one of them, each standing for its letter.
    let forms = "\u{aa}\u{ba}\u{1d2c}\u{1d2e}\u{1d30}\u{1d31}\u{1d33}\u{1d34}\u{1d35}\u{1d36}\
                 \u{1d37}\u{1d38}\u{1d39}\u{1d3a}\u{1d3c}\u{1d3e}\u{1d3f}\u{1d40}\u{1d41}\u{1d42}\
                 \u{1d43}\u{1d47}\u{1d48}\u{1d49}\u{1d4d}\u{1d4f}\u{1d50}\u{1d52}\u{1d56}\u{1d57}\
                 \u{1d58}\u{1d5b}\u{1d62}\u{1d63}\u{1d64}\u{1d65}\u{2090}\u{2091}\u{2092}\u{2093}\
                 \u{2095}\u{2096}\u{2097}\u{2098}\u{2099}\u{209a}\u{209b}\u{209c}\u{2071}\u{207f}\
                 \u{2b0}\u{2b2}\u{2b3}\u{2b7}\u{2b8}\u{2e1}\u{2e2}\u{2e3}\u{1d9c}\u{1da0}\
                 \u{1dbb}\u{2c7c}\u{2c7d}\u{a7f2}\u{a7f3}\u{a7f4}";
    let plain = "aoABDEGHIJKLMNOPRTUWabdegkmoptuviruvaeoxhklmnpstinhjrwylsxcfzjVCFQ";
    assert_eq!(plain_form(forms), plain);
}

/// The ending of each serial here holds an enclosed zero.
#[test]
fn an_enclosed_zero_counts_in_a_serial_ending() {
    for zero in [
        '\u{24ea}',
        '\u{24ff}',
        '\u{1f100}',
        '\u{1f10b}',
        '\u{1f10c}',
    ] {
        let id = format!("SN:ZQXJKW{zero}7;");
        assert_eq!(shown(id.as_bytes(), "Box KW07"), None, "{zero}");
    }
}
