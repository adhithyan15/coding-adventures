use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::{parse_evidence_bindings, StateRole};
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::state_roles::{
    derive_checked_state_roles, EvidenceSourceContext,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

const SPEC: &str = r"warrant role_demo v1
  record State(flag: Bool)
  model invariant(s: State) -> Bool = s.flag == true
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
         op make export=make faults=bad state_role=init role_inv=invariant init_example={init_example}\n\
         op step export=step faults=bad state_role=step role_inv=invariant\n"
    )
}

fn derive(spec: &[u8], raw_bindings: &[u8], expected_sha: &str) -> Result<
    coding_adventures_warrant_grammar::evidence::state_roles::CheckedStateRolePlan,
    coding_adventures_warrant_grammar::codegen::CodegenError,
> {
    let parsed_bindings = parse_evidence_bindings(std::str::from_utf8(raw_bindings).unwrap()).unwrap();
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
        EvidenceSourceContext { warrant: &source, bindings: raw_bindings },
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
    assert_eq!(init_example.config_type, "Option<Bool>");
    let step = &plan.roles[1];
    assert_eq!(step.op, "step");
    assert_eq!(step.role, StateRole::Step);
    assert_eq!(step.state_type, "State");
    let closure = step.closure.as_ref().unwrap();
    assert_eq!(closure.row, 1);
    assert_eq!(closure.expression_sha256, sha256_hex(b"invariant(pre) => invariant(result.1)"));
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
fn closed_role_keys_and_init_selector_are_validated_by_the_parser() {
    let base = bindings("initial_witness");
    let missing_invariant = base.replace(" role_inv=invariant", "");
    assert!(parse_evidence_bindings(&missing_invariant).is_err());

    let malformed_role = base.replace("state_role=step", "state_role=maybe");
    assert!(parse_evidence_bindings(&malformed_role).is_err());

    let wrong_role_selector = base.replace("state_role=init role_inv=invariant init_example=initial_witness", "state_role=step role_inv=invariant init_example=initial_witness");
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
        assert_eq!(plan.roles[0].init_example.as_ref().unwrap().config_type, expected_type);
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
    assert!(derive(call_config.as_bytes(), raw_bindings, &sha256_hex(call_config.as_bytes())).is_err());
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
