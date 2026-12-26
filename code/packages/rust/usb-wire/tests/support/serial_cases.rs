//! Hostile device ids around a synthetic serial number, shared by the
//! `serial.rs` tests of `usb-wire`, `device-identity` and `printer-probe`.
//! Every case is chosen by a byte string, so the same generator serves the
//! property tests (random bytes) and the fuzzer (mutated bytes).

/// Takes choices from the case's bytes; zero once they run out.
pub struct Choices<'a>(pub &'a [u8]);

impl Choices<'_> {
    pub fn pick(&mut self, n: usize) -> usize {
        let Some((&first, rest)) = self.0.split_first() else {
            return 0;
        };
        self.0 = rest;
        usize::from(first) % n
    }

    fn one<'t>(&mut self, of: &[&'t str]) -> &'t str {
        of[self.pick(of.len())]
    }
}

pub struct Case {
    /// The serial, canonical: upper case letters and digits.
    pub serial: String,
    /// The serial as it might appear elsewhere: recased, with separators.
    pub copy: String,
    /// `KEY:VALUE;` text holding the serial under a serial key, encoded.
    pub id: Vec<u8>,
    /// The id was cut short, somewhere after the serial's value began.
    #[allow(dead_code)] // not every includer can be told of a cut
    pub truncated: bool,
}

fn respell(c: &mut Choices, serial: &str) -> String {
    let mut out = String::new();
    for ch in serial.chars() {
        out.push(if c.pick(2) == 1 {
            ch.to_ascii_lowercase()
        } else {
            ch
        });
        if c.pick(6) == 5 {
            out.push_str(c.one(&["-", " ", "_", ".", "\0"]));
        }
    }
    out
}

fn encode(text: &str, how: usize) -> Vec<u8> {
    match how {
        1 => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        2 => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        _ => text.as_bytes().to_vec(),
    }
}

pub fn case(bytes: &[u8], may_truncate: bool) -> Case {
    const DIGITS: &[u8] = b"ABCDEFGH0123456789";
    const PAD: [&str; 6] = ["", "\0", "\0\0", " ", "\u{1}", "\u{feff}"];
    let mut c = Choices(bytes);
    let mut serial = String::from("ZQ");
    for _ in 0..4 + c.pick(6) {
        serial.push(char::from(DIGITS[c.pick(DIGITS.len())]));
    }
    let copy = respell(&mut c, &serial);
    let key = c.one(&[
        "SN",
        "ser",
        "SERN",
        "S/N",
        "Serial",
        "SERIALNUMBER",
        "Serial Number",
        "SERNUM",
        "serial_no",
        "s\0n",
    ]);
    let head = format!("{}{key}{}:{}", c.one(&PAD), c.one(&PAD), c.one(&PAD));
    let pair = format!("{head}{}{};", respell(&mut c, &serial), c.one(&PAD));

    let mut parts: Vec<String> = Vec::new();
    for _ in 0..c.pick(5) {
        let other = respell(&mut c, &serial);
        parts.push(match c.pick(8) {
            0 => format!("MFG:{other};"),
            1 => format!("MDL:Box {other};"),
            2 => format!("CMD:{other},x;"),
            3 => format!("{other}:v;"),
            4 => format!("CID:a{other}b;"),
            5 => "junk;".into(),
            6 => ";\0;".into(),
            _ => "MFG:Acme;".into(),
        });
    }
    let at = c.pick(parts.len() + 1);
    let before = parts[..at].concat();
    let text = format!("{before}{pair}{}", parts[at..].concat());

    let how = c.pick(3);
    let mut id = encode(&text, how);
    let truncated = may_truncate && c.pick(2) == 1;
    if truncated {
        // Keep the key, the colon and at least two characters of the value.
        let keep = encode(&format!("{before}{head}ZQ"), how).len();
        let keep = keep.min(id.len());
        id.truncate(keep + c.pick(id.len() - keep + 1));
    }
    Case {
        serial,
        copy,
        id,
        truncated,
    }
}

/// Is the serial in this output, as text or as a list of bytes?
pub fn leaks(output: &str, serial: &str) -> bool {
    // Escapes such as `\0` or `\u{feff}` would otherwise hide a leak.
    let mut plain = String::new();
    let mut chars = output.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            plain.push(ch);
        } else if chars.next() == Some('u') {
            for skipped in chars.by_ref() {
                if skipped == '}' {
                    break;
                }
            }
        }
    }
    let canonical: String = plain
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let digits = |bytes: &[u8]| {
        bytes
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    canonical.contains(serial)
        || output.contains(&digits(serial.as_bytes()))
        || output.contains(&digits(&serial.to_ascii_lowercase().into_bytes()))
}
