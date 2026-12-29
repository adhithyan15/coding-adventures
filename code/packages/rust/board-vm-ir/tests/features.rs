//! Tests of the feature registry and its codec (BVM22 properties P5 and P7).
//!
//! **P7**: the registry is append-only and every call id has exactly one bit.
//! **P5**: for every word count `n` in `0..=255` and every set, decoding what
//! was encoded gives the set back; a payload too short or too long for `n` is
//! refused; bits the host does not know never make a call admissible and
//! never cause a refusal; a shorter set's missing bits are absent.
//!
//! The registry is checked against two things it was not generated from: a
//! checked-in snapshot and the tables in the specification itself. Both
//! parsers below fail closed: a row they cannot read is a failure, never a
//! row skipped.

use board_vm_ir::features::{
    call_feature, CallFeature, Feature, FeatureRule, FeatureSet, FeatureSetError, PortFacts,
    CALL_FEATURES, ENCODED_FEATURE_SET_LEN,
};
use board_vm_ir::CapabilitySet;
use std::collections::{BTreeMap, BTreeSet, HashSet};

const SPEC: &str = include_str!("../../../../specs/BVM22-static-capability-tables.md");
const IR_SOURCE: &str = include_str!("../src/lib.rs");
const SNAPSHOT: &str = include_str!("feature_registry.snapshot");
const README: &str = include_str!("../README.md");
const RULES: &str = include_str!("feature_rules.snapshot");

/// Every bit a registered feature occupies.
fn known_mask() -> u64 {
    Feature::ALL
        .iter()
        .fold(0, |mask, &feature| mask | 1 << feature as u8)
}

/// xorshift64: seeded, so a failure names a case that can be replayed.
fn next_random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

// --- reading the sources of truth -----------------------------------------

/// The cells of every data row of the first table after `heading`.
fn spec_table(heading: &str) -> Vec<Vec<&'static str>> {
    let mut lines = SPEC.lines().skip_while(|line| *line != heading);
    assert_eq!(lines.next(), Some(heading), "the spec lost {heading:?}");
    let rows: Vec<Vec<&str>> = lines
        .skip_while(|line| !line.starts_with('|'))
        .take_while(|line| line.starts_with('|'))
        // The header row and the `| --- |` row under it.
        .skip(2)
        .map(|line| line.trim_matches('|').split('|').map(str::trim).collect())
        .collect();
    assert!(!rows.is_empty(), "no table under {heading:?}");
    rows
}

/// Every `CAP_*` call id constant in the IR, read from its source so that a
/// new constant is seen without anyone listing it here.
fn call_constants() -> BTreeMap<&'static str, u16> {
    let mut constants = BTreeMap::new();
    for (start, _) in IR_SOURCE.match_indices("const CAP_") {
        let statement = IR_SOURCE[start + "const ".len()..]
            .split(';')
            .next()
            .unwrap();
        let (name, rest) = statement.split_once(':').expect(statement);
        let (kind, value) = rest.split_once('=').expect(statement);
        match (kind.trim(), value.trim()) {
            ("u16", value) => {
                let digits = value.strip_prefix("0x").expect(statement);
                let id = u16::from_str_radix(digits, 16).expect(statement);
                assert_eq!(constants.insert(name, id), None, "{name} twice");
            }
            // The private one-byte aliases that `stack_effect` matches on.
            ("u8", value) => assert!(
                value.starts_with("CAP_") && value.ends_with(" as u8"),
                "unrecognised call constant: {statement}"
            ),
            _ => panic!("unrecognised call constant: {statement}"),
        }
    }
    assert!(constants.len() >= 54, "the constant reader lost constants");
    constants
}

fn parse_hex(token: &str) -> u16 {
    let digits = token
        .strip_prefix("`0x")
        .and_then(|rest| rest.strip_suffix('`'))
        .expect(token);
    u16::from_str_radix(digits, 16).expect(token)
}

/// The spec's call table as `(constant name, id, bit)`. A row lists ids such
/// as `` `0x01`–`0x04`, `0x10` `` and, in the same order, call names such as
/// `` `network.tcp_open`, `_write` `` where `_write` means
/// `network.tcp_write`.
fn spec_calls() -> Vec<(String, u16, u8)> {
    let mut calls = Vec::new();
    for row in spec_table("### Which bit each call needs") {
        let [ids, names, bit] = row[..] else {
            panic!("malformed call row: {row:?}");
        };
        let bit: u8 = bit.parse().expect("bit column");
        let ids: Vec<u16> = ids
            .split(", ")
            .flat_map(|item| match item.split_once('–') {
                Some((low, high)) => parse_hex(low)..=parse_hex(high),
                None => parse_hex(item)..=parse_hex(item),
            })
            .collect();
        let names: Vec<&str> = names
            .split(", ")
            .map(|name| name.trim_matches('`'))
            .collect();
        assert_eq!(ids.len(), names.len(), "ids and names differ: {row:?}");
        let prefix = names[0].rsplit_once('_').map_or(names[0], |split| split.0);
        for (&id, &name) in ids.iter().zip(&names) {
            let full = if name.starts_with('_') {
                format!("{prefix}{name}")
            } else {
                name.to_string()
            };
            let constant = format!("CAP_{}", full.to_uppercase().replace('.', "_"));
            calls.push((constant, id, bit));
        }
    }
    calls
}

// --- P7: the registry ------------------------------------------------------

#[test]
fn registry_matches_the_checked_in_snapshot() {
    let snapshot: Vec<(u8, &str)> = SNAPSHOT
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let (bit, name) = line.split_once(' ').expect(line);
            (bit.parse().expect(line), name)
        })
        .collect();
    let registry: Vec<(u8, &str)> = Feature::ALL
        .iter()
        .map(|&feature| (feature as u8, feature.name()))
        .collect();
    assert_eq!(
        registry, snapshot,
        "the registry is append-only: never change a pair; add new ones to both"
    );
}

#[test]
fn registry_bits_are_dense_and_names_are_unique() {
    let mut names = std::collections::BTreeSet::new();
    for (index, &feature) in Feature::ALL.iter().enumerate() {
        // A retired feature keeps its row, so there are never holes.
        assert_eq!(feature as usize, index);
        assert!(names.insert(feature.name()), "{} twice", feature.name());
    }
}

#[test]
fn registry_matches_the_specification_table() {
    let mut rows = spec_table("### One table");
    let free = rows.pop().unwrap();
    assert_eq!(free[0], format!("{}–63", Feature::ALL.len()));
    assert_eq!(free[2], "free");

    assert_eq!(rows.len(), Feature::ALL.len());
    for (row, &feature) in rows.iter().zip(Feature::ALL) {
        assert_eq!(row[0], (feature as u8).to_string(), "{row:?}");
        assert_eq!(row[1], format!("`{}`", feature.name()), "{row:?}");
    }
}

/// The README's table is one more copy of the registry, so it is held to it.
#[test]
fn registry_matches_the_readme_table() {
    let rows: Vec<&str> = README
        .lines()
        .skip_while(|line| *line != "| Bit | Feature |")
        .skip(2)
        .take_while(|line| line.starts_with('|'))
        .collect();
    let expected: Vec<String> = Feature::ALL
        .iter()
        .map(|&feature| format!("| {} | `{}` |", feature as u8, feature.name()))
        .collect();
    assert_eq!(rows, expected);
}

#[test]
fn every_call_constant_is_in_exactly_one_specification_row() {
    let constants = call_constants();
    let mut listed = BTreeMap::new();
    for (name, id, bit) in spec_calls() {
        assert_eq!(constants.get(name.as_str()), Some(&id), "{name}");
        assert_eq!(listed.insert(id, bit), None, "{name} listed twice");
    }
    assert_eq!(listed.len(), constants.len(), "a constant has no row");
}

#[test]
fn every_id_has_the_specification_bit_or_none() {
    let listed: BTreeMap<u16, u8> = spec_calls()
        .into_iter()
        .map(|(_, id, bit)| (id, bit))
        .collect();
    let constants = call_constants();
    assert_eq!(listed.len(), constants.len());
    for id in 0..=u16::MAX {
        assert_eq!(
            call_feature(id).map(|feature| feature as u8),
            listed.get(&id).copied(),
            "call id {id:#x}"
        );
    }
}

#[test]
fn only_protocol_port_and_reserved_features_have_no_call() {
    let without: Vec<Feature> = Feature::ALL
        .iter()
        .copied()
        .filter(|&feature| !(0..=u16::MAX).any(|id| call_feature(id) == Some(feature)))
        .collect();
    assert_eq!(
        without,
        [
            Feature::LiveVm,
            Feature::StoredPrograms,
            Feature::Pipelining,
            Feature::PinInterrupts,
            Feature::BackgroundRuns,
            Feature::HeldResources,
            Feature::LinkLossRelease
        ]
    );
}

// --- the set and the calls it admits ---------------------------------------

#[test]
fn a_set_contains_exactly_its_bits() {
    for &feature in Feature::ALL {
        let only = FeatureSet::from_bits(1 << feature as u8);
        for &other in Feature::ALL {
            assert_eq!(only.contains(other), other == feature);
        }
        for id in 0..=u16::MAX {
            assert_eq!(only.supports_call(id), call_feature(id) == Some(feature));
        }
    }
}

/// The set that today's validator uses, built from a feature set. Written as a
/// full struct literal so a new field cannot be forgotten.
fn old_capability_set(set: FeatureSet) -> CapabilitySet {
    CapabilitySet {
        gpio_digital: set.contains(Feature::Gpio),
        time: set.contains(Feature::Time),
        pwm: set.contains(Feature::Pwm),
        adc: set.contains(Feature::Adc),
        dac: set.contains(Feature::Dac),
        i2c: set.contains(Feature::I2c),
        spi: set.contains(Feature::Spi),
        uart: set.contains(Feature::Uart),
        led_matrix: set.contains(Feature::LedMatrix),
        can: set.contains(Feature::Can),
        rtc: set.contains(Feature::Rtc),
        watchdog: set.contains(Feature::Watchdog),
        storage: set.contains(Feature::Storage),
        network_tcp: set.contains(Feature::Tcp),
        network_udp: set.contains(Feature::Udp),
        network_wifi: set.contains(Feature::Wifi),
        network_dns: set.contains(Feature::Dns),
    }
}

/// Step 3 replaces `CapabilitySet` with `FeatureSet` (and deletes this test).
/// Until then, the two must answer alike for every set that keeps the rule
/// "`dns` requires `udp`".
#[test]
fn new_map_agrees_with_the_capability_set_it_replaces() {
    let mut state = 0x22_u64;
    let single_bits = (0..64).map(|bit| 1_u64 << bit);
    let random: Vec<u64> = (0..200).map(|_| next_random(&mut state)).collect();
    for mut bits in single_bits.chain([0, u64::MAX]).chain(random) {
        if FeatureSet::from_bits(bits).contains(Feature::Dns) {
            bits |= 1 << Feature::Udp as u8;
        }
        let set = FeatureSet::from_bits(bits);
        let old = old_capability_set(set);
        for id in 0..=u16::MAX {
            assert_eq!(
                set.supports_call(id),
                old.supports(id),
                "set {bits:#x}, call {id:#x}"
            );
        }
    }
}

/// The one intended difference from today's mapping.
#[test]
fn dns_exchange_needs_only_the_dns_bit() {
    let set = FeatureSet::from_bits(1 << Feature::Dns as u8);
    for id in [
        board_vm_ir::CAP_NETWORK_DNS_EXCHANGE_UDP,
        board_vm_ir::CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY,
        board_vm_ir::CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK,
    ] {
        assert!(set.supports_call(id));
        assert!(!old_capability_set(set).supports(id));
    }
}

// --- the exported call table ------------------------------------------------

#[test]
fn the_exported_call_table_is_the_specification_table() {
    let listed: BTreeMap<u16, u8> = spec_calls()
        .into_iter()
        .map(|(_, id, bit)| (id, bit))
        .collect();
    let mut exported = BTreeMap::new();
    let constants = call_constants();
    for &CallFeature { id, name, feature } in CALL_FEATURES {
        assert_eq!(exported.insert(id, feature as u8), None, "{id:#x} twice");
        assert_eq!(call_feature(id), Some(feature));
        // The name is the constant's own, as it stands in the source.
        assert_eq!(constants.get(name), Some(&id), "{name}");
    }
    assert_eq!(exported, listed);
}

#[test]
fn the_difference_is_what_the_other_set_lacks() {
    let mut state = 23_u64;
    for _ in 0..1_000 {
        let (a, b) = (next_random(&mut state), next_random(&mut state));
        let missing = FeatureSet::from_bits(a).difference(FeatureSet::from_bits(b));
        for bit in 0..64 {
            let expected = a >> bit & 1 == 1 && b >> bit & 1 == 0;
            assert_eq!(missing.bits() >> bit & 1 == 1, expected, "bit {bit}");
        }
    }
    const NEEDED: FeatureSet = FeatureSet::EMPTY.with(Feature::Gpio).with(Feature::I2c);
    const BOARD: FeatureSet = FeatureSet::EMPTY.with(Feature::Gpio).with(Feature::Time);
    const MISSING: FeatureSet = NEEDED.difference(BOARD);
    assert!(MISSING.features().eq([Feature::I2c]));
    assert_eq!(NEEDED.difference(NEEDED), FeatureSet::EMPTY);
}

// --- looking features up, building and listing sets -------------------------

#[test]
fn a_feature_is_found_by_its_bit_and_only_by_it() {
    for bit in 0..=u8::MAX {
        let expected = Feature::ALL.get(bit as usize).copied();
        assert_eq!(Feature::from_bit(bit), expected, "bit {bit}");
    }
}

#[test]
fn a_feature_is_found_by_its_exact_name() {
    for &feature in Feature::ALL {
        assert_eq!(Feature::from_name(feature.name()), Some(feature));
    }
    for name in ["", "PWM", "pwm ", " pwm", "pw", "pwmx", "Pwm", "gpio\0"] {
        assert_eq!(Feature::from_name(name), None, "{name:?}");
    }
}

#[test]
fn a_mask_is_the_one_bit_of_its_feature() {
    for &feature in Feature::ALL {
        assert_eq!(feature.mask(), 1_u64 << feature as u8);
    }
}

#[test]
fn with_adds_one_feature_and_keeps_the_rest() {
    const BUILT: FeatureSet = FeatureSet::EMPTY
        .with(Feature::LiveVm)
        .with(Feature::Gpio)
        .with(Feature::Time);
    assert_eq!(BUILT.bits(), 0x19);
    assert_eq!(FeatureSet::EMPTY.bits(), 0);
    assert_eq!(FeatureSet::default(), FeatureSet::EMPTY);

    let mut state = 17_u64;
    for _ in 0..200 {
        let bits = next_random(&mut state);
        for &feature in Feature::ALL {
            let added = FeatureSet::from_bits(bits).with(feature);
            assert_eq!(added.bits(), bits | 1 << feature as u8);
            assert_eq!(added.with(feature), added);
        }
    }
}

#[test]
fn a_set_lists_its_registered_features_in_bit_order() {
    let mut state = 19_u64;
    let random: Vec<u64> = (0..500).map(|_| next_random(&mut state)).collect();
    for bits in [0, u64::MAX, !known_mask()].into_iter().chain(random) {
        let listed: Vec<u8> = FeatureSet::from_bits(bits)
            .features()
            .map(|feature| feature as u8)
            .collect();
        let expected: Vec<u8> = (0..Feature::ALL.len() as u8)
            .filter(|bit| bits >> bit & 1 == 1)
            .collect();
        assert_eq!(listed, expected, "set {bits:#x}");
    }
}

#[test]
fn features_order_by_bit_and_hash_apart() {
    let sorted: BTreeSet<Feature> = Feature::ALL.iter().rev().copied().collect();
    assert!(sorted.iter().eq(Feature::ALL));
    let hashed: HashSet<Feature> = Feature::ALL.iter().copied().collect();
    assert_eq!(hashed.len(), Feature::ALL.len());
}

// --- the rules among bits ---------------------------------------------------

/// Everything the registry section says between its table and the call table,
/// one string per paragraph or bullet, with line wrapping removed. That is
/// where the rules among bits live. Missing either end is a failure.
fn rules_section(spec: &str) -> Vec<String> {
    let end = "### Which bit each call needs";
    let mut lines = spec
        .lines()
        .skip_while(|line| *line != "### One table")
        .skip_while(|line| !line.starts_with('|'))
        .skip_while(|line| line.starts_with('|'));
    let mut blocks: Vec<String> = Vec::new();
    let mut open = false;
    loop {
        let line = lines.next().expect("the spec lost the end of the section");
        if line == end {
            break;
        }
        if line.trim().is_empty() {
            open = false;
        } else if open && !line.starts_with("- ") {
            let block = blocks.last_mut().expect("a block is open");
            block.push(' ');
            block.push_str(line.trim());
        } else {
            blocks.push(line.trim().to_string());
            open = true;
        }
    }
    assert!(!blocks.is_empty(), "the rules section is empty");
    blocks
}

fn recognised_rules_section() -> Vec<&'static str> {
    RULES
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect()
}

/// A rule can be added as a bullet, a paragraph or one more sentence, so the
/// whole section is held to a snapshot. If this fails, read what changed: a
/// new or changed rule belongs in `FeatureSet::first_broken_rule` first, then
/// in `tests/feature_rules.snapshot`.
#[test]
fn the_specification_has_no_rule_this_crate_does_not_know() {
    assert_eq!(rules_section(SPEC), recognised_rules_section());
}

/// The negative control for the reader above: it must not stop early.
#[test]
fn a_rule_added_anywhere_in_the_section_is_seen() {
    let end = "### Which bit each call needs";
    for addition in [
        // After a blank line, at the very end of the section.
        "\n- `tcp` requires `wifi`.\n\n",
        // A new paragraph that is not a bullet.
        "A `can` bit requires `time`.\n\n",
        // One more sentence on the last block.
        "It also requires `time`.\n\n",
    ] {
        let changed = SPEC.replacen(end, &format!("{addition}{end}"), 1);
        assert_ne!(changed, SPEC);
        assert_ne!(
            rules_section(&changed),
            recognised_rules_section(),
            "{addition:?}"
        );
    }
}

const RESERVED: [Feature; 3] = [
    Feature::PinInterrupts,
    Feature::HeldResources,
    Feature::LinkLossRelease,
];

/// The reserved set, checked against the registry table's own words.
#[test]
fn reserved_features_are_the_ones_the_specification_reserves() {
    let mut rows = spec_table("### One table");
    rows.pop();
    let marked: Vec<&str> = rows
        .iter()
        .filter(|row| row[2].contains("**Reserved**") || row[2].contains("no board can set it"))
        .map(|row| row[1].trim_matches('`'))
        .collect();
    let reserved: Vec<&str> = FeatureSet::RESERVED.features().map(Feature::name).collect();
    assert_eq!(reserved, marked);
    assert_eq!(
        FeatureSet::RESERVED.features().collect::<Vec<_>>(),
        RESERVED
    );
}

/// Every combination of the nine bits a rule names and the three port facts,
/// with every other registered bit clear and then set. The
/// expected answer is a separate list of the rules, written as BVM22 states
/// them.
#[test]
fn the_first_broken_rule_for_every_combination() {
    let named = [
        Feature::LiveVm,
        Feature::StoredPrograms,
        Feature::Dns,
        Feature::Udp,
        Feature::Watchdog,
        Feature::BackgroundRuns,
        Feature::PinInterrupts,
        Feature::HeldResources,
        Feature::LinkLossRelease,
    ];
    let others =
        FeatureSet::REGISTERED.bits() & !named.iter().fold(0, |bits, f| bits | 1_u64 << *f as u8);
    for combination in 0..1_u32 << (named.len() + 3) {
        let has = |index: usize| combination >> index & 1 == 1;
        let mut set = FeatureSet::EMPTY;
        for (index, &feature) in named.iter().enumerate() {
            if has(index) {
                set = set.with(feature);
            }
        }
        let port = PortFacts {
            watchdog_latch: has(9),
            boot_autorun: has(10),
            image_watchdog_shares_program_timer: has(11),
        };
        let on = |feature| set.contains(feature);
        let stored = on(Feature::StoredPrograms);
        let watchdog = on(Feature::Watchdog);
        let mut broken = vec![
            (
                stored && !on(Feature::LiveVm),
                FeatureRule::StoredProgramsRequiresLiveVm,
            ),
            (
                on(Feature::Dns) && !on(Feature::Udp),
                FeatureRule::DnsRequiresUdp,
            ),
            (
                watchdog && stored && !port.watchdog_latch,
                FeatureRule::WatchdogWithStoredProgramsRequiresLatch,
            ),
            (
                stored && port.boot_autorun && !on(Feature::BackgroundRuns),
                FeatureRule::BootAutorunRequiresBackgroundRuns,
            ),
            (
                watchdog && port.image_watchdog_shares_program_timer,
                FeatureRule::WatchdogSharesImageTimer,
            ),
        ];
        broken.extend(RESERVED.map(|f| (on(f), FeatureRule::ReservedFeature(f))));
        let expected = broken
            .into_iter()
            .find_map(|(is_broken, rule)| is_broken.then_some(rule));
        for set in [set, FeatureSet::from_bits(set.bits() | others)] {
            assert_eq!(set.first_broken_rule(port), expected, "{combination:#014b}");
        }
    }
}

/// Every bit with no registry row is refused, alone and beside registered
/// ones, and the lowest is the one named. A broken rule about registered bits
/// is still reported first.
#[test]
fn an_unregistered_bit_is_refused() {
    let port = PortFacts {
        watchdog_latch: false,
        boot_autorun: false,
        image_watchdog_shares_program_timer: false,
    };
    let registered: Vec<u8> = Feature::ALL.iter().map(|&f| f as u8).collect();
    let mut refused = 0;
    for bit in 0..64_u8 {
        if registered.contains(&bit) {
            continue;
        }
        refused += 1;
        for base in [0, FeatureSet::EMPTY.with(Feature::Gpio).bits()] {
            let set = FeatureSet::from_bits(base | 1 << bit);
            assert_eq!(
                set.first_broken_rule(port),
                Some(FeatureRule::UnregisteredBit(bit)),
                "bit {bit}"
            );
        }
    }
    assert_eq!(refused, 40, "bits 24 to 63");
    assert_eq!(
        FeatureSet::from_bits(1 << 30 | 1 << 40).first_broken_rule(port),
        Some(FeatureRule::UnregisteredBit(30))
    );
    assert_eq!(
        FeatureSet::from_bits(1 << 19 | 1 << 40).first_broken_rule(port),
        Some(FeatureRule::DnsRequiresUdp)
    );
    assert_eq!(
        FeatureSet::from_bits(1 << 20 | 1 << 40).first_broken_rule(port),
        Some(FeatureRule::ReservedFeature(Feature::PinInterrupts))
    );
}

// --- errors in words --------------------------------------------------------

#[test]
fn errors_and_rules_say_what_is_wrong() {
    let cases = [
        (
            FeatureSetError::MissingWordCount,
            "feature set: the word count byte is missing",
        ),
        (
            FeatureSetError::Truncated {
                needed: 8,
                available: 3,
            },
            "feature set: the word count asks for 8 bytes and 3 follow",
        ),
        (
            FeatureSetError::TrailingBytes { extra: 2 },
            "feature set: 2 bytes left over",
        ),
    ];
    for (error, words) in cases {
        // `core::error::Error` is what lets `?` box it.
        let boxed: Box<dyn core::error::Error> = Box::new(error);
        assert_eq!(boxed.to_string(), words);
    }
    for (rule, words) in [
        (
            FeatureRule::StoredProgramsRequiresLiveVm,
            "stored_programs requires live_vm",
        ),
        (FeatureRule::DnsRequiresUdp, "dns requires udp"),
        (
            FeatureRule::WatchdogWithStoredProgramsRequiresLatch,
            "watchdog with stored_programs requires the port's watchdog latch",
        ),
        (
            FeatureRule::BootAutorunRequiresBackgroundRuns,
            "stored_programs with boot autorun requires background_runs",
        ),
        (
            FeatureRule::WatchdogSharesImageTimer,
            "watchdog needs a timer the image's own watchdog does not use",
        ),
        (
            FeatureRule::ReservedFeature(Feature::PinInterrupts),
            "pin_interrupts is reserved",
        ),
        (
            FeatureRule::ReservedFeature(Feature::HeldResources),
            "held_resources is reserved",
        ),
        (
            FeatureRule::ReservedFeature(Feature::LinkLossRelease),
            "link_loss_release is reserved",
        ),
        (
            FeatureRule::ReservedFeature(Feature::Gpio),
            "a reserved feature is set",
        ),
        (
            FeatureRule::UnregisteredBit(24),
            "an unregistered feature bit is set",
        ),
    ] {
        assert_eq!(rule.to_string(), words);
        assert_eq!(rule.message(), words);
    }
}

// --- P5: the codec ---------------------------------------------------------

/// A payload of `words` words whose first word is `first`; the later words,
/// which this host does not use, are random.
fn payload(words: u8, first: u64, state: &mut u64) -> Vec<u8> {
    let mut bytes = vec![words];
    for index in 0..words {
        let word = if index == 0 {
            first
        } else {
            next_random(state)
        };
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes
}

#[test]
fn the_specification_example_encodes_as_written() {
    let set = FeatureSet::from_bits(1 << 0 | 1 << 3 | 1 << 4);
    let bytes = [0x01, 0x19, 0, 0, 0, 0, 0, 0, 0];
    assert!(SPEC.contains("`01 19 00 00 00 00 00 00 00`"));
    assert_eq!(set.encode(), bytes);
    assert_eq!(FeatureSet::decode(&bytes), Ok(set));
    assert_eq!(set.bits(), 0x19);
}

#[test]
fn bit_k_is_bit_k_mod_8_of_byte_k_div_8() {
    for bit in 0..64 {
        let set = FeatureSet::from_bits(1 << bit);
        let mut expected = [0; ENCODED_FEATURE_SET_LEN];
        expected[0] = 1;
        expected[1 + bit / 8] = 1 << (bit % 8);
        assert_eq!(set.encode(), expected, "bit {bit}");
        assert_eq!(FeatureSet::decode(&expected), Ok(set), "bit {bit}");
    }
}

#[test]
fn decode_returns_what_encode_wrote() {
    let mut state = 5_u64;
    let random = (0..10_000).map(|_| next_random(&mut state));
    for bits in [0, u64::MAX].into_iter().chain(random) {
        let set = FeatureSet::from_bits(bits);
        assert_eq!(FeatureSet::decode(&set.encode()), Ok(set));
    }
}

#[test]
fn every_word_count_is_read_and_every_wrong_length_refused() {
    let mut state = 7_u64;
    for words in 0..=u8::MAX {
        let first = next_random(&mut state);
        let bytes = payload(words, first, &mut state);
        let needed = 8 * words as usize;
        // With no words, every bit is absent.
        let expected = FeatureSet::from_bits(if words == 0 { 0 } else { first });

        assert_eq!(FeatureSet::decode(&bytes), Ok(expected), "n = {words}");

        // Too short: every proper prefix.
        assert_eq!(
            FeatureSet::decode(&[]),
            Err(FeatureSetError::MissingWordCount)
        );
        for length in 1..bytes.len() {
            let error = FeatureSetError::Truncated {
                needed,
                available: length - 1,
            };
            assert_eq!(FeatureSet::decode(&bytes[..length]), Err(error));
            assert_eq!(FeatureSet::decode_prefix(&bytes[..length]), Err(error));
        }

        // Too long: refused when the set is the whole payload, and handed
        // back untouched when it is a prefix.
        for extra in [1, 7, 8, 9, 2048] {
            let tail: Vec<u8> = (0..extra).map(|_| next_random(&mut state) as u8).collect();
            let long = [&bytes[..], &tail].concat();
            assert_eq!(
                FeatureSet::decode(&long),
                Err(FeatureSetError::TrailingBytes { extra })
            );
            assert_eq!(FeatureSet::decode_prefix(&long), Ok((expected, &tail[..])));
        }
    }
}

/// Arbitrary bytes, checked against a second reading of the rules that goes
/// one bit at a time.
#[test]
fn arbitrary_bytes_decode_as_the_rules_say() {
    let mut state = 11_u64;
    for _ in 0..50_000 {
        let length = next_random(&mut state) as usize % 40;
        let mut bytes: Vec<u8> = (0..length).map(|_| next_random(&mut state) as u8).collect();
        // Most random first bytes ask for far more than 40 bytes; make half
        // of them small so that the accepting paths are exercised too.
        if let Some(first) = bytes.first_mut() {
            if next_random(&mut state).is_multiple_of(2) {
                *first %= 5;
            }
        }
        let expected = match bytes.split_first() {
            None => Err(FeatureSetError::MissingWordCount),
            Some((&words, rest)) => {
                let needed = 8 * words as usize;
                if rest.len() < needed {
                    Err(FeatureSetError::Truncated {
                        needed,
                        available: rest.len(),
                    })
                } else if rest.len() > needed {
                    Err(FeatureSetError::TrailingBytes {
                        extra: rest.len() - needed,
                    })
                } else {
                    let bits = (0..needed.min(8) * 8)
                        .filter(|bit| rest[bit / 8] >> (bit % 8) & 1 == 1)
                        .fold(0, |bits, bit| bits | 1_u64 << bit);
                    Ok(FeatureSet::from_bits(bits))
                }
            }
        };
        assert_eq!(FeatureSet::decode(&bytes), expected, "{bytes:?}");
    }
}

#[test]
fn unknown_bits_admit_nothing_and_refuse_nothing() {
    let unknown = !known_mask();
    let mut state = 13_u64;
    for words in 1..=u8::MAX {
        // Only unknown bits, in the first word and in every later one.
        let mut bytes = payload(words, unknown, &mut state);
        bytes[9..].fill(0xFF);
        let set = FeatureSet::decode(&bytes).expect("unknown bits are not an error");
        assert!(Feature::ALL.iter().all(|&feature| !set.contains(feature)));
        if words <= 2 {
            assert!((0..=u16::MAX).all(|id| !set.supports_call(id)));
        }
    }
    // Mixed with known bits, they change no answer.
    for _ in 0..100 {
        let bits = next_random(&mut state);
        let all = FeatureSet::from_bits(bits);
        let known = FeatureSet::from_bits(bits & known_mask());
        for id in 0..=u16::MAX {
            assert_eq!(all.supports_call(id), known.supports_call(id));
        }
    }
}

#[test]
fn a_set_of_no_words_has_no_features() {
    let set = FeatureSet::decode(&[0]).unwrap();
    assert!(Feature::ALL.iter().all(|&feature| !set.contains(feature)));
    assert!((0..=u16::MAX).all(|id| !set.supports_call(id)));
}
