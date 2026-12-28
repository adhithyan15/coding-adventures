//! # irc-proto — Pure IRC message parsing and serialization (RFC 1459)
//!
//! This crate is the foundation of the IRC stack.  It knows nothing about
//! sockets, threads, or buffers — it only converts between the raw text
//! lines of the IRC protocol and structured [`Message`] values.
//!
//! Every other IRC crate depends on `irc-proto`'s [`Message`] type, but
//! `irc-proto` itself depends on nothing.  This is intentional: a pure
//! parsing library is easy to test exhaustively and easy to port to new
//! languages.
//!
//! ## IRC message grammar (from RFC 1459)
//!
//! ```text
//! message  = [ ":" prefix SPACE ] command [ params ] CRLF
//! prefix   = servername / ( nick [ "!" user ] [ "@" host ] )
//! command  = 1*letter / 3digit
//! params   = 0*14( SPACE middle ) [ SPACE ":" trailing ]
//!          / 14( SPACE middle ) [ SPACE [ ":" ] trailing ]
//! middle   = nospcrlfcl *( ":" / nospcrlfcl )
//! trailing = *( ":" / " " / nospcrlfcl )
//! SPACE    = 0x20
//! ```
//!
//! In practice: a message is at most 512 bytes including the final CRLF, and
//! carries a prefix, a command, and up to 15 parameters (the last of which may
//! contain spaces when prefixed by `:`).
//!
//! ## Example
//!
//! ```
//! use irc_proto::{parse, serialize, Message};
//!
//! let msg = parse("NICK alice").unwrap();
//! assert_eq!(msg.command, "NICK");
//! assert_eq!(msg.params, vec!["alice"]);
//! assert_eq!(msg.prefix, None);
//!
//! let bytes = serialize(&msg).unwrap();
//! assert_eq!(bytes, b"NICK alice\r\n");
//! ```

// ──────────────────────────────────────────────────────────────────────────────
// Data model
// ──────────────────────────────────────────────────────────────────────────────

/// A single parsed IRC protocol message.
///
/// Think of this as a plain envelope with three slots:
///
/// - `prefix`  — *Who sent it?*  `None` for client-originated messages.
/// - `command` — *What kind of message is it?*  Always uppercase.
/// - `params`  — *The arguments.*  A `Vec<String>`.  The trailing param's
///   leading `:` is already stripped.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub prefix: Option<String>,
    pub command: String,
    pub params: Vec<String>,
}

// ──────────────────────────────────────────────────────────────────────────────
// Error type
// ──────────────────────────────────────────────────────────────────────────────

/// Error returned when a raw IRC line cannot be parsed.
#[derive(Debug)]
pub struct ParseError(pub String);

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "IRC parse error: {}", self.0)
    }
}

impl std::error::Error for ParseError {}

// RFC 1459 allows at most 15 parameters in a single message.
const MAX_PARAMS: usize = 15;

// ──────────────────────────────────────────────────────────────────────────────
// Parsing
// ──────────────────────────────────────────────────────────────────────────────

/// Parse a single IRC message line into a [`Message`].
///
/// The `line` must already have its trailing `\r\n` stripped.
///
/// # Errors
///
/// Returns [`ParseError`] when the line is empty, whitespace-only, or has
/// no command token.
///
/// # Examples
///
/// ```
/// use irc_proto::parse;
///
/// let msg = parse("NICK alice").unwrap();
/// assert_eq!(msg.command, "NICK");
/// assert_eq!(msg.params, vec!["alice"]);
///
/// let msg = parse(":irc.local 001 alice :Welcome!").unwrap();
/// assert_eq!(msg.prefix, Some("irc.local".to_string()));
/// assert_eq!(msg.command, "001");
/// assert_eq!(msg.params, vec!["alice", "Welcome!"]);
/// ```
pub fn parse(line: &str) -> Result<Message, ParseError> {
    // Stage 0: reject empty / whitespace-only input.
    if line.is_empty() || line.trim().is_empty() {
        return Err(ParseError(format!("empty or whitespace-only line: {:?}", line)));
    }

    let mut rest = line;

    // Stage 1: optional prefix.
    // A leading colon signals that a prefix follows.
    let prefix: Option<String> = if rest.starts_with(':') {
        match rest.find(' ') {
            None => {
                return Err(ParseError(format!("line has prefix but no command: {:?}", line)));
            }
            Some(space_pos) => {
                let p = rest[1..space_pos].to_string();
                rest = &rest[space_pos + 1..];
                Some(p)
            }
        }
    } else {
        None
    };

    // Stage 2: command — first whitespace-delimited token, normalized to uppercase.
    let (command_raw, remainder) = match rest.find(' ') {
        None => (rest, ""),
        Some(pos) => (&rest[..pos], &rest[pos + 1..]),
    };

    let command = command_raw.to_uppercase();
    if command.is_empty() {
        return Err(ParseError(format!("could not extract command from line: {:?}", line)));
    }
    rest = remainder;

    // Stage 3: parameters.
    // When a token begins with `:`, it and everything after it forms the last
    // parameter (trailing param), with the `:` stripped.
    let mut params: Vec<String> = Vec::new();

    while !rest.is_empty() {
        if let Some(trailing) = rest.strip_prefix(':') {
            // Trailing param — absorbs the rest of the line.
            params.push(trailing.to_string());
            break;
        }

        match rest.find(' ') {
            None => {
                params.push(rest.to_string());
                break;
            }
            Some(space_pos) => {
                let token = rest[..space_pos].to_string();
                params.push(token);
                rest = &rest[space_pos + 1..];
            }
        }

        if params.len() == MAX_PARAMS {
            break;
        }
    }

    Ok(Message { prefix, command, params })
}

// ──────────────────────────────────────────────────────────────────────────────
// Serialization
// ──────────────────────────────────────────────────────────────────────────────

/// The longest line `serialize` will emit, **including** the final CRLF
/// (RFC 1459 §2.3, RFC 2812 §2.3).
pub const MAX_LINE_BYTES: usize = 512;

/// Which part of a [`Message`] broke a rule.  `Param(i)` counts from zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Prefix,
    Command,
    Param(usize),
}

/// Why a [`Message`] cannot be written to the wire.
///
/// The variants carry positions and lengths only, never the offending text:
/// that text is attacker-controlled and error values tend to end up in logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SerializeError {
    /// CR, LF or NUL.  Any of them would let data become protocol (CWE-93).
    ForbiddenByte(Field),
    /// The command is empty or is not ASCII letters and digits.
    InvalidCommand,
    /// The prefix is empty or contains a space.
    InvalidPrefix,
    /// A non-last param is empty, contains a space or starts with `:`, so the
    /// receiver would split the line differently from the `Message`.
    InvalidMiddleParam(usize),
    /// More than 15 params.
    TooManyParams,
    /// The line, with CRLF, would be longer than [`MAX_LINE_BYTES`].
    LineTooLong { len: usize },
}

impl std::fmt::Display for SerializeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ForbiddenByte(field) => write!(f, "CR, LF or NUL in {:?}", field),
            Self::InvalidCommand => write!(f, "command must be ASCII letters or digits"),
            Self::InvalidPrefix => write!(f, "prefix is empty or contains a space"),
            Self::InvalidMiddleParam(i) => write!(
                f,
                "param {} is not last, so it cannot be empty, contain a space or start with ':'",
                i
            ),
            Self::TooManyParams => write!(f, "more than {} params", MAX_PARAMS),
            Self::LineTooLong { len } => {
                write!(f, "line of {} bytes exceeds {}", len, MAX_LINE_BYTES)
            }
        }
    }
}

impl std::error::Error for SerializeError {}

/// The three bytes that must never appear inside a line.
///
/// Only these.  U+2028 and U+0085 are *allowed*: IRC frames on the bytes CR LF,
/// and their UTF-8 encodings (`E2 80 A8`, `C2 85`) contain neither.
fn has_forbidden_byte(text: &str) -> bool {
    text.bytes().any(|b| matches!(b, b'\r' | b'\n' | b'\0'))
}

/// Would the last param be read back differently without a leading `:`?
fn needs_colon(param: &str) -> bool {
    param.is_empty() || param.contains(' ') || param.starts_with(':')
}

/// Check every rule and return the exact wire length, without allocating.
fn checked_line_len(msg: &Message) -> Result<usize, SerializeError> {
    // Start with the CRLF.
    let mut len = 2usize;

    if let Some(prefix) = &msg.prefix {
        if has_forbidden_byte(prefix) {
            return Err(SerializeError::ForbiddenByte(Field::Prefix));
        }
        if prefix.is_empty() || prefix.contains(' ') {
            return Err(SerializeError::InvalidPrefix);
        }
        len = len.saturating_add(prefix.len()).saturating_add(2); // ':' and ' '
    }

    if has_forbidden_byte(&msg.command) {
        return Err(SerializeError::ForbiddenByte(Field::Command));
    }
    if msg.command.is_empty() || !msg.command.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(SerializeError::InvalidCommand);
    }
    len = len.saturating_add(msg.command.len());

    if msg.params.len() > MAX_PARAMS {
        return Err(SerializeError::TooManyParams);
    }
    for (i, param) in msg.params.iter().enumerate() {
        if has_forbidden_byte(param) {
            return Err(SerializeError::ForbiddenByte(Field::Param(i)));
        }
        let is_last = i + 1 == msg.params.len();
        let colon = needs_colon(param);
        if colon && !is_last {
            return Err(SerializeError::InvalidMiddleParam(i));
        }
        len = len
            .saturating_add(1) // the separating space
            .saturating_add(usize::from(colon))
            .saturating_add(param.len());
    }

    if len > MAX_LINE_BYTES {
        return Err(SerializeError::LineTooLong { len });
    }
    Ok(len)
}

/// Serialize a [`Message`] to IRC wire format (CRLF terminated).
///
/// Returns bytes ready to be written to a socket.
///
/// # Errors
///
/// Returns [`SerializeError`] instead of producing a line that a peer would
/// read differently from `msg`.  Nothing is ever repaired or stripped.
///
/// ```text
/// params: ["#c", "hi\r\nERROR :injected"]   -> ForbiddenByte(Param(1))
/// params: ["a b", "x"]                      -> InvalidMiddleParam(0)
/// params: ["#c", "a b"]                     -> "... #c :a b\r\n"
/// ```
///
/// # Examples
///
/// ```
/// use irc_proto::{serialize, Message};
///
/// let msg = Message { prefix: None, command: "NICK".to_string(), params: vec!["alice".to_string()] };
/// assert_eq!(serialize(&msg).unwrap(), b"NICK alice\r\n");
///
/// let msg = Message {
///     prefix: None,
///     command: "PRIVMSG".to_string(),
///     params: vec!["#chan".to_string(), "hello world".to_string()],
/// };
/// assert_eq!(serialize(&msg).unwrap(), b"PRIVMSG #chan :hello world\r\n");
/// ```
pub fn serialize(msg: &Message) -> Result<Vec<u8>, SerializeError> {
    let len = checked_line_len(msg)?;
    let mut line = String::with_capacity(len); // len <= MAX_LINE_BYTES

    // Prefix: if present, prepend with ":"
    if let Some(prefix) = &msg.prefix {
        line.push(':');
        line.push_str(prefix);
        line.push(' ');
    }

    line.push_str(&msg.command);

    // Parameters: only the last one can need a ":" (the rest were checked).
    for param in &msg.params {
        line.push(' ');
        if needs_colon(param) {
            line.push(':');
        }
        line.push_str(param);
    }

    line.push_str("\r\n");
    Ok(line.into_bytes())
}

// ──────────────────────────────────────────────────────────────────────────────
// Tests
// ──────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_nick() {
        let msg = parse("NICK alice").unwrap();
        assert_eq!(msg.prefix, None);
        assert_eq!(msg.command, "NICK");
        assert_eq!(msg.params, vec!["alice"]);
    }

    #[test]
    fn test_parse_command_uppercased() {
        let msg = parse("join #general").unwrap();
        assert_eq!(msg.command, "JOIN");
    }

    #[test]
    fn test_parse_with_server_prefix() {
        let msg = parse(":irc.local 001 alice :Welcome to the network!").unwrap();
        assert_eq!(msg.prefix, Some("irc.local".to_string()));
        assert_eq!(msg.command, "001");
        assert_eq!(msg.params, vec!["alice", "Welcome to the network!"]);
    }

    #[test]
    fn test_parse_with_user_mask_prefix() {
        let msg = parse(":alice!alice@127.0.0.1 PRIVMSG #chan :hello world").unwrap();
        assert_eq!(msg.prefix, Some("alice!alice@127.0.0.1".to_string()));
        assert_eq!(msg.command, "PRIVMSG");
        assert_eq!(msg.params, vec!["#chan", "hello world"]);
    }

    #[test]
    fn test_parse_trailing_param_preserves_spaces() {
        let msg = parse("PRIVMSG #chan :hello   world   !").unwrap();
        assert_eq!(msg.params, vec!["#chan", "hello   world   !"]);
    }

    #[test]
    fn test_parse_no_params() {
        let msg = parse("PING").unwrap();
        assert_eq!(msg.command, "PING");
        assert!(msg.params.is_empty());
    }

    #[test]
    fn test_parse_empty_line_errors() {
        assert!(parse("").is_err());
    }

    #[test]
    fn test_parse_whitespace_only_errors() {
        assert!(parse("   ").is_err());
    }

    #[test]
    fn test_parse_prefix_only_errors() {
        assert!(parse(":irc.local").is_err());
    }

    #[test]
    fn test_parse_user_command() {
        let msg = parse("USER alice 0 * :Alice Smith").unwrap();
        assert_eq!(msg.command, "USER");
        assert_eq!(msg.params, vec!["alice", "0", "*", "Alice Smith"]);
    }

    #[test]
    fn test_parse_max_params_enforced() {
        let extra_params: Vec<&str> = (0..16).map(|_| "x").collect();
        let line = format!("CMD {}", extra_params.join(" "));
        let msg = parse(&line).unwrap();
        assert_eq!(msg.params.len(), MAX_PARAMS);
    }

    #[test]
    fn test_parse_empty_trailing() {
        let msg = parse("AWAY :").unwrap();
        assert_eq!(msg.params, vec![""]);
    }

    #[test]
    fn test_serialize_simple() {
        let msg = Message {
            prefix: None,
            command: "NICK".to_string(),
            params: vec!["alice".to_string()],
        };
        assert_eq!(serialize(&msg).unwrap(), b"NICK alice\r\n");
    }

    #[test]
    fn test_serialize_trailing_param_with_spaces() {
        let msg = Message {
            prefix: Some("alice!alice@host".to_string()),
            command: "PRIVMSG".to_string(),
            params: vec!["#chan".to_string(), "hello world".to_string()],
        };
        assert_eq!(serialize(&msg).unwrap(), b":alice!alice@host PRIVMSG #chan :hello world\r\n");
    }

    #[test]
    fn test_serialize_no_params() {
        let msg = Message {
            prefix: None,
            command: "PING".to_string(),
            params: vec![],
        };
        assert_eq!(serialize(&msg).unwrap(), b"PING\r\n");
    }

    #[test]
    fn test_serialize_empty_trailing_param() {
        let msg = Message {
            prefix: None,
            command: "AWAY".to_string(),
            params: vec!["".to_string()],
        };
        let output = std::str::from_utf8(&serialize(&msg).unwrap()).unwrap().to_string();
        assert_eq!(output, "AWAY :\r\n");
    }

    #[test]
    fn test_round_trip_privmsg() {
        let original = ":alice!alice@host PRIVMSG #chan :hello world\r\n";
        let msg = parse(original.trim_end_matches("\r\n")).unwrap();
        let reserialized = serialize(&msg).unwrap();
        assert_eq!(reserialized, original.as_bytes());
    }

    #[test]
    fn test_round_trip_nick() {
        let msg = parse("NICK alice").unwrap();
        assert_eq!(serialize(&msg).unwrap(), b"NICK alice\r\n");
    }

    #[test]
    fn test_numeric_command() {
        let msg = parse(":server.local 433 * nick :Nickname is already in use").unwrap();
        assert_eq!(msg.command, "433");
        assert_eq!(msg.params, vec!["*", "nick", "Nickname is already in use"]);
    }
}
