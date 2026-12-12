"""Tests for shared Prolog operator and directive model objects."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from logic_engine import atom, logic_list, program, relation, solve_all, term, var

from prolog_core import (
    __version__,
    apply_op_directive,
    apply_predicate_directive,
    dialect_profile,
    directive,
    empty_operator_table,
    empty_predicate_registry,
    expand_dcg_clause,
    expand_dcg_phrase,
    goal_expansion_from_directive,
    iso_operator_table,
    known_dialect_profiles,
    loader_dialect_profiles,
    module_import_from_directive,
    module_spec_from_directive,
    swi_operator_table,
    term_expansion_from_directive,
)


class TestVersion:
    """Verify the package is importable and versioned."""

    def test_version_exists(self) -> None:
        assert __version__ == "0.1.0"


class TestOperatorTable:
    """Operator tables should support define, lookup, and dialect defaults."""

    def test_define_and_remove_operator(self) -> None:
        table = empty_operator_table().define(500, "yfx", "+", "-")

        assert table.get("+", "yfx") is not None
        assert table.get("-", "yfx") is not None

        removed = table.define(0, "yfx", "+")

        assert removed.get("+", "yfx") is None
        assert removed.get("-", "yfx") is not None

    def test_iso_and_swi_defaults_differ(self) -> None:
        iso = iso_operator_table()
        swi = swi_operator_table()

        assert iso.get(":-", "xfx") is not None
        assert iso.get("==", "xfx") is not None
        assert iso.get("\\==", "xfx") is not None
        assert iso.get("=@=", "xfx") is not None
        assert iso.get("\\=@=", "xfx") is not None
        assert iso.get("@<", "xfx") is not None
        assert iso.get("@=<", "xfx") is not None
        assert iso.get("@>", "xfx") is not None
        assert iso.get("@>=", "xfx") is not None
        assert iso.get(":", "xfy") is None
        assert swi.get(":", "xfy") is not None
        assert iso.get("#=", "xfx") is None
        assert swi.get("#=", "xfx") is not None
        assert swi.get("in", "xfx") is not None
        assert swi.get("ins", "xfx") is not None
        assert swi.get("..", "xfx") is not None
        assert swi.get("#<==>", "xfy") is not None
        assert swi.get("#==>", "xfy") is not None
        assert swi.get("#\\/", "yfx") is not None
        assert swi.get("#/\\", "yfx") is not None
        assert swi.get("#\\", "fy") is not None

    def test_apply_op_directive_adds_and_removes_operator(self) -> None:
        table = empty_operator_table()

        with_operator = apply_op_directive(table, term("op", 500, "yfx", "++"))
        removed = apply_op_directive(with_operator, term("op", 0, "yfx", "++"))

        assert with_operator.get("++", "yfx") is not None
        assert removed.get("++", "yfx") is None

    def test_apply_op_directive_accepts_lists_of_names(self) -> None:
        updated = apply_op_directive(
            empty_operator_table(),
            term("op", 400, "yfx", term(".", "+", term(".", "-", "[]"))),
        )

        assert updated.get("+", "yfx") is not None
        assert updated.get("-", "yfx") is not None

    def test_apply_op_directive_rejects_invalid_arguments(self) -> None:
        with _raises(TypeError, match="associativity must be an atom"):
            apply_op_directive(empty_operator_table(), term("op", 500, 1, "++"))

        with _raises(TypeError, match="contain atoms"):
            apply_op_directive(
                empty_operator_table(),
                term("op", 500, "yfx", term(".", 1, "[]")),
            )


class TestDialectProfiles:
    """Dialect profiles should make frontend policy explicit and data-driven."""

    def test_profiles_track_current_and_future_dialects(self) -> None:
        profiles = {profile.name: profile for profile in known_dialect_profiles()}

        assert {"iso", "swi", "gnu", "scryer", "trealla", "xsb", "yap", "ciao"} <= (
            profiles.keys()
        )
        assert profiles["iso"].token_grammar == "prolog/iso.tokens"
        assert profiles["swi"].parser_grammar == "prolog/swi.grammar"
        assert profiles["gnu"].supports_loader is False
        assert profiles["swi"].supports_modules is True
        assert profiles["iso"].supports_modules is False

    def test_profile_aliases_and_operator_tables(self) -> None:
        assert dialect_profile("swipl").name == "swi"
        assert dialect_profile("iso_core").name == "iso"
        assert dialect_profile("swi").operator_table().get("#=", "xfx") is not None
        assert dialect_profile("iso").operator_table().get("#=", "xfx") is None

    def test_loader_profiles_only_include_implemented_routes(self) -> None:
        assert [profile.name for profile in loader_dialect_profiles()] == [
            "iso",
            "swi",
        ]

    def test_unknown_profile_reports_known_dialects(self) -> None:
        with _raises(ValueError, match="known dialects"):
            dialect_profile("mercury")


class TestDirective:
    """Directive helpers should retain both goal and term views."""

    def test_directive_carries_goal_term_and_relation(self) -> None:
        main = relation("initialization", 1)("main")
        parsed = directive(main, {"X": var("X")})

        assert str(parsed.term) == "initialization(main)"
        assert parsed.relation is not None
        assert str(parsed.relation) == "initialization/1"
        assert "X" in parsed.variables


class TestPredicateRegistry:
    """Predicate directive helpers should preserve frontend predicate metadata."""

    def test_apply_predicate_directive_tracks_properties_and_initialization(
        self,
    ) -> None:
        registry = empty_predicate_registry()
        registry = apply_predicate_directive(
            registry,
            directive(relation("dynamic", 1)(term("/", "parent", 2))),
        )
        registry = apply_predicate_directive(
            registry,
            directive(
                relation("multifile", 1)(
                    term(
                        ".",
                        term("/", "parent", 2),
                        term(".", term("/", "helper", 1), "[]"),
                    ),
                ),
            ),
        )
        registry = apply_predicate_directive(
            registry,
            directive(relation("initialization", 1)("main")),
        )

        parent = registry.get("parent", 2)
        helper = registry.get("helper", 1)

        assert parent is not None
        assert helper is not None
        assert parent.dynamic is True
        assert parent.multifile is True
        assert helper.multifile is True
        assert registry.initialization_directives[0].term == term(
            "initialization",
            "main",
        )

    def test_apply_predicate_directive_tracks_term_and_goal_expansions(
        self,
    ) -> None:
        registry = empty_predicate_registry()
        registry = apply_predicate_directive(
            registry,
            directive(
                relation("term_expansion", 2)(
                    term("edge", "X", "Y"),
                    term("link", "X", "Y"),
                ),
            ),
        )
        registry = apply_predicate_directive(
            registry,
            directive(relation("goal_expansion", 2)("run", "main")),
        )

        assert registry.term_expansions[0].pattern == term("edge", "X", "Y")
        assert registry.term_expansions[0].expansion == term("link", "X", "Y")
        assert registry.goal_expansions[0].pattern == atom("run")
        assert registry.goal_expansions[0].expansion == atom("main")

    def test_apply_predicate_directive_rejects_invalid_predicate_indicators(
        self,
    ) -> None:
        with _raises(TypeError, match="predicate indicator or proper list"):
            apply_predicate_directive(
                empty_predicate_registry(),
                directive(relation("dynamic", 1)("parent")),
            )

        with _raises(TypeError, match="contain predicate indicators"):
            apply_predicate_directive(
                empty_predicate_registry(),
                directive(
                    relation("dynamic", 1)(
                        term(".", term("/", "parent", 2), term(".", "oops", "[]")),
                    ),
                ),
            )


class TestDcgExpansion:
    """DCG helpers should lower grammar rules into ordinary executable clauses."""

    def test_expand_dcg_clause_supports_terminals(self) -> None:
        clause = expand_dcg_clause(
            term("letters"),
            term(",", logic_list(["a"]), logic_list(["b"])),
        )
        input_var = var("Input")

        assert solve_all(
            program(clause),
            input_var,
            relation("letters", 2)(input_var, atom("[]")),
        ) == [logic_list(["a", "b"])]

    def test_expand_dcg_clause_supports_braced_goals_and_disjunction(self) -> None:
        symbol = var("Symbol")
        clause = expand_dcg_clause(
            term("pick", symbol),
            term(
                ",",
                term(
                    "{}",
                    term(";", term("=", symbol, "a"), term("=", symbol, "b")),
                ),
                logic_list([symbol]),
            ),
        )
        result_var = var("Result")

        assert solve_all(
            program(clause),
            result_var,
            relation("pick", 3)(result_var, logic_list(["b"]), atom("[]")),
        ) == [atom("b")]

    def test_expand_dcg_phrase_appends_state_arguments(self) -> None:
        assert expand_dcg_phrase(term("letters"), logic_list(["a", "b"])) == term(
            "letters",
            logic_list(["a", "b"]),
            atom("[]"),
        )

        assert expand_dcg_phrase(
            term("letters"),
            logic_list(["a"]),
            logic_list(["b"]),
        ) == term("letters", logic_list(["a"]), logic_list(["b"]))


class TestModules:
    """Module and import directive helpers should preserve shared metadata."""

    def test_module_spec_from_directive_parses_exports(self) -> None:
        parsed = module_spec_from_directive(
            directive(
                relation("module", 2)(
                    "family",
                    term(
                        ".",
                        term("/", "parent", 2),
                        term(
                            ".",
                            term("op", 500, "yfx", "++"),
                            term(".", term("/", "ancestor", 2), "[]"),
                        ),
                    ),
                ),
            ),
        )

        assert parsed is not None
        assert parsed.name.name == "family"
        assert [str(export) for export in parsed.exports] == ["parent/2", "ancestor/2"]
        assert str(parsed.exported_operators[0].symbol) == "++"

    def test_module_import_from_directive_parses_import_lists(self) -> None:
        parsed = module_import_from_directive(
            directive(
                relation("use_module", 2)(
                    "family",
                    term(".", term("/", "ancestor", 2), "[]"),
                ),
            ),
        )

        assert parsed is not None
        assert parsed.module_name.name == "family"
        assert parsed.import_all is False
        assert [str(imported) for imported in parsed.imports] == ["ancestor/2"]

    def test_module_import_from_directive_supports_import_all(self) -> None:
        parsed = module_import_from_directive(
            directive(relation("use_module", 1)("family")),
        )

        assert parsed is not None
        assert parsed.module_name.name == "family"
        assert parsed.import_all is True

    def test_module_spec_rejects_invalid_exports(self) -> None:
        with _raises(TypeError, match="export lists may only contain"):
            module_spec_from_directive(
                directive(
                    relation("module", 2)(
                        "family",
                        term(".", "oops", "[]"),
                    ),
                ),
            )


class TestExpansions:
    """Expansion helpers should retain structured pattern/replacement terms."""

    def test_term_expansion_from_directive_parses_pattern_and_replacement(self) -> None:
        parsed = term_expansion_from_directive(
            directive(
                relation("term_expansion", 2)(
                    term("edge", "X", "Y"),
                    term("link", "X", "Y"),
                ),
                {"X": var("X"), "Y": var("Y")},
            ),
        )

        assert parsed is not None
        assert parsed.pattern == term("edge", "X", "Y")
        assert parsed.expansion == term("link", "X", "Y")
        assert sorted(parsed.variables) == ["X", "Y"]

    def test_goal_expansion_from_directive_parses_pattern_and_replacement(self) -> None:
        parsed = goal_expansion_from_directive(
            directive(
                relation("goal_expansion", 2)(
                    term("once", "Goal"),
                    term("call", "Goal"),
                ),
                {"Goal": var("Goal")},
            ),
        )

        assert parsed is not None
        assert parsed.pattern == term("once", "Goal")
        assert parsed.expansion == term("call", "Goal")

    def test_term_expansion_from_directive_rejects_wrong_arity(self) -> None:
        with _raises(ValueError, match=r"term_expansion/2 directives require"):
            term_expansion_from_directive(
                directive(relation("term_expansion", 1)("edge")),
            )


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all prolog-core tests into a deterministic ``Suite``."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("Test") and isinstance(obj, type):
            for method_name, member in obj.__dict__.items():
                if method_name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, m: str = method_name) -> None:
                        getattr(cls(), m)()

                    suite.add(f"{obj.__name__}.{method_name}", _wrap(_call))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
