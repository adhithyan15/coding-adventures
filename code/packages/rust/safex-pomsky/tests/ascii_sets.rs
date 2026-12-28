//! Independent finite observations: membership is authored here, never recovered
//! by invoking the frontend's parser or by inspecting its generated IR.
use safex_pomsky::{compile, translate, Category, CompileError, Options, Scope, SourceLimits};
use safex_vm::ir::{AmbiguityPolicy, MatchPolicy, Node, Policies, ScopePolicy, Span, IR_VERSION};
use safex_vm::{CheckedPattern, Extent, Limits, NodeId, NodeKind, Pattern};
use std::ops::Range;

fn quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn observed(atoms: &[Vec<char>], text: &str, scope: Scope) -> Option<Range<usize>> {
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    for start in offsets {
        if scope != Scope::Search && start != 0 {
            break;
        }
        let mut end = start;
        let mut chars = text[start..].chars();
        let found = atoms.iter().all(|members| {
            chars.next().is_some_and(|c| {
                end += c.len_utf8();
                members.contains(&c)
            })
        });
        if found && (scope != Scope::WholeText || end == text.len()) {
            return Some(start..end);
        }
    }
    None
}

#[test]
fn every_ascii_singleton_and_mixed_union_agree_with_finite_membership() {
    let mut cases: Vec<(String, Vec<Vec<char>>)> = (0_u8..=127)
        .map(|byte| {
            let c = char::from(byte);
            (format!("[{}]", quote(&c.to_string())), vec![vec![c]])
        })
        .collect();
    cases.extend([
        (
            "['a'-'f' 'd'-'z' 'a' '_']".to_owned(),
            vec![(b'a'..=b'z').map(char::from).chain(['_']).collect()],
        ),
        (
            "['zyx' 'ac' 'za']".to_owned(),
            vec![vec!['a', 'c', 'x', 'y', 'z']],
        ),
    ]);
    cases.extend([
        (
            "'é' ['A'-'C' '0'-'2'] '🙂'".to_owned(),
            vec![vec!['é'], vec!['A', 'B', 'C', '0', '1', '2'], vec!['🙂']],
        ),
        ("['\r\n']".to_owned(), vec![vec!['\r', '\n']]),
        ("['\r\r']".to_owned(), vec![vec!['\r']]),
        (
            "['\0'-'\u{7f}']".to_owned(),
            vec![(0_u8..=127).map(char::from).collect()],
        ),
    ]);
    let mut texts: Vec<String> = (0_u8..=127)
        .flat_map(|b| {
            let c = char::from(b);
            [c.to_string(), format!("λ{c}🙂"), format!("é{c}🙂")]
        })
        .collect();
    texts.extend(["", "éA🙂", "xé2🙂!", "éZ🙂", "🙂", "\r\n"].map(str::to_owned));
    for (source, atoms) in cases {
        for scope in [Scope::WholeText, Scope::AtStart, Scope::Search] {
            let compiled = compile(
                &source,
                &Options {
                    scope,
                    ..Options::default()
                },
            )
            .unwrap();
            for text in &texts {
                let expected = observed(&atoms, text, scope);
                assert_eq!(
                    compiled.find(text),
                    Ok(expected.clone()),
                    "{source:?} {text:?} {scope:?}"
                );
                assert_eq!(compiled.is_match(text), Ok(expected.is_some()));
            }
        }
    }
}

#[test]
fn independently_constructed_checked_set_ir_has_the_same_budgeted_results() {
    let source = "['a'-'c' 'x'] ['0'-'2']";
    for scope in [Scope::WholeText, Scope::AtStart, Scope::Search] {
        for max_match_steps in [0, 1, 7, 80] {
            for max_decode_steps in [0, 1, 9, 80] {
                let limits = Limits {
                    max_match_steps,
                    max_decode_steps,
                    ..Limits::default()
                };
                let options = Options {
                    scope,
                    vm: limits,
                    ..Options::default()
                };
                let got = compile(source, &options).unwrap();
                let reference = Pattern {
                    ir_version: IR_VERSION,
                    extent: match scope {
                        Scope::WholeText => Extent::WholeText,
                        Scope::AtStart => Extent::AtStart,
                        Scope::Search => Extent::Search,
                    },
                    root: NodeId(2),
                    nodes: vec![
                        Node {
                            span: Span { start: 0, end: 13 },
                            kind: NodeKind::Set {
                                ranges: vec![(97, 99), (120, 120)],
                            },
                        },
                        Node {
                            span: Span { start: 14, end: 23 },
                            kind: NodeKind::Set {
                                ranges: vec![(48, 50)],
                            },
                        },
                        Node {
                            span: Span { start: 0, end: 23 },
                            kind: NodeKind::Seq(vec![NodeId(0), NodeId(1)]),
                        },
                    ],
                    policies: Policies {
                        match_policy: MatchPolicy::LeftmostFirst,
                        ambiguity: AmbiguityPolicy::Report,
                        scope: ScopePolicy::Api,
                        ..Policies::default()
                    },
                };
                let reference = CheckedPattern::compile(&reference, limits).unwrap();
                for text in ["", "a0", "x2", "λb1🙂", "a3", "za0", "c2!"] {
                    assert_eq!(
                        got.checked().find_with_usage(text),
                        reference.find_with_usage(text)
                    );
                    assert_eq!(
                        got.checked().is_match_with_usage(text),
                        reference.is_match_with_usage(text)
                    );
                }
            }
        }
    }
}

#[test]
fn aggregate_frontend_and_checked_core_limits_apply_after_atoms_join() {
    let source = "['ac'] ['xz']";
    for one in ["['ac']", "['xz']"] {
        compile(
            one,
            &Options {
                max_class_items: 1,
                max_class_ranges: 2,
                max_ir_nodes: 1,
                ..Options::default()
            },
        )
        .unwrap();
    }
    for options in [
        Options {
            max_class_items: 1,
            ..Options::default()
        },
        Options {
            max_class_ranges: 3,
            ..Options::default()
        },
        Options {
            max_ir_nodes: 2,
            ..Options::default()
        },
        Options {
            max_translation_work: 0,
            ..Options::default()
        },
        Options {
            source: SourceLimits {
                max_literal_bytes: 3,
                ..SourceLimits::default()
            },
            ..Options::default()
        },
    ] {
        assert!(compile(source, &options).is_err());
    }
    compile(
        source,
        &Options {
            max_class_items: 2,
            max_class_ranges: 4,
            max_ir_nodes: 3,
            ..Options::default()
        },
    )
    .unwrap();
    let error = compile(
        source,
        &Options {
            vm: Limits {
                max_class_ranges: 3,
                ..Limits::default()
            },
            ..Options::default()
        },
    )
    .unwrap_err();
    assert!(matches!(error, CompileError::Core(_)));
    let source = "'x' # λ comment\n ['a'-'z'] '🙂'";
    let translated = translate(source, &Options::default()).unwrap();
    assert_eq!(
        &source[translated.pattern.nodes[1].span.start..translated.pattern.nodes[1].span.end],
        "['a'-'z']"
    );
    assert_eq!(
        translated.pattern.nodes.last().unwrap().span,
        Span {
            start: 0,
            end: source.len()
        }
    );
}

#[test]
fn unoffered_features_invalid_ranges_and_empty_members_are_typed_refusals() {
    for source in [
        "[]",
        "['']",
        "['aa'-'z']",
        "['z'-'a']",
        "['a'-'a']",
        "['é']",
        "![ 'a' ]",
        "[word]",
        "[U+0041]",
        "['a']+",
        "[['a']]",
        "['a' && 'b']",
    ] {
        let error = compile(source, &Options::default()).unwrap_err();
        assert!(
            matches!(error, CompileError::Frontend(_)),
            "{source:?} {error}"
        );
        assert!(error.span().end <= source.len());
        assert!(
            !matches!(error,CompileError::Frontend(ref d) if d.category==Category::CoreRefusal)
        );
    }
    // The old syntax-only entry point retains the P0a profile boundary.
    assert!(safex_pomsky::parse("['a']", &SourceLimits::default()).is_err());
}

#[test]
fn cpu_parser_admission_limits_and_invalid_cooked_data_fail_before_lowering() {
    let default = Options::default();
    for (source, source_limits, code) in [
        (
            "'é'",
            SourceLimits {
                max_source_bytes: 2,
                ..default.source
            },
            "SFX-POM-001",
        ),
        (
            "['a']",
            SourceLimits {
                max_pieces: 1,
                ..default.source
            },
            "SFX-POM-002",
        ),
        (
            "['a']",
            SourceLimits {
                max_descriptor_bytes: 0,
                ..default.source
            },
            "SFX-POM-002",
        ),
        (
            "['a']",
            SourceLimits {
                max_coordinate_work: 0,
                ..default.source
            },
            "SFX-POM-002",
        ),
        (
            "['a']",
            SourceLimits {
                max_parser_depth: 0,
                ..default.source
            },
            "SFX-POM-007",
        ),
        (
            "['a']",
            SourceLimits {
                max_literal_bytes: 0,
                ..default.source
            },
            "SFX-POM-006",
        ),
        (r#"["\n"]"#, default.source, "SFX-POM-004"),
    ] {
        let error = compile(
            source,
            &Options {
                source: source_limits,
                ..default
            },
        )
        .unwrap_err();
        assert_eq!(error.code(), code, "{source:?}");
        assert!(
            source.is_char_boundary(error.span().start)
                && source.is_char_boundary(error.span().end)
        );
    }
}
