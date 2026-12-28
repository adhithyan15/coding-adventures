//! Finite regression cases for SFX-C1. Passing a fragment alone grants no
//! permission to skip checks after linking. No cross-frontend builder is used.
use safex_lang::{
    check_snippet, compile_with, lower_ir, Code, LoadError, MemoryLoader, ModuleId, ModuleLoader,
    Modules, Options, Parameters,
};
use safex_vm::{CheckedPattern, DiagnosticId};
use std::cell::Cell;

const LEFT: &str = "snippet left:\n    optional \"a\"\n";
const RIGHT: &str = "snippet right:\n    optional \"a\"\n";
const IMPORTS: &str = "use left from \"left\"\nuse right from \"right\"\n";

fn root(imports: &str, steps: &str) -> String {
    format!("{imports}pattern p:\n    whole text\n    {steps}\n")
}

fn pair() -> MemoryLoader {
    let mut loader = MemoryLoader::new();
    loader.insert("left", LEFT.as_bytes()).unwrap();
    loader.insert("right", RIGHT.as_bytes()).unwrap();
    loader
}

#[test]
fn independent_lints_do_not_authorize_an_ambiguous_join() {
    let options = Options::default();
    let parameters = Parameters::new();
    for (source, name) in [(LEFT, "left"), (RIGHT, "right")] {
        check_snippet(source, name, &parameters, &options, &Modules::none()).unwrap();
    }
    let loader = pair();
    let modules = Modules::from_loader(&loader);
    let joined = root(IMPORTS, "capture x: left\n    capture y: right");
    let error = compile_with(&joined, None, &parameters, &options, &modules).unwrap_err();
    assert!(error.codes().contains(&Code::AmbiguousSteps), "{error}");

    // lower_ir deliberately returns an inert, unchecked Pattern. Reaching
    // that representation is not permission to run it: the VM must recheck.
    let ir = lower_ir(&joined, None, &parameters, &options, &modules).unwrap();
    let error = CheckedPattern::compile(&ir, options.vm).unwrap_err();
    assert_eq!(error.id, DiagnosticId::AmbiguousSteps);
}

#[test]
fn independent_admission_does_not_reset_the_joined_expansion_budget() {
    let mut loader = MemoryLoader::new();
    loader
        .insert("left", b"snippet left:\n    \"a\"\n")
        .unwrap();
    loader
        .insert("right", b"snippet right:\n    \"b\"\n")
        .unwrap();
    let modules = Modules::from_loader(&loader);
    let mut options = Options::default();
    // One use and its one body step cost two; both uses cost four.
    options.modules.max_inline_expansion = 3;
    let parameters = Parameters::new();
    for steps in ["left", "right"] {
        let source = root(IMPORTS, steps);
        compile_with(&source, None, &parameters, &options, &modules).unwrap();
    }
    let joined = root(IMPORTS, "left, right");
    let compiled = compile_with(&joined, None, &parameters, &options, &modules).unwrap_err();
    let lowered = lower_ir(&joined, None, &parameters, &options, &modules).unwrap_err();
    assert_eq!(compiled.codes(), [Code::ExpansionLimit]);
    assert_eq!(lowered.codes(), [Code::ExpansionLimit]);
}

#[test]
fn hidden_captures_keep_placement_checks_after_the_join() {
    let fragment = "snippet item:\n    capture n: digit\n";
    let parameters = Parameters::new();
    let options = Options::default();
    check_snippet(fragment, "item", &parameters, &options, &Modules::none()).unwrap();
    let mut loader = MemoryLoader::new();
    loader.insert("items", fragment.as_bytes()).unwrap();
    let modules = Modules::from_loader(&loader);
    // item is uncaptured here, so n would be hidden in returned results.
    let joined = root("use item from \"items\"\n", "any number of item");
    let compiled = compile_with(&joined, None, &parameters, &options, &modules).unwrap_err();
    let lowered = lower_ir(&joined, None, &parameters, &options, &modules).unwrap_err();
    assert!(compiled.codes().contains(&Code::CaptureInRepetition));
    assert!(lowered.codes().contains(&Code::CaptureInRepetition));
}

// An owned injected collaborator. No process allocator/provider is replaced;
// calls are recorded and failure is an ordinary trait result.
struct RefusingLoader {
    calls: Cell<usize>,
}

impl ModuleLoader for RefusingLoader {
    fn load(&self, id: &ModuleId, _: usize) -> Result<Vec<u8>, LoadError> {
        assert_eq!(id.as_str(), "blocked");
        self.calls.set(self.calls.get() + 1);
        Err(LoadError::HardLinked)
    }
}

#[test]
fn admission_precedes_collaborators_and_a_loader_refusal_has_no_fallback() {
    let loader = RefusingLoader {
        calls: Cell::new(0),
    };
    let modules = Modules::from_loader(&loader);
    let source = root("use item from \"blocked\"\n", "item");
    let options = Options {
        max_parameters: 0,
        ..Options::default()
    };
    let parameters = Parameters::from([("extra".to_owned(), "x".to_owned())]);
    let error = compile_with(&source, None, &parameters, &options, &modules).unwrap_err();
    assert_eq!(error.codes(), [Code::ParameterCount]);
    assert_eq!(loader.calls.get(), 0);
    let error = lower_ir(&source, None, &parameters, &options, &modules).unwrap_err();
    assert_eq!(error.codes(), [Code::ParameterCount]);
    assert_eq!(loader.calls.get(), 0);

    let parameters = Parameters::new();
    let error = compile_with(&source, None, &parameters, &options, &modules).unwrap_err();
    assert_eq!(error.codes(), [Code::Loader]);
    assert_eq!(loader.calls.get(), 1);
    let error = lower_ir(&source, None, &parameters, &options, &modules).unwrap_err();
    assert_eq!(error.codes(), [Code::Loader]);
    assert_eq!(loader.calls.get(), 2);
}
