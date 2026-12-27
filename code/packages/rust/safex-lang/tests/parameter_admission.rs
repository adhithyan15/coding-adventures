//! Ordinary boundaries for caller-owned parameter input. Admission happens
//! before module/source work or any unbounded diagnostic construction.
use safex_lang::{
    check_snippet, compile, compile_pattern, compile_with, explain, lower_ir, parse, Code, Modules,
    Options, Parameters,
};

const SOURCE: &str = "parameter sep\npattern p:\n    whole text\n    the text of sep\n";
const PLAIN: &str = "pattern p:\n    whole text\n    \"x\"\n";

fn values(name: &str, value: &str) -> Parameters {
    Parameters::from([(name.to_owned(), value.to_owned())])
}

fn all_entry_points_reject(parameters: &Parameters, options: &Options, code: Code) {
    let file = parse(SOURCE, &options.source).unwrap();
    let modules = Modules::none();
    let observed = [
        compile(SOURCE, None, parameters, options)
            .unwrap_err()
            .codes(),
        compile_with(SOURCE, None, parameters, options, &modules)
            .unwrap_err()
            .codes(),
        lower_ir(SOURCE, None, parameters, options, &modules)
            .unwrap_err()
            .codes(),
        check_snippet(SOURCE, "unused", parameters, options, &modules)
            .unwrap_err()
            .codes(),
        compile_pattern(&file.patterns[0], &file.parameters, parameters, options)
            .unwrap_err()
            .codes(),
        explain(SOURCE, parameters, options).unwrap_err().codes(),
    ];
    for codes in observed {
        assert_eq!(codes, [code]);
    }
}

#[test]
fn count_and_key_bytes_are_admitted_before_other_work() {
    let mut options = Options {
        max_parameters: 0,
        ..Options::default()
    };
    assert!(compile(PLAIN, None, &Parameters::new(), &options).is_ok());
    all_entry_points_reject(&values("sep", ","), &options, Code::ParameterCount);
    assert_eq!(
        compile("not source", None, &values("sep", ","), &options)
            .unwrap_err()
            .codes(),
        [Code::ParameterCount]
    );

    options.max_parameters = 1;
    options.max_parameter_name_bytes = 3;
    assert!(compile(SOURCE, None, &values("sep", ","), &options).is_ok());
    all_entry_points_reject(&values("sepp", ","), &options, Code::ParameterNameTooLong);
    options.max_parameter_name_bytes = 1;
    all_entry_points_reject(&values("é", ""), &options, Code::ParameterNameTooLong);
}

#[test]
fn value_bytes_are_checked_on_every_adapter_and_keep_the_declared_span() {
    let options = Options {
        max_parameter_bytes: 2,
        ..Options::default()
    };
    let accepted = compile(SOURCE, None, &values("sep", "é"), &options).unwrap();
    assert!(accepted.is_match("é").unwrap());
    all_entry_points_reject(&values("sep", "éx"), &options, Code::ParameterTooLong);
    let file = parse(SOURCE, &options.source).unwrap();
    let error = compile(SOURCE, None, &values("sep", "abc"), &options).unwrap_err();
    assert_eq!(error.0[0].span, file.parameters[0].span);
}

#[test]
fn diagnostic_names_are_quoted_and_count_is_bounded_by_admitted_entries() {
    let mut options = Options {
        max_parameter_bytes: 3,
        ..Options::default()
    };
    let name = "a".repeat(41);
    let error = compile(PLAIN, None, &values(&name, "four"), &options).unwrap_err();
    assert_eq!(error.codes(), [Code::ParameterTooLong]);
    assert!(error.0[0].message.contains('…'));
    assert!(!error.0[0].message.contains(&name));
    assert!(error.0[0].message.len() < 256);

    options.max_parameters = 2;
    let mut parameters = Parameters::from([("a".into(), "".into()), ("b".into(), "".into())]);
    let error = compile(PLAIN, None, &parameters, &options).unwrap_err();
    assert_eq!(
        error.codes(),
        [Code::ParameterUnknown, Code::ParameterUnknown]
    );
    parameters.insert("c".into(), "".into());
    assert_eq!(
        compile(PLAIN, None, &parameters, &options)
            .unwrap_err()
            .codes(),
        [Code::ParameterCount]
    );
}
