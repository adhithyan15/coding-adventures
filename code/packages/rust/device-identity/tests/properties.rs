//! DV-P1 to DV-P5 of DIO06, each against the real code and a broken one.

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use device_identity::*;

const SEED: u64 = 0x0D10_0060;

fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: 1_000,
        max_retries: 100,
        max_shrink_steps: 50,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

fn word(rng: &mut SplitMix64, alphabet: &[u8], max: u64) -> String {
    (0..1 + rng.bounded(max))
        .map(|_| char::from(alphabet[rng.bounded(alphabet.len() as u64) as usize]))
        .collect()
}

type Parse = fn(&[u8]) -> Result<DeviceId1284, IdError>;

// ── DV-P1: parsing a formatted id gives it back ─────────────────────────────

fn dv_p1(parse: Parse) -> Verdict {
    check(
        |rng| {
            let make = word(rng, b"ABcd -", 8);
            // At most three digits, so the name is not shaped like a serial.
            let model = format!("{}800", word(rng, b"LPkQw:-x", 10));
            let cmds: Vec<String> = (0..1 + rng.bounded(3))
                .map(|_| word(rng, b"PTCBZ", 4))
                .collect();
            (make, model, cmds)
        },
        move |(make, model, cmds)| {
            let text = format!("MFG:{make};MDL:{model};CMD:{};", cmds.join(","));
            parse(text.as_bytes()).is_ok_and(|id| {
                id.manufacturer.as_deref() == Some(make.trim())
                    && id.model.as_deref() == Some(model.trim())
                    && id.command_sets == *cmds
                    && !id.truncated
            })
        },
    )
}

#[test]
fn dv_p1_format_then_parse() {
    assert_eq!(dv_p1(parse_device_id), Verdict::Pass);
    // Mutant: splits a value on the second ':' too.
    let mutant: Parse = |text| {
        let mut id = parse_device_id(text)?;
        id.model = id
            .model
            .map(|m| m.split(':').next().unwrap_or("").to_string());
        Ok(id)
    };
    assert_ne!(dv_p1(mutant), Verdict::Pass);
}

// ── DV-P2: any input returns, and what it keeps is bounded ──────────────────

fn kept(id: &DeviceId1284) -> usize {
    id.fields
        .iter()
        .map(|(k, v)| k.len() + v.len())
        .sum::<usize>()
        + id.command_sets.len()
}

fn dv_p2(parse: Parse) -> Verdict {
    check(
        |rng| {
            // Up to about 6 KiB, mostly separators and letters.
            let n = rng.bounded(1500);
            (0..n)
                .map(|_| word(rng, b"A:;,\x00\x07 ", 4))
                .collect::<String>()
                .into_bytes()
        },
        move |bytes| match parse(bytes) {
            // Each replaced control byte costs three bytes of U+FFFD.
            Ok(id) => kept(&id) <= 4 * 1024 && id.fields.len() <= 32,
            Err(_) => true,
        },
    )
}

#[test]
fn dv_p2_bounded_for_any_input() {
    assert_eq!(dv_p2(parse_device_id), Verdict::Pass);
    // Mutant: keeps every part of the input.
    let mutant: Parse = |text| {
        let mut id = parse_device_id(b"")?;
        id.fields = text
            .split(|&b| b == b';')
            .map(|p| (String::from_utf8_lossy(p).into_owned(), String::new()))
            .collect();
        Ok(id)
    };
    assert_ne!(dv_p2(mutant), Verdict::Pass);
}

// ── DV-P3: nothing a device wrote is ever formatted ─────────────────────────

fn dv_p3(render: fn(&[u8]) -> String) -> Verdict {
    check(
        |rng| {
            // Any key at all, known or not.
            let key = [
                "SN",
                "S/N",
                "SERIALNUMBER",
                "S#",
                "ID",
                "DES",
                "MFG",
                "MDL",
                "ZZ",
            ][rng.bounded(9) as usize];
            (key, word(rng, b"0123456789", 6))
        },
        move |(key, digits)| {
            let serial = format!("zq{digits}");
            let text = format!("MFG:B;{key}:{serial};MDL:x {serial};");
            !render(text.as_bytes()).contains(&serial)
        },
    )
}

fn shown(text: &[u8]) -> String {
    let id = parse_device_id(text).unwrap();
    let mut identity = DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut(&String::from_utf8_lossy(text)),
    });
    identity.apply_device_id(&id);
    format!(
        "{id:?} {identity:?} {:?} {:?} {:?}",
        identity.serial, identity.model, identity.address
    )
}

#[test]
fn dv_p3_no_device_text_is_formatted() {
    assert_eq!(dv_p3(shown), Verdict::Pass);
    // Mutant: derives `Debug`, which prints the fields.
    assert_ne!(
        dv_p3(
            |text| format!("{:?}", parse_device_id(text).unwrap().fields)
                + &String::from_utf8_lossy(text)
        ),
        Verdict::Pass
    );
}

// ── DV-P5: typed text does not hold the serial, however it is keyed or cut ──

type Apply = fn(&[u8], bool) -> String;

fn dv_p5(typed: Apply) -> Verdict {
    check(
        |rng| {
            // Not a serial key: the rule must not depend on the key's name.
            let key = ["SN", "S#", "UID", "ID", "ZZ", "N/S"][rng.bounded(6) as usize];
            let serial = format!("QZ{}", word(rng, b"ABCDEFGH234", 8));
            let serial = format!("{serial}JK");
            // How much of the copy survives the cut: at least 4 characters.
            let kept = 4 + rng.bounded(serial.len() as u64 - 3) as usize;
            (key, serial, kept, rng.bounded(2) == 1)
        },
        move |(key, serial, kept, cut)| {
            let copy = &serial[..*kept];
            let mut text = format!("{key}:{serial};MDL:Box {copy}");
            // Uncut, an unknown key only catches a whole copy.
            if !*cut {
                text = format!("{key}:{serial};MDL:Box {serial};CMD:{serial};");
            }
            !typed(text.as_bytes(), *cut).contains(copy)
        },
    )
}

fn typed(text: &[u8], cut: bool) -> String {
    let parse = if cut {
        parse_truncated_device_id
    } else {
        parse_device_id
    };
    let id = parse(text).unwrap();
    let mut identity = DeviceIdentity::new(DeviceAddress::Ble {
        id: BoundedText::cut("b"),
    });
    identity.apply_device_id(&id);
    let mut out: Vec<&str> = identity
        .model
        .iter()
        .chain(&identity.command_sets)
        .map(BoundedText::as_str)
        .collect();
    out.extend(id.model.as_deref());
    out.join("|")
}

#[test]
fn dv_p5_typed_text_holds_no_serial() {
    assert_eq!(dv_p5(typed), Verdict::Pass);
    // Mutant: takes the model as the device sent it.
    let mutant: Apply = |text, _| String::from_utf8_lossy(text).into_owned();
    assert_ne!(dv_p5(mutant), Verdict::Pass);
}

// ── DV-P4: BoundedText holds no control character and at most 128 bytes ─────

fn dv_p4(cut: fn(&str) -> String) -> Verdict {
    check(
        |rng| {
            let n = rng.bounded(200);
            (0..n)
                .map(|_| ['a', 'é', '€', '\n', '\u{1b}', '\u{85}'][rng.bounded(6) as usize])
                .collect::<String>()
        },
        move |text| {
            let out = cut(text);
            let strict = BoundedText::new(text);
            out.len() <= MAX_TEXT_BYTES
                && !out.chars().any(char::is_control)
                && strict.is_ok() == (text.len() <= 128 && !text.chars().any(char::is_control))
        },
    )
}

#[test]
fn dv_p4_bounded_text() {
    assert_eq!(
        dv_p4(|t| BoundedText::cut(t).as_str().to_string()),
        Verdict::Pass
    );
    // Mutant: counts characters instead of bytes.
    assert_ne!(
        dv_p4(|t| t.chars().filter(|c| !c.is_control()).take(128).collect()),
        Verdict::Pass
    );
}
