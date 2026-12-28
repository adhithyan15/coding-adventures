//! The figures of SAFEX22 §6: metered steps a byte for each built-in, on the
//! worst shape found for it, and on a shape for each significant path.
//!
//! A shape is `prefix`, then `unit` repeated to 64 KiB, then `suffix`. A unit
//! is written as pieces, each with how many times it is repeated.
//!
//! **How the worst shapes were looked for.** For every built-in, validating and
//! searching: every unit of one or two tokens of the format's alphabet under
//! each of a set of prefixes, then hill-climbing with restarts, changing the
//! prefix, unit and suffix, on inputs of 4 KiB (units to 700 characters), then
//! sweeps over the length of a label or a run. The winners were measured again
//! at 64 KiB. They are the worst **found**, not bounds: nothing here shows that
//! no text costs more.
//!
//! **The path shapes** (`+build`, parameters, escapes, ports, leap days, ...)
//! are not the worst. They are here so that a change in the cost of any part of
//! a built-in moves a pinned figure. Each also pins whether the built-in
//! matched, so that a shape which stops reaching its path fails. Steps are
//! deterministic, so figures are pinned to a tenth of a step a byte: one that
//! moves means the module, the language or the engine changed, and SAFEX22 §6
//! may need to.

mod support;

use support::{search, whole};

const SIZE: usize = 1 << 16;

struct Shape {
    prefix: &'static str,
    unit: &'static [(&'static str, usize)],
    suffix: &'static str,
    /// Metered steps a byte, in tenths.
    tenths: u64,
    /// Validating: the text is accepted. Searching: something is found.
    found: bool,
}

const fn s(
    prefix: &'static str,
    unit: &'static [(&'static str, usize)],
    suffix: &'static str,
    tenths: u64,
    found: bool,
) -> Shape {
    Shape {
        prefix,
        unit,
        suffix,
        tenths,
        found,
    }
}

struct Row {
    name: &'static str,
    /// Empty: the format has a longest text, so validating does not grow with
    /// the input.
    validate: &'static [Shape],
    search: &'static [Shape],
}

#[rustfmt::skip]
const ROWS: &[Row] = &[
    Row {
        name: "ipv4_address",
        validate: &[],
        search: &[
            s("", &[("2.2.22.!", 1)], ".a", 289, false),
            s("", &[("5.2.2125.2.212", 1)], "!", 283, false),
            s("", &[("255.255.255.255 ", 1)], "", 218, true),
        ],
    },
    Row {
        name: "uuid",
        validate: &[],
        search: &[
            s("", &[("a", 1)], "!", 360, false),
            s("", &[("00000000-0000-1000-8000-000000000000 ", 1)], "", 221, true),
            s("", &[("aaaaaaaa-aaaa-1aaa-8aaa-", 1)], "", 215, false),
        ],
    },
    Row {
        name: "versioned_uuid",
        validate: &[],
        search: &[
            s("", &[("a", 1)], "!", 360, false),
            s("", &[("00000000-0000-1000-8000-000000000000 ", 1)], "", 221, true),
            s("", &[("aaaaaaaa-aaaa-1aaa-8aaa-", 1)], "", 214, false),
        ],
    },
    Row {
        name: "hex_colour",
        validate: &[],
        search: &[
            s("", &[("#", 1)], "", 230, false),
            s("", &[("#aaa ", 1)], "", 174, true),
            s("", &[("#aaaaaaaa ", 1)], "", 125, true),
        ],
    },
    Row {
        name: "email_address",
        validate: &[
            s("a@a", &[(".", 1), ("a", 61)], "", 276, true),
            s("a@a", &[("a", 45), ("1aaaaa1.", 1)], "", 276, false),
            s("", &[("a", 1)], "@a.a", 190, true),
            s("a.", &[("a", 1)], "@a", 190, true),
            s("a@a", &[(".a", 1)], "", 165, true),
            s("a@a", &[("-a", 1)], "", 0, false),
        ],
        search: &[
            s("a.", &[("@a--------", 1)], "!", 491, true),
            s("a", &[("@a", 1), ("-", 60)], "", 515, true),
            s("a.", &[("a", 1)], "", 420, false),
            s("", &[("a@a.a ", 1)], "", 288, true),
            s("", &[("a.a@a.a-a.a, ", 1)], "", 270, true),
        ],
    },
    Row {
        name: "email_address_text",
        validate: &[
            s("a@a", &[(".", 1), ("a", 61)], "", 168, true),
            s("a@a", &[("a", 45), ("1aaaaa1.", 1)], "", 168, false),
            s("", &[("a", 1)], "@a.a", 120, true),
            s("a.", &[("a", 1)], "@a", 120, true),
            s("a@a", &[(".a", 1)], "", 110, true),
            s("a@a", &[("-a", 1)], "", 0, false),
        ],
        search: &[
            s("1.0e", &[("@a", 1), ("-", 59)], "", 335, true),
            s("a.", &[("@a--------", 1)], "!", 307, true),
            s("a", &[("@a", 1), ("-", 60)], "", 335, true),
            s("a.", &[("a", 1)], "", 240, false),
            s("", &[("a@a.a ", 1)], "", 155, true),
            s("", &[("a.a@a.a-a.a, ", 1)], "", 155, true),
        ],
    },
    Row {
        name: "dot_atom_email_address",
        validate: &[
            s("a@a", &[(".", 1), ("a", 61)], "", 276, true),
            s("a@a", &[("a", 45), ("1aaaaa1.", 1)], "", 276, false),
            s("", &[("a", 1)], "@a.a", 220, true),
            s("a.", &[("a", 1)], "@a", 230, true),
            s("a@a", &[(".a", 1)], "", 165, true),
            s("a@a", &[("-a", 1)], "", 0, false),
        ],
        search: &[
            s("1.0e", &[("a", 1)], "!", 590, false),
            s("a.", &[("@a--------", 1)], "!", 524, true),
            s("a", &[("@a", 1), ("-", 60)], "", 554, true),
            s("a.", &[("a", 1)], "", 590, false),
            s("", &[("a@a.a ", 1)], "", 298, true),
            s("", &[("a.a@a.a-a.a, ", 1)], "", 281, true),
        ],
    },
    Row {
        name: "dot_atom_email_address_text",
        validate: &[
            s("a@a", &[(".", 1), ("a", 61)], "", 168, true),
            s("a@a", &[("a", 45), ("1aaaaa1.", 1)], "", 168, false),
            s("", &[("a", 1)], "@a.a", 150, true),
            s("a.", &[("a", 1)], "@a", 160, true),
            s("a@a", &[(".a", 1)], "", 110, true),
            s("a@a", &[("-a", 1)], "", 0, false),
        ],
        search: &[
            s("1.0e", &[("a", 1)], "!", 410, false),
            s("a.", &[("@a--------", 1)], "!", 340, true),
            s("a", &[("@a", 1), ("-", 60)], "", 374, true),
            s("a.", &[("a", 1)], "", 410, false),
            s("", &[("a@a.a ", 1)], "", 165, true),
            s("", &[("a.a@a.a-a.a, ", 1)], "", 172, true),
        ],
    },
    Row {
        name: "full_date",
        validate: &[],
        search: &[
            s("", &[("02-2900-", 1)], "", 375, false),
            s("", &[("0", 1)], "", 360, false),
            s("", &[("00-02-29", 1)], "", 375, false),
            s("", &[("2000-02-29 ", 1)], "", 327, true),
            s("", &[("1900-02-29 ", 1)], "", 332, false),
            s("", &[("2023-04-31 ", 1)], "", 302, false),
            s("", &[("2023-02-30 ", 1)], "", 292, false),
            s("", &[("2023-12-31 ", 1)], "", 303, true),
        ],
    },
    Row {
        name: "full_date_text",
        validate: &[],
        search: &[
            s("", &[("02-2900-", 1)], "", 169, false),
            s("", &[("0", 1)], "", 120, false),
            s("", &[("00-02-29", 1)], "", 169, false),
            s("", &[("2000-02-29 ", 1)], "", 131, true),
            s("", &[("1900-02-29 ", 1)], "", 141, false),
            s("", &[("2023-04-31 ", 1)], "", 111, false),
            s("", &[("2023-02-30 ", 1)], "", 101, false),
            s("", &[("2023-12-31 ", 1)], "", 106, true),
        ],
    },
    Row {
        name: "full_time",
        validate: &[
            s("00:00:00.", &[("0", 1)], "Z", 220, true),
            s("00:00:00.", &[("0", 1)], "+23:59", 220, true),
            s("00:00:00.", &[("0", 1)], "", 220, false),
        ],
        search: &[
            s("00:00:00.", &[("0", 1)], "", 630, false),
            s("00:00:00.", &[("0", 1)], "Z", 630, true),
            s("", &[("23:59:60Z ", 1)], "", 369, true),
            s("", &[("00:00:00.5+23:59 ", 1)], "", 398, true),
        ],
    },
    Row {
        name: "full_time_text",
        validate: &[
            s("00:00:00.", &[("0", 1)], "Z", 110, true),
            s("00:00:00.", &[("0", 1)], "+23:59", 110, true),
            s("00:00:00.", &[("0", 1)], "", 110, false),
        ],
        search: &[
            s("00:00:00.", &[("0", 1)], "", 220, false),
            s("00:00:00.", &[("0", 1)], "Z", 220, true),
            s("", &[("23:59:60Z ", 1)], "", 94, true),
            s("", &[("00:00:00.5+23:59 ", 1)], "", 113, true),
        ],
    },
    Row {
        name: "date_time",
        validate: &[
            s("2000-01-01T00:00:00.", &[("0", 1)], "Z", 320, true),
            s("2000-02-29T00:00:00.", &[("0", 1)], "-23:59", 320, true),
            s("2000-01-01T00:00:00.", &[("0", 1)], "", 320, false),
        ],
        search: &[
            s("2000-01-01T00:00:00.", &[("0", 1)], "", 1250, false),
            s("2000-01-01T00:00:00.", &[("0", 1)], "Z", 1250, true),
            s("", &[("2000-02-29T23:59:60Z ", 1)], "", 885, true),
            s("", &[("1900-02-29T00:00:00Z ", 1)], "", 756, false),
            s("", &[("2023-12-31t00:00:00.5-23:59 ", 1)], "", 837, true),
        ],
    },
    Row {
        name: "date_time_text",
        validate: &[
            s("2000-01-01T00:00:00.", &[("0", 1)], "Z", 110, true),
            s("2000-02-29T00:00:00.", &[("0", 1)], "-23:59", 110, true),
            s("2000-01-01T00:00:00.", &[("0", 1)], "", 110, false),
        ],
        search: &[
            s("2000-01-01T00:00:00.", &[("0", 1)], "", 230, false),
            s("2000-01-01T00:00:00.", &[("0", 1)], "Z", 230, true),
            s("", &[("2000-02-29T23:59:60Z ", 1)], "", 116, true),
            s("", &[("1900-02-29T00:00:00Z ", 1)], "", 106, false),
            s("", &[("2023-12-31t00:00:00.5-23:59 ", 1)], "", 103, true),
        ],
    },
    Row {
        name: "semantic_version",
        validate: &[
            s("1.0.0-a.", &[("1", 1)], "", 450, true),
            s("1.0.0-", &[("1", 1)], "a", 440, true),
            s("1.0.0-a", &[(".1", 1)], "", 280, true),
            s("1.0.0-a", &[(".a-", 1)], "", 297, true),
            s("1.0.0+", &[("a", 1)], "", 360, true),
            s("1.0.0+a", &[(".a", 1)], "", 205, true),
            s("1.0.0+a", &[(".0-", 1)], "", 260, true),
            s("1.0.0-a+a", &[(".a", 1)], "", 205, true),
            s("", &[("1", 1)], ".0.0", 180, true),
        ],
        search: &[
            s("9.", &[("1", 1), ("0", 51)], "", 670, false),
            s("9.", &[("90", 1)], "", 665, false),
            s("1.0.0-a.", &[("1", 1)], "", 450, true),
            s("", &[("0.0.0+a ", 1)], "", 444, true),
            s("", &[("0.0.0-a ", 1)], "", 455, true),
            s("", &[("1.0.0-0.a1.2+b.03 ", 1)], "", 359, true),
            s("1.0.0+", &[("a", 1)], "", 360, true),
            s("1.0.0+a", &[(".a", 1)], "", 205, true),
            s("1.0.0-a", &[(".a", 1)], "", 250, true),
            s("", &[("1.0.0+", 1)], "", 366, true),
        ],
    },
    Row {
        name: "semantic_version_text",
        validate: &[
            s("1.0.0-a.", &[("1", 1)], "", 220, true),
            s("1.0.0-", &[("1", 1)], "a", 210, true),
            s("1.0.0-a", &[(".1", 1)], "", 165, true),
            s("1.0.0-a", &[(".a-", 1)], "", 143, true),
            s("1.0.0+", &[("a", 1)], "", 130, true),
            s("1.0.0+a", &[(".a", 1)], "", 90, true),
            s("1.0.0+a", &[(".0-", 1)], "", 107, true),
            s("1.0.0-a+a", &[(".a", 1)], "", 90, true),
            s("", &[("1", 1)], ".0.0", 50, true),
        ],
        search: &[
            s("9.", &[("1", 1), ("0", 51)], "", 180, false),
            s("9.", &[("90", 1)], "", 175, false),
            s("1.0.0-a.", &[("1", 1)], "", 220, true),
            s("", &[("0.0.0+a ", 1)], "", 100, true),
            s("", &[("0.0.0-a ", 1)], "", 111, true),
            s("", &[("1.0.0-0.a1.2+b.03 ", 1)], "", 122, true),
            s("1.0.0+", &[("a", 1)], "", 130, true),
            s("1.0.0+a", &[(".a", 1)], "", 90, true),
            s("1.0.0-a", &[(".a", 1)], "", 135, true),
            s("", &[("1.0.0+", 1)], "", 98, true),
        ],
    },
    Row {
        name: "unsigned_integer",
        validate: &[
            s("", &[("1", 1)], "", 80, true),
        ],
        search: &[
            s("", &[("0", 1)], "", 120, true),
            s("", &[("1234567890 ", 1)], "", 85, true),
        ],
    },
    Row {
        name: "integer",
        validate: &[
            s("", &[("1", 1)], "", 80, true),
            s("-", &[("1", 1)], "", 80, true),
        ],
        search: &[
            s("", &[("0", 1)], "", 140, true),
            s("", &[("-", 1)], "", 90, false),
            s("", &[("-10 ", 1)], "", 103, true),
            s("", &[("-0 ", 1)], "", 103, true),
        ],
    },
    Row {
        name: "decimal_number",
        validate: &[
            s("1.0", &[("0", 1)], "", 80, true),
            s("-1", &[("1", 1)], ".0", 50, true),
            s("-0.", &[("0", 1)], "", 80, true),
        ],
        search: &[
            s("1", &[("0", 1)], "", 150, false),
            s("", &[("-0.0 ", 1)], "", 104, true),
            s("", &[("1.1.", 1)], "", 113, true),
            s("1.", &[("0", 1)], "", 80, true),
        ],
    },
    Row {
        name: "json_number",
        validate: &[
            s("", &[("1", 1)], "", 140, true),
            s("1", &[("0", 1)], "", 140, true),
            s("-1.", &[("0", 1)], "", 120, true),
            s("1e", &[("0", 1)], "", 80, true),
            s("-1.0E+", &[("0", 1)], "", 80, true),
        ],
        search: &[
            s("", &[("0", 1)], "", 200, true),
            s("", &[("-0.0e+0 ", 1)], "", 81, true),
            s("", &[("1e", 1)], "", 110, true),
            s("1.", &[("0", 1)], "", 120, true),
            s("1e-", &[("0", 1)], "", 80, true),
        ],
    },
    Row {
        name: "host_name",
        validate: &[],
        search: &[
            s("", &[("0", 1)], "", 12739, false),
            s("", &[("a", 1)], "", 12702, true),
            s("", &[("a.", 1)], "", 12702, true),
            s("", &[("-", 1)], "", 12726, false),
            s("", &[("example.com ", 1)], "", 293, true),
            s("", &[("a", 63), (".", 1)], "", 12702, true),
        ],
    },
    Row {
        name: "http_url",
        validate: &[
            s("http://a:", &[("0", 1)], "", 840, true),
            s("http://a/", &[("a", 1)], "!", 720, true),
            s("http://a/", &[("/a", 1)], "", 710, true),
            s("http://a/", &[("%41", 1)], "", 263, true),
            s("http://a?", &[("a?/", 1)], "", 660, true),
            s("http://a#", &[("a?/", 1)], "", 640, true),
            s("http://a/?", &[("%41", 1)], "#a", 243, true),
            s("HTTPS://1.1.1.1:65535/", &[("a", 1)], "", 720, true),
        ],
        search: &[
            s("http://", &[("a", 61), (".", 1), ("a", 61), (".", 1), ("a", 61), (".", 1), ("a", 63), ("http://", 1)], "0", 933, true),
            s("http://a:", &[("0", 1)], "", 840, true),
            s("http://a/", &[("a", 1)], "!", 720, true),
            s("http://", &[("a", 61), (".http://", 1)], "0", 720, true),
            s("http://a", &[("0", 1), ("a", 61), ("http://a", 1)], "a", 910, true),
            s("", &[("http://a.a ", 1)], "", 600, true),
            s("", &[("http://255.255.255.255:65535/%41?a#a ", 1)], "", 640, true),
            s("", &[("https://a:00080/a/a/ ", 1)], "", 679, true),
            s("", &[("://", 1)], "", 370, false),
        ],
    },
    Row {
        name: "http_url_text",
        validate: &[
            s("http://a:", &[("0", 1)], "", 270, true),
            s("http://a/", &[("a", 1)], "!", 450, true),
            s("http://a/", &[("/a", 1)], "", 440, true),
            s("http://a/", &[("%41", 1)], "", 173, true),
            s("http://a?", &[("a?/", 1)], "", 390, true),
            s("http://a#", &[("a?/", 1)], "", 370, true),
            s("http://a/?", &[("%41", 1)], "#a", 153, true),
            s("HTTPS://1.1.1.1:65535/", &[("a", 1)], "", 450, true),
        ],
        search: &[
            s("http://", &[("a", 61), (".", 1), ("a", 61), (".", 1), ("a", 61), (".", 1), ("a", 63), ("http://", 1)], "0", 375, true),
            s("http://a:", &[("0", 1)], "", 270, true),
            s("http://a/", &[("a", 1)], "!", 450, true),
            s("http://", &[("a", 61), (".http://", 1)], "0", 449, true),
            s("http://a", &[("0", 1), ("a", 61), ("http://a", 1)], "a", 362, true),
            s("", &[("http://a.a ", 1)], "", 248, true),
            s("", &[("http://255.255.255.255:65535/%41?a#a ", 1)], "", 284, true),
            s("", &[("https://a:00080/a/a/ ", 1)], "", 268, true),
            s("", &[("://", 1)], "", 100, false),
        ],
    },
    Row {
        name: "mime_type",
        validate: &[
            s("a/", &[("a", 1)], "", 580, true),
            s("a/a", &[(" ", 1)], ";", 60, true),
            s("a/a", &[(";", 1)], "", 480, true),
            s("a/a;", &[(" ;", 1)], "", 460, true),
            s("a/a", &[(";a=a", 1)], "", 283, true),
            s("a/a", &[("; a=a ", 1)], ";", 272, true),
            s("a/a;a=\"", &[("a", 1)], "\"", 120, true),
            s("a/a;a=\"", &[("\\\"", 1)], "\"", 75, true),
            s("a/a", &[(";a=\"\"", 1)], "", 222, true),
            s("a/a", &[(";a=\"\\\\a\"", 1)], "", 173, true),
            s("", &[("a", 1)], "/a", 220, true),
            s("a/a", &[("a", 1)], "!", 580, true),
        ],
        search: &[
            s("a/a;a=\"", &[("a", 79), ("/a;", 1)], "", 747, true),
            s("a/a;a=\"a/a;", &[("a", 120), ("!a", 1)], ".a", 750, true),
            s("a/a;a=\"", &[("a", 120), ("/a;a", 1)], "!", 748, true),
            s("a/a;a=\"", &[("a/a;", 1)], "!", 697, true),
            s("", &[("a/a;a=a; b=\"\\\"\" ", 1)], "", 305, true),
            s("", &[("a/a ; ; a=a, ", 1)], "", 371, true),
            s("a/a;a=\"", &[("a", 1)], "", 620, true),
            s("a/a", &[(";a=a", 1)], "", 283, true),
            s("a/a;", &[(" ", 1)], "", 450, true),
        ],
    },
    Row {
        name: "mime_type_text",
        validate: &[
            s("a/", &[("a", 1)], "", 250, true),
            s("a/a", &[(" ", 1)], ";", 60, true),
            s("a/a", &[(";", 1)], "", 330, true),
            s("a/a;", &[(" ;", 1)], "", 310, true),
            s("a/a", &[(";a=a", 1)], "", 207, true),
            s("a/a", &[("; a=a ", 1)], ";", 197, true),
            s("a/a;a=\"", &[("a", 1)], "\"", 120, true),
            s("a/a;a=\"", &[("\\\"", 1)], "\"", 75, true),
            s("a/a", &[(";a=\"\"", 1)], "", 162, true),
            s("a/a", &[(";a=\"\\\\a\"", 1)], "", 135, true),
            s("", &[("a", 1)], "/a", 130, true),
        ],
        search: &[
            s("a/a;a=\"a/a;", &[("a!a", 1)], ".a", 510, true),
            s("a/a;a=\"a/a;", &[("a", 120), ("!a", 1)], ".a", 510, true),
            s("a/a;a=\"", &[("a", 120), ("/a;a", 1)], "!", 507, true),
            s("a/a;a=\"", &[("a/a;", 1)], "!", 420, true),
            s("", &[("a/a;a=a; b=\"\\\"\" ", 1)], "", 189, true),
            s("", &[("a/a ; ; a=a, ", 1)], "", 216, true),
            s("a/a;a=\"", &[("a", 1)], "", 380, true),
            s("a/a", &[(";a=a", 1)], "", 208, true),
            s("a/a;", &[(" ", 1)], "", 300, true),
        ],
    },
];

fn text(shape: &Shape) -> String {
    let unit: String = shape.unit.iter().map(|&(p, n)| p.repeat(n)).collect();
    let units = (SIZE - shape.prefix.len() - shape.suffix.len()) / unit.len();
    format!("{}{}{}", shape.prefix, unit.repeat(units), shape.suffix)
}

#[test]
fn there_is_a_row_for_each_built_in() {
    let names: Vec<&str> = safex_std::BUILT_INS.iter().map(|b| b.name()).collect();
    let rows: Vec<&str> = ROWS.iter().map(|r| r.name).collect();
    assert_eq!(names, rows);
}

#[test]
fn the_documented_figures() {
    let mut wrong = Vec::new();
    for r in ROWS {
        if r.validate.is_empty() {
            // Bounded length: a longer input costs no more.
            let pattern = whole(r.name);
            for unit in ["a", "0", "a.", "#", "-", "2000-01-01", "255."] {
                let input = unit.repeat(SIZE / unit.len());
                let usage = pattern.checked.is_match_with_usage(&input);
                let steps = usage.unwrap_or_else(|e| panic!("{}: {e}", r.name)).1.steps;
                assert!(steps < 10_000, "{}: {steps} steps on {unit:?}", r.name);
            }
        } else {
            let pattern = whole(r.name);
            for shape in r.validate {
                let input = text(shape);
                let (found, usage) = pattern
                    .checked
                    .is_match_with_usage(&input)
                    .unwrap_or_else(|e| panic!("{}: {e}", r.name));
                let measured = (usage.steps, input.len(), found);
                check(&mut wrong, r.name, "validate", shape, measured);
            }
        }
        let pattern = search(r.name);
        for shape in r.search {
            let input = text(shape);
            let (found, usage) = pattern
                .checked
                .find_all_with_usage(&input)
                .unwrap_or_else(|e| panic!("{}: {e}", r.name));
            let measured = (usage.steps, input.len(), !found.is_empty());
            check(&mut wrong, r.name, "search", shape, measured);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn check(
    wrong: &mut Vec<String>,
    name: &str,
    kind: &str,
    shape: &Shape,
    (steps, bytes, found): (u64, usize, bool),
) {
    let tenths = (steps as f64 * 10.0 / bytes as f64).round() as u64;
    let what = format!(
        "{name} {kind} {:?} {:?} {:?}",
        shape.prefix, shape.unit, shape.suffix
    );
    println!("{what}: {tenths} tenths of a step a byte, found {found}");
    if (tenths, found) != (shape.tenths, shape.found) {
        wrong.push(format!(
            "{what}: stated {} {}, measured {tenths} {found}",
            shape.tenths, shape.found
        ));
    }
}

/// Which budget, if any, stops `find` and `is_match` on this text. Both draw on
/// `max_match_steps`, half of what `find_all` gets.
fn runs_out_of_match_steps(pattern: &support::CompiledPattern, text: &str) -> bool {
    let ran_out = |e: String| {
        assert!(e.contains("MatchSteps"), "{e}");
        true
    };
    let find = pattern
        .find(text)
        .map_or_else(|e| ran_out(format!("{e:?}")), |_| false);
    let is_match = pattern
        .is_match(text)
        .map_or_else(|e| ran_out(format!("{e:?}")), |_| false);
    assert_eq!(find, is_match, "{} bytes", text.len());
    find
}

#[test]
fn the_default_step_budgets() {
    let limits = safex_lang::Options::default().vm;
    assert_eq!(limits.max_match_steps, 100_000_000);
    assert_eq!(limits.max_iteration_steps, 200_000_000);
}

/// `host_name` in a search: the sizes at which each default budget runs out
/// depend on the text, so SAFEX22 says "about 78,000" for `find` and
/// `is_match` and "about 157,000" for `find_all`.
#[test]
fn where_a_host_name_search_runs_out_of_budget() {
    let pattern = search("host_name");
    for unit in ["a", "."] {
        let text = |bytes: usize| unit.repeat(bytes);
        assert!(!runs_out_of_match_steps(&pattern, &text(76_000)), "{unit}");
        assert!(runs_out_of_match_steps(&pattern, &text(80_000)), "{unit}");
        assert!(pattern.find_all(&text(156_000)).is_ok(), "{unit}");
        assert!(pattern.find_all(&text(158_000)).is_err(), "{unit}");
    }
}

/// `date_time` in a search passes the `find` budget inside the 1 MiB input
/// limit, on a long fraction, while `find_all` still completes.
#[test]
fn where_a_date_time_search_runs_out_of_budget() {
    let pattern = search("date_time");
    let text = |bytes: usize| format!("2000-01-01T00:00:00.{}", "0".repeat(bytes - 20));
    assert!(!runs_out_of_match_steps(&pattern, &text(760_000)));
    assert!(runs_out_of_match_steps(&pattern, &text(840_000)));
    assert!(pattern.find_all(&text(1 << 20)).is_ok());
}

/// The `explain` column of SAFEX22 §6: P for each built-in searched anywhere,
/// with the built-in captured. A whole-text pattern's is P + 2.
#[rustfmt::skip]
const EXPLAINED: &[(&str, u64)] = &[
    ("ipv4_address", 122), ("uuid", 139), ("versioned_uuid", 137), ("hex_colour", 98),
    ("email_address", 817), ("email_address_text", 781),
    ("dot_atom_email_address", 844), ("dot_atom_email_address_text", 808),
    ("full_date", 1012), ("full_date_text", 946),
    ("full_time", 164), ("full_time_text", 60),
    ("date_time", 1416), ("date_time_text", 1002),
    ("semantic_version", 272), ("semantic_version_text", 122),
    ("unsigned_integer", 16), ("integer", 18), ("decimal_number", 25), ("json_number", 40),
    ("host_name", 326_136), ("http_url", 326_845), ("http_url_text", 326_641),
    ("mime_type", 212), ("mime_type_text", 146),
];

#[test]
fn the_explain_bound_of_every_built_in() {
    use safex_lang::{explain_with, Modules, Options, Parameters};
    let names: Vec<&str> = safex_std::BUILT_INS.iter().map(|b| b.name()).collect();
    let pinned: Vec<&str> = EXPLAINED.iter().map(|&(name, _)| name).collect();
    assert_eq!(names, pinned);
    let library = safex_std::StdLoader::new();
    let mut wrong = Vec::new();
    for &(name, p) in EXPLAINED {
        let source = support::built_in(name).whole_text_source();
        for (scope, bound) in [("whole text", p + 2), ("anywhere in the text", p)] {
            let report = explain_with(
                &source.replace("whole text", scope),
                &Parameters::new(),
                &Options::default(),
                &Modules::from_loader(&library),
            )
            .unwrap_or_else(|e| panic!("{name} {scope}: {e}"));
            let stated =
                format!("at most {bound} x (N + 1) steps for N characters; iteration at most 3 x");
            if !report.contains(&stated) {
                wrong.push(format!("{name} {scope}: not {bound}: {report}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What `explain` states. The number depends on the scope, and by a few steps
/// on the capture: these are for a pattern that captures the built-in, as
/// `BuiltIn::whole_text_source` does.
#[test]
fn what_explain_bounds() {
    use safex_lang::{explain_with, Modules, Options, Parameters};
    let library = safex_std::StdLoader::new();
    let source = support::built_in("host_name").whole_text_source();
    for (scope, bound) in [
        ("whole text", 326_138_u64),
        ("anywhere in the text", 326_136),
        ("at the start of the text", 326_137),
        ("each line", 326_138),
    ] {
        let report = explain_with(
            &source.replace("whole text", scope),
            &Parameters::new(),
            &Options::default(),
            &Modules::from_loader(&library),
        )
        .unwrap_or_else(|e| panic!("{scope}: {e}"));
        let stated = format!("at most {bound} x (N + 1) steps");
        assert!(report.contains(&stated), "{scope}: {report}");
    }
}
