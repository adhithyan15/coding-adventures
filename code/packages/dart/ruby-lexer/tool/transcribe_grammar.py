#!/usr/bin/env python3
"""Transcribe Rust compiled TokenGrammar literals (_grammar.rs) to Dart.

Usage: transcribe_grammar.py <rust-src-dir> <dart-package-dir>

Reads <rust-src-dir>/_grammar.rs, writes
<dart-package-dir>/lib/src/grammar_data.dart plus a canonical string dump
<dart-package-dir>/tool/grammar_data.json extracted from the Rust source
(the Dart probe in tool/verify_grammar.dart emits the same shape from
the generated file; the two must be byte-identical).

Raw strings transfer byte-exactly (placeholders + json escaping, which
is valid Dart in all cases). Fails loudly on any unrecognized shape.

After regenerating, run `dart format lib/src/grammar_data.dart`: the
emitter's indentation is not `dart format`-clean and the package BUILD
checks formatting.
"""

import json
import os
import re
import sys

FIELD_MAP = {
    "is_regex": "isRegex",
    "line_number": "lineNumber",
    "on_tokens": "onTokens",
    "on_value": "onValue",
    "in_mode": "inMode",
    "skip_definitions": "skipDefinitions",
    "reserved_keywords": "reservedKeywords",
    "error_definitions": "errorDefinitions",
    "case_sensitive": "caseSensitive",
    "case_insensitive": "caseInsensitive",
    "context_keywords": "contextKeywords",
    "soft_keywords": "softKeywords",
    "layout_keywords": "layoutKeywords",
    "start_mode": "startMode",
    "escapes": "escapeMode",
}

# module hex -> Dart builder suffix
MODULES = {
    "de83753fe14a": "De83753fe14a",
    "b97b1876db2c": "B97b1876db2c",
    "86cca85d8ca4": "86cca85d8ca4",
}


def main():
    rust_src = sys.argv[1].rstrip("/")
    dart_pkg = sys.argv[2].rstrip("/")
    src = open(rust_src + "/_grammar.rs").read()

    # 0. Only single-# raw strings exist.
    assert "r##" not in src

    # 1. Extract raw strings to placeholders.
    raws = []

    def stash_raw(m):
        raws.append(m.group(1))
        return "\x00%d\x00" % (len(raws) - 1)

    src = re.sub(r'r#"((?:[^"]|"(?!#))*)"#', stash_raw, src)
    assert 'r#"' not in src

    # 1b. Drop the hand-written header (dispatch fns are hand-ported).
    src = src[src.index("mod g_") :]

    # 2. Strip module-use paths; map enum paths.
    src = src.replace("grammar_tools::token_grammar::", "")
    assert "grammar_tools" not in src
    src = re.sub(
        r"\b(TokenGuard|TransitionCondition)::(\w+)",
        lambda m: "%s.%s%s" % (m.group(1), m.group(2)[0].lower(), m.group(2)[1:]),
        src,
    )
    src = re.sub(r"\bTransitionAction::SetMode\b", "SetMode", src)
    src = re.sub(r"\bTransitionAction::Refuse\b", "RefuseToken()", src)
    assert "TransitionAction::" not in src

    # 3. Drop default guards (Dart default is none).
    n_default = len(re.findall(r"guard: Default::default\(\),", src))
    src = re.sub(r"\s*guard: Default::default\(\),\n", "\n", src)
    assert n_default == 237, n_default
    assert "Default::default()" not in src

    # 4. Drop .to_string().
    assert src.count(".to_string()") > 1000
    src = src.replace(".to_string()", "")

    # 5. Some(x) -> x (args are placeholders only).
    def some_repl(m):
        inner = m.group(1)
        assert re.fullmatch(r"\x00\d+\x00", inner), inner
        return inner

    src = re.sub(r"Some\(([^()]*)\)", some_repl, src)
    assert "Some(" not in src

    # 6. None -> null.
    src = re.sub(r"\bNone\b", "null", src)

    # 7. vec![ -> [
    src = src.replace("vec![", "[")

    # 8. Groups blocks -> map entries.
    inserts = {}
    for m in re.finditer(r"__map\.insert\((\x00\d+\x00), (__g_\w+)\);", src):
        inserts[m.group(2)] = m.group(1)
    # Same-named vars across modules must share identical key content.
    by_var = {}
    for m in re.finditer(r"__map\.insert\((\x00(\d+)\x00), (__g_\w+)\);", src):
        by_var.setdefault(m.group(3), set()).add(raws[int(m.group(2))])
    assert all(len(v) == 1 for v in by_var.values()), by_var
    assert len(re.findall(r"let mut __g_\w+ =", src)) == 8
    src = re.sub(
        r"\n[ \t]*let mut __map: HashMap<String, PatternGroup> = HashMap::new\(\);",
        "",
        src,
    )
    src = re.sub(r"\n[ \t]*__map\.insert\([^\n]*\n", "\n", src)
    src = re.sub(r"\n([ \t]*)__map\n", "\n", src)

    def group_repl(m):
        var = m.group(1)
        assert var in inserts, var
        return "'KEY_%s': PatternGroup(" % var

    src = re.sub(r"let mut (__g_\w+) = PatternGroup \{", group_repl, src)
    assert "let mut __g_" not in src
    for var, key in inserts.items():
        src = src.replace("'KEY_%s'" % var, key)
    n_close = src.count("] };")
    assert n_close == 8, n_close
    src = src.replace("] };", "]),")

    # 9. Field renames.
    for rust, dart in FIELD_MAP.items():
        src = re.sub(r"\b%s\b" % rust, dart, src)

    # 10. Struct braces for non-nested literals.
    src = _rewrite_structs(src, {"TokenDefinition", "ModeTransition"})

    # 11. Module wrappers -> builder functions.
    mods = re.findall(r"mod (g_[0-9a-f]+) \{", src)
    assert sorted(mods) == sorted("g_" + h for h in MODULES), mods
    rendered = []
    json_strings_in_order = []
    for mod in mods:
        expr = _extract_module(src, mod)
        for m in re.finditer(r"\x00(\d+)\x00", expr):
            json_strings_in_order.append(raws[int(m.group(1))])

        def dart_str(m):
            # JSON escaping is valid Dart, except `$` must be escaped
            # (Dart interpolation) since these strings never interpolate.
            return json.dumps(
                raws[int(m.group(1))], ensure_ascii=False
            ).replace("$", "\\$")

        expr = re.sub(r"\x00(\d+)\x00", dart_str, expr)
        rendered.append((mod, expr))
    assert all("\x00" not in b for _, b in rendered)

    header = """// Auto-generated from rust ruby-lexer _grammar.rs - DO NOT EDIT.
// Regenerate with: python3 tool/transcribe_grammar.py <rust-src-dir> <dart-package-dir>
//
// Mirrors the reference compiled TokenGrammar values (3 distinct grammars
// across 5 releases). Byte-verified against the reference by
// `tool/verify_grammar.dart`.
library;

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

/// Releases that have a grammar, in inventory (date) order.
const List<String> supportedReleases = [
  '0.49',
  '0.50',
  '3.3.5',
  '3.3.6',
  '3.3.7',
];

/// The TokenGrammar of exactly [release], or null. There is no default
/// and no nearest-release fallback.
TokenGrammar? tokenGrammarForRelease(String release) {
  switch (release) {
    case '0.49':
      return _tokenGrammarDe83753fe14a();
    case '0.50':
      return _tokenGrammarB97b1876db2c();
    case '3.3.5':
    case '3.3.6':
    case '3.3.7':
      return _tokenGrammar86cca85d8ca4();
    default:
      return null;
  }
}

/// The class (module name) of each release, for tests and tooling.
String? grammarClassForRelease(String release) {
  switch (release) {
    case '0.49':
      return 'g_de83753fe14a';
    case '0.50':
      return 'g_b97b1876db2c';
    case '3.3.5':
    case '3.3.6':
    case '3.3.7':
      return 'g_86cca85d8ca4';
    default:
      return null;
  }
}

"""
    out = [header]
    for modname, body in rendered:
        suffix = MODULES[modname[2:]]
        out.append(
            "TokenGrammar _tokenGrammar%s() {\n  return %s;\n}\n\n"
            % (suffix, body.rstrip())
        )
    os.makedirs(dart_pkg + "/tool", exist_ok=True)
    open(dart_pkg + "/lib/src/grammar_data.dart", "w").write("".join(out))
    open(dart_pkg + "/tool/grammar_data.json", "w").write(
        json.dumps(json_strings_in_order, ensure_ascii=False)
    )
    print("raw strings:", len(raws), "modules:", mods)


def _rewrite_structs(src, types):
    """Rewrite `Type {` -> `Type(` with matching closers (no nesting)."""
    out = []
    i = 0
    n = len(src)
    pat = re.compile(r"(TokenDefinition|ModeTransition) \{")
    while i < n:
        m = pat.match(src, i)
        if not m:
            out.append(src[i])
            i += 1
            continue
        depth = 0
        j = m.end() - 1
        maxdepth = 0
        while True:
            if src[j] == "{":
                depth += 1
                maxdepth = max(maxdepth, depth)
            elif src[j] == "}":
                depth -= 1
                if depth == 0:
                    break
            j += 1
        assert maxdepth == 1, src[i : i + 120]
        out.append(m.group(1))
        out.append("(")
        out.append(src[m.end() : j])
        out.append(")")
        i = j + 1
    return "".join(out)


def _extract_module(src, modname):
    """Extract one module's TokenGrammar literal as a Dart expression."""
    start = src.index("mod %s {" % modname)
    fn = src.index("pub fn token_grammar() -> TokenGrammar {", start)
    fn_end = src.index("\n", fn)
    lit = src.index("TokenGrammar {", fn_end)
    assert src[lit - 9 : lit] == "\n        ", src[lit - 12 : lit + 20]
    depth = 0
    j = src.index("{", lit)
    k = j
    while True:
        if src[k] == "{":
            depth += 1
        elif src[k] == "}":
            depth -= 1
            if depth == 0:
                break
        k += 1
    inner = src[j + 1 : k]
    return "TokenGrammar(" + inner + ")"


if __name__ == "__main__":
    main()
