use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::{parse_evidence_bindings, StateRole};
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::state_roles::{
    derive_checked_state_roles, EvidenceSourceContext, InitArgumentIdentity, InitArgumentKind,
};
use coding_adventures_warrant_grammar::evidence::{
    compile_rust_evidence_harness_with_source_context, EvidenceOptions, TableSet,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

const SPEC: &str = r"warrant role_demo v1
  record State(flag: U8)
  model invariant(s: State) -> Bool = s.flag == 1u8
  op make(config: Option<Bool>) -> State
  labels make:
    config public
  op step(pre: State, input: Bool) -> (Bool, State)
  labels step:
    pre public
    input public
  ensures step:
    invariant(pre) => invariant(result.1)
  example initial_witness:
    invariant(make(Some(true))) == true
  claim invariant_reflexive:
    forall s: State. invariant(s) => invariant(s)
";

fn bindings(init_example: &str) -> String {
    format!(
        "package role_demo\n\
         revision 0.0.0\n\
         spec code/specs/role_demo.warrant\n\
         output code/packages/rust/role_demo/tests/generated/role_demo.rs\n\
         seed 1\n\
         property_cases 1\n\
         fuzz_iterations 1\n\
         negctl_fuzz_iterations 1\n\
         struct State path=role_demo::State fields=flag:u8\n\
         op make export=make faults=field-zero state_role=init role_inv=invariant init_example={init_example}\n\
         op step export=step faults=tuple1-field-zero state_role=step role_inv=invariant\n"
    )
}

fn derive(
    spec: &[u8],
    raw_bindings: &[u8],
    expected_sha: &str,
) -> Result<
    coding_adventures_warrant_grammar::evidence::state_roles::CheckedStateRolePlan,
    coding_adventures_warrant_grammar::codegen::CodegenError,
> {
    let parsed_bindings =
        parse_evidence_bindings(std::str::from_utf8(raw_bindings).unwrap()).unwrap();
    derive_with_parsed(spec, raw_bindings, &parsed_bindings, expected_sha)
}

fn derive_with_parsed(
    spec: &[u8],
    raw_bindings: &[u8],
    parsed_bindings: &coding_adventures_warrant_grammar::binding::EvidenceBindingFile,
    expected_sha: &str,
) -> Result<
    coding_adventures_warrant_grammar::evidence::state_roles::CheckedStateRolePlan,
    coding_adventures_warrant_grammar::codegen::CodegenError,
> {
    let source = SourceDocument::admit(spec, SourceLimits::default()).unwrap();
    let layout = capture_layout(&source, LayoutLimits::default()).unwrap();
    let file = parse_document(&layout, &source, ParserLimits::default()).unwrap();
    let checked = check_warrant(&file).unwrap();
    derive_checked_state_roles(
        &file,
        &checked,
        parsed_bindings,
        EvidenceSourceContext {
            warrant: &source,
            bindings: raw_bindings,
        },
        expected_sha,
    )
}

#[test]
fn derives_typed_roles_and_exact_source_span_identities() {
    let raw_spec = SPEC.as_bytes();
    let raw_bindings = bindings("initial_witness");
    let plan = derive(raw_spec, raw_bindings.as_bytes(), &sha256_hex(raw_spec)).unwrap();

    assert_eq!(plan.spec_sha256, sha256_hex(raw_spec));
    assert_eq!(plan.bindings_sha256, sha256_hex(raw_bindings.as_bytes()));
    assert_eq!(plan.roles.len(), 2);
    let init = &plan.roles[0];
    assert_eq!(init.op, "make");
    assert_eq!(init.role, StateRole::Init);
    assert_eq!(init.state_type, "State");
    let init_example = init.init_example.as_ref().unwrap();
    assert_eq!(init_example.name, "initial_witness");
    assert_eq!(
        init_example.argument,
        InitArgumentIdentity::Ground {
            config_sha256: sha256_hex(b"Some(true)"),
            config_type: "Option<Bool>".into(),
        }
    );
    assert_eq!(
        init.init_argument,
        Some(InitArgumentKind::Ground {
            config_type: "Option<Bool>".into()
        })
    );
    let step = &plan.roles[1];
    assert_eq!(step.op, "step");
    assert_eq!(step.role, StateRole::Step);
    assert_eq!(step.state_type, "State");
    let closure = step.closure.as_ref().unwrap();
    assert_eq!(closure.row, 1);
    assert_eq!(
        closure.expression_sha256,
        sha256_hex(b"invariant(pre) => invariant(result.1)")
    );
}

#[test]
fn derives_checked_nullary_initializer_identity_and_rejects_fake_arguments() {
    let spec = r"warrant role_nullary v1
  record State(flag: Bool)
  model invariant(s: State) -> Bool = s.flag == true
  op start() -> State
  example start_honest:
    invariant(start()) == true
  claim invariant_reflexive:
    forall s: State. invariant(s) => invariant(s)
";
    let raw_bindings = b"package role_nullary\nrevision 0.0.0\nspec code/specs/role_nullary.warrant\noutput code/packages/rust/role_nullary/tests/generated/role_nullary.rs\nseed 1\nproperty_cases 1\nfuzz_iterations 1\nnegctl_fuzz_iterations 1\nstruct State path=role_nullary::State fields=flag:bool\nop start export=start faults=record-change state_role=init role_inv=invariant init_example=start_honest\n";
    let plan = derive(spec.as_bytes(), raw_bindings, &sha256_hex(spec.as_bytes())).unwrap();
    let role = &plan.roles[0];
    assert_eq!(role.init_argument, Some(InitArgumentKind::NoArgument));
    let identity = role.init_example.as_ref().unwrap();
    assert_eq!(identity.name, "start_honest");
    assert_eq!(identity.argument, InitArgumentIdentity::NoArgument);
    assert_eq!(
        identity.expression_sha256,
        sha256_hex(b"invariant(start()) == true")
    );

    let fake_argument = spec.replace("invariant(start())", "invariant(start(true))");
    let fake_source =
        SourceDocument::admit(fake_argument.as_bytes(), SourceLimits::default()).unwrap();
    let fake_layout = capture_layout(&fake_source, LayoutLimits::default()).unwrap();
    let fake_file = parse_document(&fake_layout, &fake_source, ParserLimits::default()).unwrap();
    assert!(check_warrant(&fake_file).is_err());
    let bare_init = spec.replace("invariant(start()) == true", "start() == start()");
    assert!(derive(
        bare_init.as_bytes(),
        raw_bindings,
        &sha256_hex(bare_init.as_bytes())
    )
    .is_err());

    let source = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&source, LayoutLimits::default()).unwrap();
    let file = parse_document(&layout, &source, ParserLimits::default()).unwrap();
    let checked = check_warrant(&file).unwrap();
    let bindings = parse_evidence_bindings(std::str::from_utf8(raw_bindings).unwrap()).unwrap();
    let options = EvidenceOptions {
        package_crate: bindings.manifest.package.clone(),
        spec_path: bindings.spec.clone(),
        spec_sha256: sha256_hex(spec.as_bytes()),
        seed: bindings.seed,
        property_cases: bindings.property_cases,
        fuzz_iterations: bindings.fuzz_iterations,
        negctl_fuzz_iterations: bindings.negctl_fuzz_iterations,
        exhaustive_budget: bindings.exhaustive_budget,
        arg_types: bindings.arg_types.clone(),
        hosts: bindings.hosts.clone(),
    };
    let generated = compile_rust_evidence_harness_with_source_context(
        &file,
        &checked,
        &bindings,
        &options,
        &TableSet::NONE,
        EvidenceSourceContext {
            warrant: &source,
            bindings: raw_bindings,
        },
    )
    .unwrap();
    assert!(generated.contains("init_no_argument"));
}

#[test]
fn source_context_codegen_emits_the_role_wire_without_b1_activation() {
    let raw_spec = SPEC.as_bytes();
    let raw_bindings = bindings("initial_witness");
    let parsed_bindings = parse_evidence_bindings(&raw_bindings).unwrap();
    let source = SourceDocument::admit(raw_spec, SourceLimits::default()).unwrap();
    let layout = capture_layout(&source, LayoutLimits::default()).unwrap();
    let file = parse_document(&layout, &source, ParserLimits::default()).unwrap();
    let checked = check_warrant(&file).unwrap();
    let options = EvidenceOptions {
        package_crate: parsed_bindings.manifest.package.clone(),
        spec_path: parsed_bindings.spec.clone(),
        spec_sha256: sha256_hex(raw_spec),
        seed: parsed_bindings.seed,
        property_cases: parsed_bindings.property_cases,
        fuzz_iterations: parsed_bindings.fuzz_iterations,
        negctl_fuzz_iterations: parsed_bindings.negctl_fuzz_iterations,
        exhaustive_budget: parsed_bindings.exhaustive_budget,
        arg_types: parsed_bindings.arg_types.clone(),
        hosts: parsed_bindings.hosts.clone(),
    };
    let generated = compile_rust_evidence_harness_with_source_context(
        &file,
        &checked,
        &parsed_bindings,
        &options,
        &TableSet::NONE,
        EvidenceSourceContext {
            warrant: &source,
            bindings: raw_bindings.as_bytes(),
        },
    )
    .unwrap();
    assert!(generated.contains("const STATE_ROLE_BINDINGS_SHA256"));
    assert!(generated.contains("const STATE_ROLE_OPS"));
    assert!(generated.contains("state_role_observations"));
    assert!(generated.contains("postcondition-unevaluable"));
    assert!(!generated.contains("operation_observations"));

    let mut mismatched_options = options.clone();
    mismatched_options.seed += 1;
    assert!(compile_rust_evidence_harness_with_source_context(
        &file,
        &checked,
        &parsed_bindings,
        &mismatched_options,
        &TableSet::NONE,
        EvidenceSourceContext {
            warrant: &source,
            bindings: raw_bindings.as_bytes()
        },
    )
    .is_err());

    // The public source-context entry point must validate the raw binding bytes
    // even when a caller clears the parsed role map to reach the legacy path.
    let mut roles_removed = parsed_bindings.clone();
    roles_removed.state_roles.clear();
    assert!(compile_rust_evidence_harness_with_source_context(
        &file,
        &checked,
        &roles_removed,
        &options,
        &TableSet::NONE,
        EvidenceSourceContext {
            warrant: &source,
            bindings: raw_bindings.as_bytes(),
        },
    )
    .is_err());

    let b1_spec = SPEC.replace(
        "  ensures step:",
        "  bound step:\n    heap <= 0\n  ensures step:",
    );
    let b1_source = SourceDocument::admit(b1_spec.as_bytes(), SourceLimits::default()).unwrap();
    let b1_layout = capture_layout(&b1_source, LayoutLimits::default()).unwrap();
    let b1_file = parse_document(&b1_layout, &b1_source, ParserLimits::default()).unwrap();
    let b1_checked = check_warrant(&b1_file).unwrap();
    let mut b1_options = options;
    b1_options.spec_sha256 = sha256_hex(b1_spec.as_bytes());
    let overlap = compile_rust_evidence_harness_with_source_context(
        &b1_file,
        &b1_checked,
        &parsed_bindings,
        &b1_options,
        &TableSet::NONE,
        EvidenceSourceContext {
            warrant: &b1_source,
            bindings: raw_bindings.as_bytes(),
        },
    )
    .unwrap();
    assert!(overlap.contains("state_role_observations"));
    assert!(overlap.contains("operation_observations"));
}

#[test]
fn source_or_binding_bytes_cannot_be_swapped_after_parsing() {
    let raw_spec = SPEC.as_bytes();
    let raw_bindings = bindings("initial_witness");
    let err = derive(raw_spec, raw_bindings.as_bytes(), &"0".repeat(64)).unwrap_err();
    assert!(format!("{err:?}").contains("does not match the pinned Warrant SHA-256"));

    let mismatched = raw_bindings.replace("role_inv=invariant", "role_inv=other");
    let original_bindings = parse_evidence_bindings(&raw_bindings).unwrap();
    let err = derive_with_parsed(
        raw_spec,
        mismatched.as_bytes(),
        &original_bindings,
        &sha256_hex(raw_spec),
    )
    .unwrap_err();
    assert!(format!("{err:?}").contains("do not match the supplied raw bytes"));

    let mut passed_without_roles = parse_evidence_bindings(&raw_bindings).unwrap();
    passed_without_roles.state_roles.clear();
    let err = derive_with_parsed(
        raw_spec,
        raw_bindings.as_bytes(),
        &passed_without_roles,
        &sha256_hex(raw_spec),
    )
    .unwrap_err();
    assert!(format!("{err:?}").contains("do not match the supplied raw bytes"));
}

#[test]
fn role_only_document_keeps_the_shared_mixed_runtime_without_legacy_monitors() {
    let spec = SPEC.replace(
        "  ensures step:\n    invariant(pre) => invariant(result.1)\n",
        "",
    );
    let raw_spec = spec.as_bytes();
    let raw_bindings = bindings("initial_witness");
    let parsed_bindings = parse_evidence_bindings(&raw_bindings).unwrap();
    let source = SourceDocument::admit(raw_spec, SourceLimits::default()).unwrap();
    let layout = capture_layout(&source, LayoutLimits::default()).unwrap();
    let file = parse_document(&layout, &source, ParserLimits::default()).unwrap();
    let checked = check_warrant(&file).unwrap();
    let options = EvidenceOptions {
        package_crate: parsed_bindings.manifest.package.clone(),
        spec_path: parsed_bindings.spec.clone(),
        spec_sha256: sha256_hex(raw_spec),
        seed: parsed_bindings.seed,
        property_cases: parsed_bindings.property_cases,
        fuzz_iterations: parsed_bindings.fuzz_iterations,
        negctl_fuzz_iterations: parsed_bindings.negctl_fuzz_iterations,
        exhaustive_budget: parsed_bindings.exhaustive_budget,
        arg_types: parsed_bindings.arg_types.clone(),
        hosts: parsed_bindings.hosts.clone(),
    };
    let generated = compile_rust_evidence_harness_with_source_context(
        &file,
        &checked,
        &parsed_bindings,
        &options,
        &TableSet::NONE,
        EvidenceSourceContext {
            warrant: &source,
            bindings: raw_bindings.as_bytes(),
        },
    )
    .unwrap();
    for expected in [
        "struct MixedPublication",
        "fn mixed_run_start(",
        "fn mixed_state_role_observation_json(",
        "fn mixed_reset_case()",
        "pub const OBSERVER_CAP_BYTES",
    ] {
        assert!(generated.contains(expected), "missing {expected}");
    }
    assert!(!generated.contains("operation_observations"));
    assert!(!generated.contains("POST_NOTE"));
}

#[test]
fn closed_role_keys_and_init_selector_are_validated_by_the_parser() {
    let base = bindings("initial_witness");
    let missing_invariant = base.replace(" role_inv=invariant", "");
    assert!(parse_evidence_bindings(&missing_invariant).is_err());

    let malformed_role = base.replace("state_role=step", "state_role=maybe");
    assert!(parse_evidence_bindings(&malformed_role).is_err());

    let wrong_role_selector = base.replace(
        "state_role=init role_inv=invariant init_example=initial_witness",
        "state_role=step role_inv=invariant init_example=initial_witness",
    );
    assert!(parse_evidence_bindings(&wrong_role_selector).is_err());
}

#[test]
fn initializer_ground_values_include_signed_and_error_values_but_not_calls() {
    for (parameter, value, expected_type) in [
        ("I8", "-1i8", "I8"),
        ("Result<Bool, E>", "Err(E.BAD)", "Result<Bool, E>"),
    ] {
        let spec = format!(
            r"warrant role_ground v1
  error E = BAD | OTHER
  record State(flag: Bool)
  model invariant(s: State) -> Bool = s.flag == true
  op make(config: {parameter}) -> State
  labels make:
    config public
  example witness:
    invariant(make({value})) == true
"
        );
        let raw_bindings = b"package role_ground\nrevision 0.0.0\nspec code/specs/role_ground.warrant\noutput code/packages/rust/role_ground/tests/generated/role_ground.rs\nseed 1\nproperty_cases 1\nfuzz_iterations 1\nnegctl_fuzz_iterations 1\nop make export=make faults=bad state_role=init role_inv=invariant init_example=witness\n";
        let plan = derive(spec.as_bytes(), raw_bindings, &sha256_hex(spec.as_bytes())).unwrap();
        assert_eq!(
            plan.roles[0].init_example.as_ref().unwrap().argument,
            InitArgumentIdentity::Ground {
                config_sha256: match value {
                    "-1i8" => sha256_hex(b"-1i8"),
                    _ => sha256_hex(b"Err(E.BAD)"),
                },
                config_type: expected_type.into(),
            }
        );
    }

    let call_config = r"warrant role_ground v1
  record State(flag: Bool)
  model invariant(s: State) -> Bool = s.flag == true
  op make(config: Option<Bool>) -> State
  labels make:
    config public
  op helper(value: Bool) -> Option<Bool>
  labels helper:
    value public
  example witness:
    invariant(make(helper(true))) == true
";
    let raw_bindings = b"package role_ground\nrevision 0.0.0\nspec code/specs/role_ground.warrant\noutput code/packages/rust/role_ground/tests/generated/role_ground.rs\nseed 1\nproperty_cases 1\nfuzz_iterations 1\nnegctl_fuzz_iterations 1\nop make export=make faults=bad state_role=init role_inv=invariant init_example=witness\n";
    assert!(derive(
        call_config.as_bytes(),
        raw_bindings,
        &sha256_hex(call_config.as_bytes())
    )
    .is_err());
}

#[test]
fn identities_hash_original_utf8_spans_after_crlf_and_grouped_patterns() {
    let spec = SPEC
        .replace(
            "invariant(pre) => invariant(result.1)",
            "(invariant(pre) => invariant(result.1))",
        )
        .replace("Some(true)", "(Some(true))")
        .replace('\n', "\r\n");
    let spec = format!("-- λ source before the first declaration\r\n{spec}");
    let raw_bindings = bindings("initial_witness");
    let plan = derive(
        spec.as_bytes(),
        raw_bindings.as_bytes(),
        &sha256_hex(spec.as_bytes()),
    )
    .unwrap();
    let closure = plan
        .roles
        .iter()
        .find(|role| role.role == StateRole::Step)
        .unwrap()
        .closure
        .as_ref()
        .unwrap();
    assert_eq!(
        closure.expression_sha256,
        sha256_hex(b"(invariant(pre) => invariant(result.1))")
    );
    let init = plan
        .roles
        .iter()
        .find(|role| role.role == StateRole::Init)
        .unwrap()
        .init_example
        .as_ref()
        .unwrap();
    assert_eq!(
        init.argument,
        InitArgumentIdentity::Ground {
            config_sha256: sha256_hex(b"(Some(true))"),
            config_type: "Option<Bool>".into(),
        }
    );
    assert_eq!(
        init.expression_sha256,
        sha256_hex(b"invariant(make((Some(true)))) == true")
    );
}

#[test]
fn role_binding_must_name_a_source_operation() {
    let raw_spec = SPEC.as_bytes();
    let raw_bindings = format!(
        "{}op ghost export=ghost faults=bad state_role=step role_inv=invariant\n",
        bindings("initial_witness")
    );
    let err = derive(raw_spec, raw_bindings.as_bytes(), &sha256_hex(raw_spec)).unwrap_err();
    assert!(format!("{err:?}").contains("absent from the checked Warrant source"));
}
