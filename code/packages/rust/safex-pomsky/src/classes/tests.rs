use super::*;

fn ranges(source: &str, rule: Rule) -> Vec<(u32, u32)> {
    let (atoms, _) = parse_rule(source, &Options::default(), rule).unwrap();
    let Atom::Set { ranges, .. } = atoms.into_iter().next().unwrap() else {
        panic!("set expected")
    };
    ranges
}
#[test]
fn owned_wrong_union_endpoints_and_singleton_emission_are_observable() {
    for (source, fault) in [
        ("['a'-'z']", Rule::WrongUnion),
        ("['a'-'z']", Rule::ExcludeHigh),
        ("['\r\r']", Rule::NormalizeCr),
    ] {
        assert_ne!(ranges(source, Rule::Sound), ranges(source, fault));
    }
}
#[test]
fn owned_stage_and_storage_failures_remain_typed_core_refusals() {
    for rule in [
        Rule::BadChild,
        Rule::BadRange,
        Rule::BadKind,
        Rule::RefuseStorage,
        Rule::RefuseRangeStorage,
    ] {
        let error = parse_rule("['a']", &Options::default(), rule)
            .err()
            .unwrap();
        assert_eq!(error.code, "SFX-POM-008");
        assert_eq!(error.category, Category::CoreRefusal);
    }
}
#[test]
fn independent_controls_detect_omitted_shared_limits_at_joins() {
    for (options, fault) in [
        (
            Options {
                max_class_items: 1,
                ..Options::default()
            },
            Rule::OmitItemBudget,
        ),
        (
            Options {
                max_class_ranges: 3,
                ..Options::default()
            },
            Rule::OmitRangeBudget,
        ),
        (
            Options {
                max_translation_work: 0,
                ..Options::default()
            },
            Rule::OmitWork,
        ),
    ] {
        assert!(parse_rule("['ac'] ['xz']", &options, Rule::Sound).is_err());
        assert!(parse_rule("['ac'] ['xz']", &options, fault).is_ok());
    }
}
#[test]
fn shared_work_exact_boundary_and_public_limit_ceilings_cannot_reset() {
    let options = Options::default();
    let (_, work) = parse("['a'-'z'] ['0'-'9']", &options).unwrap();
    let used = work.used;
    assert!(parse(
        "['a'-'z'] ['0'-'9']",
        &Options {
            max_translation_work: used,
            ..options
        }
    )
    .is_ok());
    assert!(parse(
        "['a'-'z'] ['0'-'9']",
        &Options {
            max_translation_work: used - 1,
            ..options
        }
    )
    .is_err());
    let mut work = Work {
        used: usize::MAX,
        bound: usize::MAX,
    };
    assert_eq!(work.charge(1, 0..0).unwrap_err().code, "SFX-POM-012");
}
