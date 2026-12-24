"""Tests for the grammar-tools CLI program."""

from __future__ import annotations

import os
import sys
import tempfile
from pathlib import Path

# Allow importing main.py from the parent directory.
sys.path.insert(0, str(Path(__file__).parent.parent))

from main import (
    ROOT,
    compile_grammar_command,
    compile_tokens_command,
    dispatch,
    validate_command,
    validate_grammar_only,
    validate_tokens_only,
)

GRAMMARS_DIR = ROOT / "code" / "grammars"


# ---------------------------------------------------------------------------
# validate_command
# ---------------------------------------------------------------------------


class TestValidateCommand:
    def test_succeeds_on_json_pair(self) -> None:
        tokens = GRAMMARS_DIR / "json" / "json.tokens"
        grammar = GRAMMARS_DIR / "json" / "json.grammar"
        if tokens.exists() and grammar.exists():
            assert validate_command(str(tokens), str(grammar)) == 0

    def test_succeeds_on_lisp_pair(self) -> None:
        tokens = GRAMMARS_DIR / "lisp" / "lisp.tokens"
        grammar = GRAMMARS_DIR / "lisp" / "lisp.grammar"
        if tokens.exists() and grammar.exists():
            assert validate_command(str(tokens), str(grammar)) == 0

    def test_returns_1_on_missing_tokens(self) -> None:
        assert validate_command("/nonexistent/x.tokens", "any.grammar") == 1

    def test_returns_1_on_missing_grammar(self) -> None:
        tokens = GRAMMARS_DIR / "json" / "json.tokens"
        if tokens.exists():
            assert validate_command(str(tokens), "/nonexistent/x.grammar") == 1


# ---------------------------------------------------------------------------
# validate_tokens_only
# ---------------------------------------------------------------------------


class TestValidateTokensOnly:
    def test_succeeds_on_json_tokens(self) -> None:
        tokens = GRAMMARS_DIR / "json" / "json.tokens"
        if tokens.exists():
            assert validate_tokens_only(str(tokens)) == 0

    def test_succeeds_on_python_tokens(self) -> None:
        tokens = GRAMMARS_DIR / "python" / "python.tokens"
        if tokens.exists():
            assert validate_tokens_only(str(tokens)) == 0

    def test_returns_1_on_missing_file(self) -> None:
        assert validate_tokens_only("/nonexistent/x.tokens") == 1

    def test_bad_content_does_not_crash(self) -> None:
        with tempfile.NamedTemporaryFile(
            suffix=".tokens", mode="w", delete=False
        ) as f:
            f.write("BAD =\n")
            path = f.name
        try:
            result = validate_tokens_only(path)
            assert result in (0, 1)
        finally:
            os.unlink(path)


# ---------------------------------------------------------------------------
# validate_grammar_only
# ---------------------------------------------------------------------------


class TestValidateGrammarOnly:
    def test_succeeds_on_json_grammar(self) -> None:
        grammar = GRAMMARS_DIR / "json" / "json.grammar"
        if grammar.exists():
            assert validate_grammar_only(str(grammar)) == 0

    def test_returns_1_on_missing_file(self) -> None:
        assert validate_grammar_only("/nonexistent/x.grammar") == 1


# ---------------------------------------------------------------------------
# dispatch
# ---------------------------------------------------------------------------


class TestDispatch:
    def test_unknown_command_returns_2(self) -> None:
        assert dispatch("unknown", []) == 2

    def test_validate_wrong_file_count_returns_2(self) -> None:
        assert dispatch("validate", ["only-one.tokens"]) == 2

    def test_validate_tokens_no_files_returns_2(self) -> None:
        assert dispatch("validate-tokens", []) == 2

    def test_validate_grammar_no_files_returns_2(self) -> None:
        assert dispatch("validate-grammar", []) == 2

    def test_validate_dispatches_correctly(self) -> None:
        tokens = GRAMMARS_DIR / "json" / "json.tokens"
        grammar = GRAMMARS_DIR / "json" / "json.grammar"
        if tokens.exists() and grammar.exists():
            assert dispatch("validate", [str(tokens), str(grammar)]) == 0

    def test_validate_tokens_dispatches_correctly(self) -> None:
        tokens = GRAMMARS_DIR / "json" / "json.tokens"
        if tokens.exists():
            assert dispatch("validate-tokens", [str(tokens)]) == 0

    def test_validate_grammar_dispatches_correctly(self) -> None:
        grammar = GRAMMARS_DIR / "json" / "json.grammar"
        if grammar.exists():
            assert dispatch("validate-grammar", [str(grammar)]) == 0

    def test_compile_tokens_no_files_returns_2(self) -> None:
        assert dispatch("compile-tokens", []) == 2

    def test_compile_grammar_no_files_returns_2(self) -> None:
        assert dispatch("compile-grammar", []) == 2

    def test_compile_tokens_dispatches_correctly(self) -> None:
        tokens = GRAMMARS_DIR / "json" / "json.tokens"
        if tokens.exists():
            assert dispatch("compile-tokens", [str(tokens)]) == 0

    def test_compile_grammar_dispatches_correctly(self) -> None:
        grammar = GRAMMARS_DIR / "json" / "json.grammar"
        if grammar.exists():
            assert dispatch("compile-grammar", [str(grammar)]) == 0

    def test_compile_grammar_without_force_fails_on_validation_errors(self) -> None:
        grammar = GRAMMARS_DIR / "csharp" / "csharp12.0.grammar"
        if grammar.exists():
            assert dispatch("compile-grammar", [str(grammar)]) == 1

    def test_compile_grammar_with_force_succeeds_on_same_grammar(self) -> None:
        grammar = GRAMMARS_DIR / "csharp" / "csharp12.0.grammar"
        if grammar.exists():
            assert dispatch("compile-grammar", [str(grammar)], None, True) == 0


# ---------------------------------------------------------------------------
# compile_tokens_command
# ---------------------------------------------------------------------------


class TestCompileTokensCommand:
    def test_returns_0_on_valid_tokens(self) -> None:
        tokens = GRAMMARS_DIR / "json" / "json.tokens"
        if tokens.exists():
            assert compile_tokens_command(str(tokens), None) == 0

    def test_returns_1_on_missing_file(self) -> None:
        assert compile_tokens_command("/nonexistent/x.tokens", None) == 1

    def test_writes_output_file_when_path_given(self) -> None:
        tokens = GRAMMARS_DIR / "json" / "json.tokens"
        if not tokens.exists():
            return
        with tempfile.NamedTemporaryFile(
            suffix=".py", mode="w", delete=False
        ) as f:
            out_path = f.name
        try:
            result = compile_tokens_command(str(tokens), out_path)
            assert result == 0
            content = Path(out_path).read_text()
            assert "TOKEN_GRAMMAR" in content
            assert "TokenGrammar" in content
            assert "DO NOT EDIT" in content
        finally:
            os.unlink(out_path)

    def test_generated_code_is_executable(self) -> None:
        """The generated Python code can be exec'd without errors."""
        tokens = GRAMMARS_DIR / "json" / "json.tokens"
        if not tokens.exists():
            return
        with tempfile.NamedTemporaryFile(
            suffix=".py", mode="w", delete=False
        ) as f:
            out_path = f.name
        try:
            assert compile_tokens_command(str(tokens), out_path) == 0
            code = Path(out_path).read_text()
            namespace: dict = {}
            exec(code, namespace)  # noqa: S102
            assert "TOKEN_GRAMMAR" in namespace
        finally:
            os.unlink(out_path)


# ---------------------------------------------------------------------------
# compile_grammar_command
# ---------------------------------------------------------------------------


class TestCompileGrammarCommand:
    def test_returns_0_on_valid_grammar(self) -> None:
        grammar = GRAMMARS_DIR / "json" / "json.grammar"
        if grammar.exists():
            assert compile_grammar_command(str(grammar), None) == 0

    def test_returns_1_on_missing_file(self) -> None:
        assert compile_grammar_command("/nonexistent/x.grammar", None) == 1

    def test_returns_1_without_force_when_grammar_has_validation_error(self) -> None:
        # csharp*.grammar has a known pre-existing "unreachable rule"
        # validation error.
        grammar = GRAMMARS_DIR / "csharp" / "csharp12.0.grammar"
        if grammar.exists():
            assert compile_grammar_command(str(grammar), None) == 1

    def test_returns_0_with_force_despite_validation_error(self) -> None:
        grammar = GRAMMARS_DIR / "csharp" / "csharp12.0.grammar"
        if not grammar.exists():
            return
        with tempfile.NamedTemporaryFile(
            suffix=".py", mode="w", delete=False
        ) as f:
            out_path = f.name
        try:
            result = compile_grammar_command(str(grammar), out_path, True)
            assert result == 0
            content = Path(out_path).read_text()
            assert "PARSER_GRAMMAR" in content
            assert "DO NOT EDIT" in content
        finally:
            os.unlink(out_path)

    def test_writes_output_file_when_path_given(self) -> None:
        grammar = GRAMMARS_DIR / "json" / "json.grammar"
        if not grammar.exists():
            return
        with tempfile.NamedTemporaryFile(
            suffix=".py", mode="w", delete=False
        ) as f:
            out_path = f.name
        try:
            result = compile_grammar_command(str(grammar), out_path)
            assert result == 0
            content = Path(out_path).read_text()
            assert "PARSER_GRAMMAR" in content
            assert "ParserGrammar" in content
            assert "DO NOT EDIT" in content
        finally:
            os.unlink(out_path)

    def test_generated_code_is_executable(self) -> None:
        """The generated Python code can be exec'd without errors."""
        grammar = GRAMMARS_DIR / "json" / "json.grammar"
        if not grammar.exists():
            return
        with tempfile.NamedTemporaryFile(
            suffix=".py", mode="w", delete=False
        ) as f:
            out_path = f.name
        try:
            assert compile_grammar_command(str(grammar), out_path) == 0
            code = Path(out_path).read_text()
            namespace: dict = {}
            exec(code, namespace)  # noqa: S102
            assert "PARSER_GRAMMAR" in namespace
        finally:
            os.unlink(out_path)


# ---------------------------------------------------------------------------
# F12 phase 2: `relex:` sections (issue #21952)
# ---------------------------------------------------------------------------
#
# The commands read `relex:` sections through the grammar-tools library:
# `validate` checks each rule against the token grammar (cross-validation),
# and `compile-grammar` carries the rules into the generated module. Python
# has no Twig command, so there is nothing to refuse (the Go program's
# `compile-grammar-twig` refuses a grammar with the section).

_RELEX_TOKENS = """NAME = /[a-z]+/
REGEX = /\\/[^\\/\\n]+\\//
SLASH = /\\//
skip:
  WS = /[ \\t]+/
group div:
  SLASH = /\\//
"""


def _write_pair(grammar_text: str) -> tuple[str, str]:
    folder = Path(tempfile.mkdtemp())
    tokens = folder / "toy.tokens"
    grammar = folder / "toy.grammar"
    tokens.write_text(_RELEX_TOKENS)
    grammar.write_text(grammar_text)
    return str(tokens), str(grammar)


class TestRelexSections:
    def test_validate_accepts_a_relex_section(self) -> None:
        tokens, grammar = _write_pair(
            "relex:\n  SLASH from REGEX in mode div\n\n"
            "expr = NAME { SLASH NAME } [ REGEX ] ;\n"
        )
        assert validate_command(tokens, grammar) == 0
        assert validate_grammar_only(grammar) == 0

    def test_validate_reports_a_rule_naming_an_undefined_token(self) -> None:
        tokens, grammar = _write_pair(
            "relex:\n  SLASH from NOPE in mode div\n\nexpr = NAME { SLASH NAME } ;\n"
        )
        assert validate_command(tokens, grammar) == 1

    def test_validate_reports_an_unknown_mode(self) -> None:
        tokens, grammar = _write_pair(
            "relex:\n  SLASH from REGEX in mode nope\n\n"
            "expr = NAME { SLASH NAME } [ REGEX ] ;\n"
        )
        assert validate_command(tokens, grammar) == 1

    def test_a_malformed_section_is_a_parse_error(self) -> None:
        tokens, grammar = _write_pair("relex:\n  SLASH REGEX div\n\nexpr = NAME ;\n")
        assert validate_command(tokens, grammar) == 1
        assert compile_grammar_command(grammar, None) == 1

    def test_compile_grammar_carries_the_rules(self) -> None:
        _, grammar = _write_pair(
            "relex:\n  SLASH from REGEX in mode div\n\n"
            "expr = NAME { SLASH NAME } [ REGEX ] ;\n"
        )
        out = Path(tempfile.mkdtemp()) / "toy_grammar.py"
        assert compile_grammar_command(grammar, str(out)) == 0
        namespace: dict = {}
        exec(out.read_text(), namespace)  # noqa: S102
        relex = namespace["PARSER_GRAMMAR"].relex
        assert [(r.target, r.sources, r.mode) for r in relex] == [
            ("SLASH", ("REGEX",), "div")
        ]
