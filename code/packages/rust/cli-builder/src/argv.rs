//! # Raw arguments to strings
//!
//! An operating system does not promise that a command-line argument is text:
//! on Unix it is any run of bytes without a zero, and a file name saved in an
//! old encoding is enough to break the promise. `std::env::args` *panics* on
//! such an argument, so a program must read the raw arguments with
//! `std::env::args_os` and convert each one itself.
//!
//! Naming the raw argument types would declare a foreign-call capability for
//! this crate, so the mapping lives with the caller: it turns each raw
//! argument into either its text or the argument's position and lossy text,
//! and this module collects the mapped values. The first failure then comes
//! out of the same error path as any other parse error.
//!
//! ```
//! # use cli_builder::{load_spec_from_str, utf8_args, Parser};
//! # let spec = load_spec_from_str(r#"{"cli_builder_spec_version":"1.0",
//! #   "name":"demo","description":"demo"}"#).unwrap();
//! # let parser = Parser::new(spec);
//! let converted = std::env::args_os().enumerate().map(|(position, arg)| {
//!     arg.into_string()
//!         .map_err(|bad| (position, bad.to_string_lossy().into_owned()))
//! });
//! match utf8_args(converted).and_then(|argv| parser.parse(&argv)) {
//!     Ok(_) => {}
//!     Err(error) => eprintln!("{error}"),
//! }
//! ```
//!
//! The arguments are passed in, so this module reads nothing itself.

use crate::errors::{CliBuilderError, ParseError, ParseErrors};

/// Collect already-converted arguments to strings.
///
/// Each item is either the argument text or, for an argument that was not
/// valid Unicode, its position and lossy text for display. The first failure
/// is reported as an `invalid_utf8` parse error naming its position. Nothing
/// is converted lossily here: the caller supplies the lossy text, and
/// [`ParseError`] escapes control characters before showing it.
pub fn utf8_args<I>(args: I) -> Result<Vec<String>, CliBuilderError>
where
    I: IntoIterator<Item = Result<String, (usize, String)>>,
{
    args.into_iter()
        .map(|converted| {
            converted.map_err(|(position, lossy)| {
                let message = format!("Argument {position} is not valid UTF-8: '{lossy}'");
                ParseErrors::single(ParseError::new("invalid_utf8", message, vec![])).into()
            })
        })
        .collect()
}
