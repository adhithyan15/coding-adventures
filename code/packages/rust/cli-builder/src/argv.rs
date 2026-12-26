//! # Raw arguments to strings
//!
//! An operating system does not promise that a command-line argument is text.
//! On Unix it is any run of bytes without a zero; a file name saved in an old
//! encoding is enough. [`std::env::args`] *panics* on such an argument, so a
//! program must take the raw [`OsString`]s instead and convert them itself:
//!
//! ```
//! # use cli_builder::{load_spec_from_str, utf8_args, Parser};
//! # let spec = load_spec_from_str(r#"{"cli_builder_spec_version":"1.0",
//! #   "name":"demo","description":"demo"}"#).unwrap();
//! # let parser = Parser::new(spec);
//! let raw = std::env::args_os();
//! match utf8_args(raw).and_then(|argv| parser.parse(&argv)) {
//!     Ok(_) => {}
//!     Err(error) => eprintln!("{error}"),
//! }
//! ```
//!
//! The bad argument then comes out of the same error path as any other parse
//! error. The arguments are passed in, so this module reads nothing itself.

use std::ffi::OsString;

use crate::errors::{CliBuilderError, ParseError, ParseErrors};

/// Convert raw arguments to strings.
///
/// The first argument that is not valid Unicode is reported as an
/// `invalid_utf8` parse error. Nothing is converted lossily: a replaced
/// character could name a different file.
pub fn utf8_args<I>(args: I) -> Result<Vec<String>, CliBuilderError>
where
    I: IntoIterator<Item = OsString>,
{
    args.into_iter()
        .enumerate()
        .map(|(position, argument)| {
            argument.into_string().map_err(|bad| {
                // Lossy only for showing it; `ParseError` escapes controls.
                let message = format!(
                    "Argument {position} is not valid UTF-8: '{}'",
                    bad.to_string_lossy()
                );
                ParseErrors::single(ParseError::new("invalid_utf8", message, vec![])).into()
            })
        })
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn text_arguments_pass_through_unchanged() {
        let args = ["prog", "héllo", ""].map(OsString::from);
        assert_eq!(utf8_args(args).unwrap(), ["prog", "héllo", ""]);
    }

    #[test]
    fn a_byte_that_is_not_utf8_is_a_parse_error_naming_its_position() {
        let args = [
            OsString::from("prog"),
            OsString::from_vec(vec![b'a', 0xff, 0x1b]),
        ];
        let Err(CliBuilderError::ParseErrors(errors)) = utf8_args(args) else {
            panic!("expected parse errors");
        };
        assert_eq!(errors.errors.len(), 1);
        assert_eq!(errors.errors[0].error_type, "invalid_utf8");
        assert_eq!(
            errors.errors[0].message,
            "Argument 1 is not valid UTF-8: 'a\u{fffd}\\u{1b}'"
        );
    }
}
