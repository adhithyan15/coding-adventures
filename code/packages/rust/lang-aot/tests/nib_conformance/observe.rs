//! # Full-width observability: how the harness sees `(r, S)`
//!
//! NIB00 N11 says the normative result of a run is the pair `(r, S)`:
//!
//! * `r` is the integer 0 to 255 that `main` returns (0 for a void `main`);
//! * `S` is the final value of **every `static`**.
//!
//! No backend column exposes `S`.  Nib has no output built-in (`print(1)` is
//! `nib.E10-unknown-function`), so there is no `putchar` to emit the statics
//! through.  This module gives the harness `S` anyway, by *rewriting the
//! program*, and documents exactly how.
//!
//! ## The three ways to observe, and the one chosen
//!
//! 1. **Run once per observable.**  One run returns `r`; one run per static
//!    returns that static.  Exact (every value is 0 to 255, so an exit code
//!    holds it whole) but costs `1 + |S|` runs, and a program with 256 statics
//!    would need 257.
//! 2. **Fold everything into one checksum.**  One run, but 8 bits cannot hold
//!    `r` and 128 bytes of statics; a checksum can collide, so a wrong backend
//!    could pass.
//! 3. **Compare in-source against the oracle.**  The oracle's `S` is known
//!    before the run, so the harness appends a function that compares each
//!    static with its expected value *inside the compiled program* and returns
//!    the index of the first mismatch.  One extra run per program, however many
//!    statics, no collisions, and the comparison is done by the backend's own
//!    full-width compare, so a static holding 300 never equals 44.
//!
//! The harness uses **(3) for `S`**, and also for `r` on the exit-code columns
//! (native, LLVM), whose exit code is `r & 0xFF` and would hide a backend that
//! returns -10 for 246.  The full-width columns also report `r` from the
//! **original, unmodified program**, so the cell measures the program the
//! corpus contains as well as the variant.  When the comparison fails, the failing
//! static's name is in the ledger detail (`static c`), which is the same
//! information as running once per observable, found only when needed.
//!
//! ## The rewrite
//!
//! Given the oracle's final statics `s0 = e0, s1 = e1, ...`:
//!
//! ```nib
//! // appended to the program
//! fn nibc_obs() -> u8 {
//!     if s0 != e0 { return 1; }
//!     if s1 != e1 { return 2; }
//!     return 0;
//! }
//! ```
//!
//! and inside `main`, every `return EXPR;` becomes
//!
//! ```nib
//! nibc_zz = EXPR; return nibc_obs();     // `nibc_zz: T` declared first in main
//! ```
//!
//! so `EXPR` is still evaluated (it may call functions that write statics) and
//! the comparison happens at the end of the run.  `main` is retyped `-> u8`.
//! A void `main` that can fall off its end gets `return nibc_obs();` there. A
//! `-> bool` `main` has no integer to assign, so `return EXPR;` becomes
//! `if EXPR { return nibc_obs(); } return nibc_obs();`.
//!
//! The comparison lives in a helper rather than inline so that it is unaffected
//! by a `main` local that shadows a static (N7).  Calling the helper from
//! `main` adds one call edge from `main`, so the longest call path from `main`
//! stays at `max(original, 1)` and a program at the depth limit (E16) is still
//! accepted.  `bool` statics compare with `if s { .. }` / `if !s { .. }`, never
//! with a `true` literal, because the literals are broken on every backend
//! (#21479) and the observer must not add failures of its own.
//!
//! The rewrite is **checked**: the harness runs the rewritten program through
//! the oracle and requires `r = 0` with the same final statics
//! (`rewrite_is_faithful`).  A rewrite that changed the program's meaning
//! would fail there, not be blamed on a backend.

use nib_semantics::Ty;

/// A lexical token with its byte span.  Only what the rewrite needs: words
/// (identifiers, keywords, numbers) and single punctuation characters;
/// `//` comments and whitespace are skipped.
#[derive(Clone, Debug)]
struct Tok {
    text: String,
    start: usize,
    end: usize,
}

fn tokens(src: &str) -> Vec<Tok> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if c.is_ascii_alphanumeric() || c == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Tok { text: src[s..i].to_string(), start: s, end: i });
        } else {
            // One byte of punctuation.  Multi-byte UTF-8 only occurs in
            // comments for a program the oracle accepted, so `i` is on a
            // character boundary here.
            let len = src[i..].chars().next().map_or(1, char::len_utf8);
            out.push(Tok { text: src[i..i + len].to_string(), start: i, end: i + len });
            i += len;
        }
    }
    out
}

/// The shape of `fn main`.
#[derive(Debug)]
struct MainShape {
    /// The declared return type, `None` for a void `main`.
    ret: Option<String>,
    /// Token index where the return-type text starts (`->`, or the `{` of a void `main`).
    sig_start: usize,
    /// Token indices of the body's `{` and `}`.
    open: usize,
    close: usize,
}

fn find_main(toks: &[Tok]) -> Option<MainShape> {
    let i = (0..toks.len().saturating_sub(3))
        .find(|&i| toks[i].text == "fn" && toks[i + 1].text == "main" && toks[i + 2].text == "(")?;
    // `main` takes no parameters (E21), so `(` is followed by `)`.
    if toks.get(i + 3)?.text != ")" {
        return None;
    }
    let mut j = i + 4;
    let (ret, sig_start) = if toks.get(j)?.text == "-" && toks.get(j + 1)?.text == ">" {
        let ty = toks.get(j + 2)?.text.clone();
        let r = (Some(ty), j);
        j += 3;
        r
    } else {
        (None, j)
    };
    if toks.get(j)?.text != "{" {
        return None;
    }
    let open = j;
    let mut depth = 0usize;
    let mut k = open;
    while k < toks.len() {
        match toks[k].text.as_str() {
            "{" => depth += 1,
            "}" => {
                depth -= 1;
                if depth == 0 {
                    return Some(MainShape { ret, sig_start, open, close: k });
                }
            }
            _ => {}
        }
        k += 1;
    }
    None
}

/// The declared return type of `main` (`"u8"`, ...), or `None` if it is void
/// or the source has no recognisable `main`.
pub fn main_return_type(src: &str) -> Option<String> {
    find_main(&tokens(src)).and_then(|m| m.ret)
}

/// Is there a `main` at all, and is it void?
pub fn main_is_void(src: &str) -> bool {
    find_main(&tokens(src)).is_some_and(|m| m.ret.is_none())
}

/// A static as the oracle reports it: name, type, final value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticValue {
    pub name: String,
    pub ty: Ty,
    pub n: u8,
}

/// Rewrite `src` so that the run returns 0 exactly when every static ends with
/// the oracle's value `statics` **and** (when `want_r` is given) `main`'s value
/// equals `want_r`, both compared by the backend itself at full width.
///
/// | returns | meaning |
/// |---|---|
/// | 0 | all as the oracle says |
/// | `k` (1..=253) | static number `k` differs, `r` is right |
/// | 255 | `r` differs, every static is right |
/// | 254 | `r` differs and some static differs |
///
/// The `r` check is what lets the exit-code columns (native, LLVM) be held to
/// the full-width result: their exit code is `r & 0xFF`, which hides a backend
/// that leaves -10 where 246 belongs; the in-source compare does not.  `want_r`
/// is `None` for a void `main`.  `None` is returned if the source cannot be
/// rewritten (no `main`, it already uses the reserved names, or it has more
/// statics than the codes can name).
pub fn with_static_check(src: &str, statics: &[StaticValue], want_r: Option<u8>) -> Option<String> {
    if statics.len() > 253 {
        return None;
    }
    if src.contains("nibc_obs") || src.contains("nibc_zz") {
        return None;
    }
    let toks = tokens(src);
    let m = find_main(&toks)?;
    let mut out = String::with_capacity(src.len() + 64 * statics.len());

    // 1. The signature: `-> u8` in place of whatever `main` declared.  The
    //    signature starts at the `->` token, or at the `{` of a void `main`,
    //    so everything before that token is copied verbatim.
    out.push_str(&src[..toks[m.sig_start].start]);
    out.push_str("-> u8 {");
    let mut cursor = toks[m.open].end;

    // 2. The local that holds `main`'s value.
    let want = want_r.filter(|_| m.ret.is_some());
    let int_ret = m.ret.as_deref().filter(|t| *t != "bool");
    // What `main` returns when `r` is wrong: 255, or 254 if a static is wrong too.
    const R_BAD: &str = "if nibc_obs() != 0 { return 254; } return 255;";
    if let Some(t) = int_ret {
        out.push_str(&format!(" let nibc_zz: {t} = 0;"));
    }

    // 3. Every `return` in main's body.
    let mut k = m.open + 1;
    while k < m.close {
        if toks[k].text == "return" {
            // Find the `;` that ends this statement.  Expressions contain no
            // braces, so the first `;` after `return` at parenthesis depth 0.
            let mut depth = 0i32;
            let mut e = k + 1;
            while e < m.close {
                match toks[e].text.as_str() {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    ";" if depth == 0 => break,
                    _ => {}
                }
                e += 1;
            }
            out.push_str(&src[cursor..toks[k].start]);
            let has_expr = e > k + 1;
            let expr = if has_expr { &src[toks[k + 1].start..toks[e - 1].end] } else { "" };
            match (m.ret.as_deref(), has_expr) {
                (None, _) | (_, false) => out.push_str("return nibc_obs();"),
                (Some("bool"), true) => match want {
                    Some(w) => {
                        let (yes, no) = if w != 0 { ("return nibc_obs();", R_BAD) } else { (R_BAD, "return nibc_obs();") };
                        out.push_str(&format!("if {expr} {{ {yes} }} {no}"))
                    }
                    None => out.push_str(&format!("if {expr} {{ return nibc_obs(); }} return nibc_obs();")),
                },
                (Some(_), true) => match want {
                    Some(w) => out.push_str(&format!(
                        "nibc_zz = {expr}; if nibc_zz != {w} {{ {R_BAD} }} return nibc_obs();"
                    )),
                    None => out.push_str(&format!("nibc_zz = {expr}; return nibc_obs();")),
                },
            }
            cursor = toks[e].end;
            k = e + 1;
        } else {
            k += 1;
        }
    }

    // 4. A void `main` may fall off its end.
    out.push_str(&src[cursor..toks[m.close].start]);
    if m.ret.is_none() {
        out.push_str(" return nibc_obs(); ");
    }
    out.push_str(&src[toks[m.close].start..]);

    // 5. The comparison helper.
    out.push_str("\nfn nibc_obs() -> u8 {\n");
    for (i, s) in statics.iter().enumerate() {
        let code = i + 1;
        match s.ty {
            Ty::Bool if s.n == 0 => out.push_str(&format!("    if {} {{ return {code}; }}\n", s.name)),
            Ty::Bool => out.push_str(&format!("    if !{} {{ return {code}; }}\n", s.name)),
            _ => out.push_str(&format!("    if {} != {} {{ return {code}; }}\n", s.name, s.n)),
        }
    }
    out.push_str("    return 0;\n}\n");
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rewrite must be accepted by the oracle and give `r = 0` with the
    /// same statics, for every shape of `main`.
    fn assert_faithful(src: &str) {
        let p = nib_semantics::check(src).expect("original accepted");
        let nib_semantics::Outcome::Finished { statics, .. } = nib_semantics::run(&p, nib_semantics::DEFAULT_FUEL) else {
            panic!("did not finish")
        };
        let nib_semantics::Outcome::Finished { r: want, .. } = nib_semantics::run(&p, nib_semantics::DEFAULT_FUEL) else {
            panic!("did not finish")
        };
        let sv: Vec<StaticValue> = p
            .statics()
            .into_iter()
            .map(|(n, ty)| StaticValue { name: n.into(), ty, n: statics[n].n })
            .collect();
        let void = main_is_void(src);
        let rewritten = with_static_check(src, &sv, (!void).then_some(want.n)).expect("rewritable");
        let q = nib_semantics::check(&rewritten).unwrap_or_else(|e| panic!("rewrite refused: {e}\n{rewritten}"));
        match nib_semantics::run(&q, nib_semantics::DEFAULT_FUEL) {
            nib_semantics::Outcome::Finished { r, statics: s2 } => {
                assert_eq!(r.n, 0, "{rewritten}");
                assert_eq!(statics, s2, "{rewritten}");
            }
            _ => panic!("rewrite did not finish"),
        }
    }

    #[test]
    fn faithful_for_every_main_shape() {
        assert_faithful("static c: u8 = 3; fn main() { c = 9; }");
        assert_faithful("static c: u8 = 3; fn main() -> u8 { c = 9; return c; }");
        assert_faithful("static c: u4 = 3; fn main() -> u4 { c = c +% 15; return c; }");
        assert_faithful("static d: bcd = 8; fn main() -> bcd { d = d + 5; return d; }");
        assert_faithful("static f: bool = false; fn main() -> bool { f = 1 < 2; return f; }");
        assert_faithful("static f: bool = true; fn main() -> bool { f = 2 < 1; return f; }");
        assert_faithful(
            "static c: u8 = 0; fn bump() -> u8 { c = c + 1; return c; } \
             fn main() -> u8 { if bump() == 1 { return bump() + bump(); } return 0; }",
        );
        // A local that hides a static does not disturb the comparison.
        assert_faithful("static s: u8 = 5; fn main() -> u8 { let s: u8 = 1; return s; }");
        // Several returns, nested, and a `// return` inside a comment.
        assert_faithful(
            "static c: u8 = 0; // return 99;\nfn main() -> u8 { for i: u8 in 0..5 { c = c + 1; if i == 2 { return c; } } return 7; }",
        );
    }

    #[test]
    fn reserved_names_and_missing_main_are_refused() {
        assert!(with_static_check("fn nibc_obs() { } fn main() { }", &[], None).is_none());
        assert!(with_static_check("fn answer() -> u8 { return 1; }", &[], None).is_none());
    }

    #[test]
    fn main_shape_helpers() {
        assert_eq!(main_return_type("fn main() -> u4 { return 1; }").as_deref(), Some("u4"));
        assert_eq!(main_return_type("fn main() { }"), None);
        assert!(main_is_void("fn main() { }"));
        assert!(!main_is_void("fn main() -> u8 { return 1; }"));
    }
}
