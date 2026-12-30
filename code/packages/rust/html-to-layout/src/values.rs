//! Value-level helpers: CSS numbers, `var()` substitution, `@media` queries
//! and the declaration list of a `style` attribute.

use std::collections::HashMap;

use crate::limits::{
    MAX_VALUE_TOKENS, MAX_VAR_DEPTH, MAX_VAR_EXPANSION_BYTES, MAX_VAR_SUBSTITUTIONS,
};

/// A finite number. Rust's `f64` parser also reads `inf`, `infinity` and
/// `nan`, which CSS does not: to CSS those are identifiers.
pub(crate) fn number(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// Substitute every `var()` in `value`. `None` means the declaration is
/// invalid at computed-value time: an unknown property with no fallback, a
/// cycle, or an expansion past the limits.
pub(crate) fn resolve_css_value(
    value: &[String],
    custom_properties: &HashMap<String, Vec<String>>,
) -> Option<Vec<String>> {
    resolve_css_value_counted(value, custom_properties).value
}

/// A resolved value and what resolving it cost, whether or not it succeeded.
pub(crate) struct Resolution {
    pub value: Option<Vec<String>>,
    /// `var()` references followed.
    pub substitutions: usize,
    /// Bytes copied out of custom properties and fallbacks.
    pub expanded: usize,
}

pub(crate) fn resolve_css_value_counted(
    value: &[String],
    custom_properties: &HashMap<String, Vec<String>>,
) -> Resolution {
    let mut substitutions = 0;
    let mut out = Vec::new();
    let mut expanded = 0;
    let resolved = substitute(
        value,
        custom_properties,
        0,
        &mut substitutions,
        &mut expanded,
        &mut out,
    );
    Resolution {
        value: resolved.map(|()| out),
        substitutions,
        expanded,
    }
}

fn substitute(
    value: &[String],
    custom_properties: &HashMap<String, Vec<String>>,
    depth: usize,
    substitutions: &mut usize,
    // Bytes copied out of custom properties and fallbacks.
    expanded: &mut usize,
    out: &mut Vec<String>,
) -> Option<()> {
    let mut index = 0;
    while let Some(token) = value.get(index) {
        if !token.eq_ignore_ascii_case("var(") {
            if out.len() >= MAX_VALUE_TOKENS {
                return None;
            }
            if depth > 0 {
                *expanded = expanded.saturating_add(token.len());
                if *expanded > MAX_VAR_EXPANSION_BYTES {
                    return None;
                }
            }
            out.push(token.clone());
            index = index.saturating_add(1);
            continue;
        }
        *substitutions = substitutions.saturating_add(1);
        if depth >= MAX_VAR_DEPTH || *substitutions > MAX_VAR_SUBSTITUTIONS {
            return None;
        }
        let close = closing_parenthesis(value, index)?;
        let (name, rest) = value.get(index.saturating_add(1)..close)?.split_first()?;
        if !name.starts_with("--") {
            return None;
        }
        let fallback = match rest.split_first() {
            None => None,
            Some((comma, fallback)) if comma == "," => Some(fallback),
            Some(_) => return None,
        };
        let mark = out.len();
        let resolved = custom_properties.get(name).and_then(|replacement| {
            substitute(
                replacement,
                custom_properties,
                depth.saturating_add(1),
                substitutions,
                expanded,
                out,
            )
        });
        if resolved.is_none() {
            out.truncate(mark);
            substitute(
                fallback?,
                custom_properties,
                depth.saturating_add(1),
                substitutions,
                expanded,
                out,
            )?;
        }
        index = close.saturating_add(1);
    }
    Some(())
}

/// The `)` that closes the function opened at `open`. A function token ends
/// with `(`, so nesting is counted on that.
fn closing_parenthesis(value: &[String], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in value.iter().enumerate().skip(open) {
        if token.ends_with('(') {
            depth = depth.saturating_add(1);
        } else if token == ")" {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

/// Whether a media query list applies to a screen of this size.
///
/// Understood: an optional `only`, `screen` or `all`, and any number of
/// `(min|max)-(width|height): <length>` conditions joined by `and`. Anything
/// else (`not`, `print`, an unknown feature) is false, as CSS requires.
pub(crate) fn media_query_list_applies(tokens: &[String], width: f64, height: f64) -> bool {
    let text = tokens.join(" ").to_ascii_lowercase();
    let spaced = text
        .replace('(', " ( ")
        .replace(')', " ) ")
        .replace(':', " : ");
    spaced.split(',').any(|query| {
        let words = query.split_whitespace().collect::<Vec<_>>();
        media_query_applies(&words, width, height).unwrap_or(false)
    })
}

fn media_query_applies(mut words: &[&str], width: f64, height: f64) -> Option<bool> {
    if words.first() == Some(&"only") {
        words = words.get(1..)?;
    }
    let typed = matches!(words.first(), Some(&("screen" | "all")));
    if typed {
        words = words.get(1..)?;
    } else if words.first() != Some(&"(") {
        return Some(false);
    }
    let mut applies = true;
    let mut first = !typed;
    while !words.is_empty() {
        if !first {
            words = words.strip_prefix(&["and"])?;
        }
        first = false;
        let ["(", feature, ":", length, ")", rest @ ..] = words else {
            return None;
        };
        let limit = match length.strip_suffix("px") {
            Some(number_text) => number(number_text)?,
            None => (*length == "0").then_some(0.0)?,
        };
        applies &= match *feature {
            "min-width" => width >= limit,
            "max-width" => width <= limit,
            "min-height" => height >= limit,
            "max-height" => height <= limit,
            _ => return None,
        };
        words = rest;
    }
    Some(applies)
}

/// The declarations of a `style` attribute that are safe to wrap in a block.
///
/// The attribute is split on top-level `;`. A piece that would open or close a
/// block, or leaves a parenthesis, string or comment open, is dropped alone,
/// which is how CSS recovers; empty pieces vanish. The result is the list to
/// hand to the grammar, each declaration terminated.
pub(crate) fn inline_declaration_list(source: &str) -> String {
    let mut list = String::new();
    let mut start = 0;
    let mut depth = 0i64;
    let mut broken = false;
    // Whether the piece holds anything besides whitespace and comments.
    let mut content = false;
    let mut quote = None;
    let mut chars = source.char_indices().peekable();
    let mut keep = |piece: &str, sound: bool| {
        if sound {
            list.push_str(piece);
            list.push(';');
        }
    };
    while let Some((index, character)) = chars.next() {
        let comment = quote.is_none()
            && character == '/'
            && chars.peek().is_some_and(|(_, next)| *next == '*');
        content |= !comment && !character.is_whitespace() && character != ';';
        match quote {
            Some(active) => match character {
                '\\' => {
                    chars.next();
                }
                '\n' => (quote, broken) = (None, true),
                _ if character == active => quote = None,
                _ => {}
            },
            None => match character {
                '\\' => {
                    chars.next();
                }
                '"' | '\'' => quote = Some(character),
                '/' if chars.next_if(|(_, next)| *next == '*').is_some() => {
                    let body = index.saturating_add(2);
                    let end = source
                        .get(body..)
                        .and_then(|rest| rest.find("*/"))
                        .map(|at| body.saturating_add(at).saturating_add(2));
                    broken |= end.is_none();
                    let end = end.unwrap_or(source.len());
                    while chars.next_if(|(at, _)| *at < end).is_some() {}
                }
                '(' | '[' => depth = depth.saturating_add(1),
                ')' | ']' => {
                    depth = depth.saturating_sub(1);
                    broken |= depth < 0;
                }
                '{' | '}' => broken = true,
                ';' if depth <= 0 => {
                    let piece = source.get(start..index).unwrap_or_default();
                    keep(piece, content && !broken);
                    (start, depth, broken, content) = (index.saturating_add(1), 0, false, false);
                }
                _ => {}
            },
        }
    }
    let open = depth != 0 || quote.is_some();
    keep(
        source.get(start..).unwrap_or_default(),
        content && !broken && !open,
    );
    list
}
