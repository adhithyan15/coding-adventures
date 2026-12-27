//! Small boundary checks that input admission precedes adapter allocation.
use safex_lang::{compile, Code, OperationError, Options, Parameters};
use safex_vm::{MatchError, MatchResource};

const SOURCE: &str = "pattern p:\n    anywhere in the text\n    \"a\"\n";

#[test]
fn template_bytes_are_admitted_before_parsing_or_matching() {
    let mut options = Options::default();
    options.vm.max_input_bytes = 4;
    let p = compile(SOURCE, None, &Parameters::new(), &options).unwrap();
    for (template, output) in [("bbbb", "bbbb"), ("{{{{", "{{"), ("éé", "éé")] {
        assert_eq!(p.replace("a", template).unwrap(), output);
    }
    for text in ["a", "x"] {
        for template in ["bbbbb", "{{{{{{", "ééa"] {
            assert_eq!(
                p.replace(text, template),
                Err(OperationError::Match(MatchError::LimitExceeded {
                    resource: MatchResource::InputBytes,
                    limit: 4
                }))
            );
        }
    }
}

#[test]
fn the_root_must_fit_the_total_source_budget() {
    let mut options = Options::default();
    options.modules.max_total_source_bytes = SOURCE.len();
    assert!(compile(SOURCE, None, &Parameters::new(), &options).is_ok());
    options.modules.max_total_source_bytes -= 1;
    assert_eq!(
        compile(SOURCE, None, &Parameters::new(), &options)
            .unwrap_err()
            .codes(),
        [Code::ModuleLimit]
    );
    // Syntax must not be parsed before the source is admitted.
    options.modules.max_total_source_bytes = 0;
    assert_eq!(
        compile("not source", None, &Parameters::new(), &options)
            .unwrap_err()
            .codes(),
        [Code::ModuleLimit]
    );
}
