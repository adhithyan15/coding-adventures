"""Tests for parsed-source loading and explicit initialization execution."""

from __future__ import annotations

import inspect
import io
import os
import re
import tempfile
from collections.abc import Callable, Iterable, Iterator
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from pathlib import Path
from types import SimpleNamespace
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from logic_engine import (
    Atom,
    Compound,
    ConjExpr,
    DisjExpr,
    FreshExpr,
    LogicVar,
    Number,
    RelationCall,
    State,
    atom,
    conj,
    disj,
    eq,
    fact,
    fresh,
    logic_list,
    num,
    program,
    reify,
    relation,
    solve_all,
    solve_from,
    solve_n,
    string,
    term,
    visible_clauses_for,
)
from swi_prolog_parser import parse_swi_query

from prolog_loader import (
    LoadedPrologProject,
    PrologExpansionError,
    PrologInitializationError,
    SourceResolver,
    __version__,
    adapt_prolog_goal,
    link_loaded_prolog_sources,
    load_iso_prolog_source,
    load_prolog_file,
    load_prolog_project,
    load_prolog_project_from_files,
    load_prolog_source,
    load_swi_prolog_file,
    load_swi_prolog_project,
    load_swi_prolog_project_from_files,
    load_swi_prolog_source,
    rewrite_loaded_prolog_query,
    run_initialization_goals,
    run_prolog_initialization_goals,
)


class _CaptureFixture:
    """Minimal stdout/stderr capture helper replacing ``pytest.CaptureFixture``."""

    def __init__(self, out_buf: io.StringIO, err_buf: io.StringIO) -> None:
        self._out = out_buf
        self._err = err_buf

    def readouterr(self) -> SimpleNamespace:
        out = self._out.getvalue()
        err = self._err.getvalue()
        self._out.seek(0)
        self._out.truncate(0)
        self._err.seek(0)
        self._err.truncate(0)
        return SimpleNamespace(out=out, err=err)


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


def _parametrize(
    argnames: str | tuple[str, ...],
    argvalues: Iterable[Any],
) -> Callable[[Callable[..., None]], Callable[..., None]]:
    cases = list(argvalues)

    def _decorator(fn: Callable[..., None]) -> Callable[..., None]:
        fn._parametrize = (argnames, cases)  # type: ignore[attr-defined]
        return fn

    return _decorator


class TestVersion:
    """Verify the package is importable and versioned."""

    def test_version_exists(self) -> None:
        assert __version__ == "0.1.0"


class TestPrologLoader:
    """Loading should keep parsing separate from explicit initialization."""

    def test_load_iso_source_collects_initialization_metadata(self) -> None:
        loaded = load_iso_prolog_source(
            """
            :- dynamic(parent/2).
            :- initialization(main(Result)).
            parent(homer, bart).
            main(done).
            """,
        )

        assert len(loaded.initialization_directives) == 1
        assert str(loaded.initialization_terms[0]) == "main(Result)"
        assert loaded.program.dynamic_relations == frozenset(
            {relation("parent", 2).key()},
        )
        assert loaded.predicate_registry.get("parent", 2) is not None
        assert loaded.dialect_profile.name == "iso"

    def test_load_swi_source_collects_initialization_metadata(self) -> None:
        loaded = load_swi_prolog_source(
            """
            :- initialization(main).
            main.
            """,
        )

        assert len(loaded.initialization_goals) == 1
        assert str(loaded.initialization_terms[0]) == "main"
        assert loaded.dialect_profile.name == "swi"

    def test_load_prolog_source_routes_by_dialect_profile(self) -> None:
        iso_loaded = load_prolog_source(
            """
            parent(homer, bart).
            ?- parent(homer, Who).
            """,
            dialect="iso-core",
        )
        swi_loaded = load_prolog_source(
            """
            :- module(family, [parent/2]).
            parent(homer, lisa).
            ?- parent(homer, Who).
            """,
            dialect="swipl",
        )

        assert iso_loaded.dialect_profile.name == "iso"
        assert swi_loaded.dialect_profile.name == "swi"
        assert swi_loaded.module_spec is not None
        assert solve_all(
            iso_loaded.program,
            iso_loaded.queries[0].variables["Who"],
            iso_loaded.queries[0].goal,
        ) == [atom("bart")]
        assert solve_all(
            swi_loaded.program,
            swi_loaded.queries[0].variables["Who"],
            swi_loaded.queries[0].goal,
        ) == [atom("lisa")]

    def test_load_prolog_source_rejects_tracked_but_unimplemented_dialects(
        self,
    ) -> None:
        with _raises(ValueError, match="does not have an implemented loader"):
            load_prolog_source("parent(homer, bart).\n", dialect="gnu")

    def test_load_swi_source_collects_module_metadata(self) -> None:
        loaded = load_swi_prolog_source(
            """
            :- module(family, [parent/2, ancestor/2, op(500, yfx, ++)]).
            :- use_module(graph, [edge/2]).
            parent(homer, bart).
            """,
        )

        assert loaded.module_spec is not None
        assert loaded.module_spec.name.name == "family"
        assert [str(export) for export in loaded.module_spec.exports] == [
            "parent/2",
            "ancestor/2",
        ]
        assert str(loaded.module_spec.exported_operators[0].symbol) == "++"
        assert loaded.module_imports[0].module_name.name == "graph"
        assert [str(imported) for imported in loaded.module_imports[0].imports] == [
            "edge/2",
        ]

    def test_load_swi_source_applies_term_expansion_to_clauses(self) -> None:
        loaded = load_swi_prolog_source(
            """
            :- term_expansion(edge(X, Y), link(X, Y)).
            edge(homer, bart).
            ?- link(homer, Who).
            """,
        )
        query = loaded.queries[0]

        assert solve_all(loaded.program, query.variables["Who"], query.goal) == [
            atom("bart"),
        ]

    def test_load_swi_source_term_expansion_supports_lists_and_repeatable_passes(
        self,
    ) -> None:
        loaded = load_swi_prolog_source(
            """
            :- term_expansion(bundle(X), [left(X), middle(X)]).
            :- term_expansion(middle(X), right(X)).
            bundle(ok).
            ?- left(Value).
            ?- right(Value).
            """,
        )
        first_query = loaded.queries[0]
        second_query = loaded.queries[1]

        assert solve_all(
            loaded.program,
            first_query.variables["Value"],
            first_query.goal,
        ) == [atom("ok")]
        assert solve_all(
            loaded.program,
            second_query.variables["Value"],
            second_query.goal,
        ) == [atom("ok")]

    def test_load_swi_source_applies_goal_expansion_to_queries_and_initialization(
        self,
    ) -> None:
        loaded = load_swi_prolog_source(
            """
            :- goal_expansion(run, main).
            :- initialization(run).
            main.
            ?- run.
            """,
        )
        query = loaded.queries[0]

        assert str(loaded.initialization_terms[0]) == "main"
        assert next(solve_from(loaded.program, query.goal, State()), None) is not None
        assert run_initialization_goals(loaded) == State()

    def test_load_swi_source_raises_for_invalid_term_expansion_output(self) -> None:
        with _raises(
            PrologExpansionError,
            match=r"term expansion produced invalid clause term: 42",
        ):
            load_swi_prolog_source(
                """
                :- term_expansion(edge, 42).
                edge.
                """,
            )

    def test_run_initialization_goals_executes_clause_backed_startup_goals(
        self,
    ) -> None:
        loaded = load_iso_prolog_source(
            """
            :- initialization(main(Result)).
            main(done).
            """,
        )

        state = run_initialization_goals(loaded)
        result_var = loaded.initialization_directives[0].variables["Result"]

        assert reify(result_var, state.substitution) == atom("done")

    def test_run_prolog_initialization_goals_executes_builtin_runtime_goals(
        self,
    ) -> None:
        loaded = load_iso_prolog_source(
            """
            :- initialization(dynamic(memo/1)).
            :- initialization(assertz(memo(ok))).
            :- initialization(call(memo(ok))).
            :- initialization(once(memo(ok))).
            :- initialization(not(memo(missing))).
            :- initialization(current_predicate(memo/1)).
            :- initialization(predicate_property(memo/1, dynamic)).
            """,
        )

        state = run_prolog_initialization_goals(loaded)
        memo = relation("memo", 1)
        visible = visible_clauses_for(loaded.program, memo, state)

        assert len(visible) == 1
        assert visible[0].head == memo("ok")

    def test_run_initialization_goals_accepts_shared_prolog_goal_adapter(
        self,
    ) -> None:
        loaded = load_iso_prolog_source(
            """
            :- initialization(dynamic(memo/1)).
            :- initialization(assertz(memo(ok))).
            """,
        )

        state = run_initialization_goals(loaded, goal_adapter=adapt_prolog_goal)
        memo = relation("memo", 1)
        visible = visible_clauses_for(loaded.program, memo, state)

        assert len(visible) == 1
        assert visible[0].head == memo("ok")

    def test_run_initialization_goals_still_accepts_custom_goal_adapters(
        self,
    ) -> None:
        loaded = load_iso_prolog_source(":- initialization(custom_startup).\n")

        def adapt(goal: object) -> object:
            if isinstance(goal, RelationCall) and goal.relation == relation(
                "custom_startup",
                0,
            ):
                return eq(atom("ok"), atom("ok"))
            return goal

        state = run_initialization_goals(loaded, goal_adapter=adapt)

        assert state == State()

    def test_run_initialization_goals_raises_for_failed_startup_goals(self) -> None:
        loaded = load_iso_prolog_source(":- initialization(missing_goal).\n")

        with _raises(
            PrologInitializationError,
            match=r"initialization directive 1 failed: missing_goal",
        ):
            run_initialization_goals(loaded)

    def test_run_prolog_initialization_goals_supports_phrase_with_dcg_rules(
        self,
    ) -> None:
        loaded = load_iso_prolog_source(
            """
            digits --> [a], [b].
            :- initialization(phrase(digits, [a, b], Rest)).
            """,
        )

        state = run_prolog_initialization_goals(loaded)
        rest_var = loaded.initialization_directives[0].variables["Rest"]

        assert reify(rest_var, state.substitution) == atom("[]")

    def test_link_loaded_prolog_sources_resolves_module_imports(self) -> None:
        family = load_swi_prolog_source(
            """
            :- module(family, [parent/2, ancestor/2]).
            parent(homer, bart).
            parent(bart, lisa).
            ancestor(X, Y) :- parent(X, Y).
            ancestor(X, Y) :- parent(X, Z), ancestor(Z, Y).
            """,
        )
        app = load_swi_prolog_source(
            """
            :- module(app, [run/1]).
            :- use_module(family, [ancestor/2]).
            run(Who) :- ancestor(homer, Who).
            ?- run(Who).
            """,
        )

        project = link_loaded_prolog_sources(family, app)
        query = project.queries[0]

        assert isinstance(project, LoadedPrologProject)
        assert [module.name.name for module in project.modules] == ["family", "app"]
        assert solve_all(project.program, query.variables["Who"], query.goal) == [
            atom("bart"),
            atom("lisa"),
        ]

    def test_rewrite_loaded_prolog_query_uses_module_import_context(self) -> None:
        project = load_swi_prolog_project(
            """
            :- module(family, [ancestor/2]).
            ancestor(homer, bart).
            ancestor(homer, lisa).
            """,
            """
            :- module(app, []).
            :- use_module(family, [ancestor/2]).
            """,
        )

        query = rewrite_loaded_prolog_query(
            project,
            parse_swi_query("?- ancestor(homer, Who)."),
            module="app",
        )

        assert solve_all(project.program, query.variables["Who"], query.goal) == [
            atom("bart"),
            atom("lisa"),
        ]

    def test_rewrite_loaded_prolog_query_rejects_unknown_query_module(self) -> None:
        project = load_swi_prolog_project(
            """
            :- module(app, []).
            """,
        )

        with _raises(ValueError, match="query module missing"):
            rewrite_loaded_prolog_query(
                project,
                parse_swi_query("?- anything."),
                module="missing",
            )

    def test_load_swi_prolog_project_keeps_local_definitions_over_imports(self) -> None:
        project = load_swi_prolog_project(
            """
            :- module(family, [message/1]).
            message(imported).
            """,
            """
            :- module(app, [message/1]).
            :- use_module(family, [message/1]).
            message(local).
            ?- message(Value).
            """,
        )

        query = project.queries[0]

        assert solve_all(project.program, query.variables["Value"], query.goal) == [
            atom("local"),
        ]

    def test_run_project_initialization_goals_resolves_imported_module_calls(
        self,
    ) -> None:
        project = load_swi_prolog_project(
            """
            :- module(family, [main/1]).
            main(done).
            """,
            """
            :- module(app, []).
            :- use_module(family, [main/1]).
            :- initialization(main(Result)).
            """,
        )

        state = run_prolog_initialization_goals(project)
        result_var = project.initialization_directives[0].variables["Result"]

        assert reify(result_var, state.substitution) == atom("done")

    def test_linked_queries_support_explicit_module_qualification(self) -> None:
        project = load_swi_prolog_project(
            """
            :- module(family, [parent/2, ancestor/2]).
            parent(homer, bart).
            parent(bart, lisa).
            ancestor(X, Y) :- parent(X, Y).
            ancestor(X, Y) :- parent(X, Z), ancestor(Z, Y).
            """,
            """
            :- module(app, []).
            ?- family:ancestor(homer, Who).
            """,
        )

        query = project.queries[0]

        assert solve_all(project.program, query.variables["Who"], query.goal) == [
            atom("bart"),
            atom("lisa"),
        ]

    def test_load_swi_prolog_file_tracks_source_path_and_dependencies(
        self,
        tmp_path: Path,
    ) -> None:
        family_path = tmp_path / "family.pl"
        family_path.write_text(
            ":- module(family, [ancestor/2]).\nancestor(homer, bart).\n",
            encoding="utf-8",
        )
        app_path = tmp_path / "app.pl"
        app_path.write_text(
            ":- module(app, [run/1]).\n"
            ":- use_module(family, [ancestor/2]).\n"
            ":- consult('facts.pl').\n"
            "run(Who) :- ancestor(homer, Who).\n",
            encoding="utf-8",
        )

        loaded = load_swi_prolog_file(app_path)

        assert loaded.source_path == app_path.resolve()
        assert [dependency.kind for dependency in loaded.file_dependencies] == [
            "use_module",
            "consult",
        ]
        assert loaded.file_dependencies[0].resolved_path == family_path.resolve()
        assert loaded.file_dependencies[1].resolved_path == (
            tmp_path / "facts.pl"
        ).resolve()

    def test_load_prolog_file_and_project_route_by_dialect_profile(
        self,
        tmp_path: Path,
    ) -> None:
        iso_path = tmp_path / "family.pl"
        iso_path.write_text(
            "parent(homer, bart).\n?- parent(homer, Who).\n",
            encoding="utf-8",
        )

        loaded = load_prolog_file(iso_path, dialect="iso")
        project = load_prolog_project(
            "parent(homer, lisa).\n",
            "?- parent(homer, Who).\n",
            dialect="iso",
        )
        file_project = load_prolog_project_from_files(iso_path, dialect="iso")

        assert loaded.dialect_profile.name == "iso"
        assert [profile.name for profile in project.dialect_profiles] == ["iso"]
        assert [profile.name for profile in file_project.dialect_profiles] == ["iso"]
        assert solve_all(
            project.program,
            project.queries[0].variables["Who"],
            project.queries[0].goal,
        ) == [atom("lisa")]

    def test_load_swi_prolog_project_from_files_loads_consulted_user_sources(
        self,
        tmp_path: Path,
    ) -> None:
        facts_path = tmp_path / "facts.pl"
        facts_path.write_text(
            "parent(homer, bart).\nparent(bart, lisa).\n",
            encoding="utf-8",
        )
        app_path = tmp_path / "app.pl"
        app_path.write_text(
            ":- consult(facts).\n?- parent(homer, Who).\n",
            encoding="utf-8",
        )

        project = load_swi_prolog_project_from_files(app_path)
        query = project.queries[0]

        assert solve_all(project.program, query.variables["Who"], query.goal) == [
            atom("bart"),
        ]

    def test_load_swi_prolog_project_from_files_resolves_use_module_files(
        self,
        tmp_path: Path,
    ) -> None:
        family_path = tmp_path / "family.pl"
        family_path.write_text(
            ":- module(family, [ancestor/2]).\n"
            "ancestor(homer, bart).\n"
            "ancestor(bart, lisa).\n",
            encoding="utf-8",
        )
        app_path = tmp_path / "app.pl"
        app_path.write_text(
            ":- module(app, [run/1]).\n"
            ":- use_module(family, [ancestor/2]).\n"
            "run(Who) :- ancestor(homer, Who).\n"
            "?- run(Who).\n",
            encoding="utf-8",
        )

        project = load_swi_prolog_project_from_files(app_path)
        query = project.queries[0]

        assert solve_all(project.program, query.variables["Who"], query.goal) == [
            atom("bart"),
        ]

    def test_module_qualification_uses_target_module_imports(self) -> None:
        project = load_swi_prolog_project(
            """
            :- module(edges, [edge/2]).
            edge(homer, bart).
            edge(bart, lisa).
            """,
            """
            :- module(family, [ancestor/2]).
            :- use_module(edges, [edge/2]).
            ancestor(X, Y) :- edge(X, Y).
            ancestor(X, Y) :- edge(X, Z), ancestor(Z, Y).
            """,
            """
            :- module(app, []).
            ?- family:ancestor(homer, Who).
            """,
        )

        query = project.queries[0]

        assert solve_all(project.program, query.variables["Who"], query.goal) == [
            atom("bart"),
            atom("lisa"),
        ]

    def test_module_qualification_rewrites_meta_call_arguments(self) -> None:
        project = load_swi_prolog_project(
            """
            :- module(family, [ancestor/2]).
            ancestor(homer, bart).
            """,
            """
            :- module(app, []).
            ?- call(family:ancestor(homer, Who)).
            """,
        )

        query = project.queries[0]

        assert solve_all(
            project.program,
            query.variables["Who"],
            adapt_prolog_goal(query.goal),
        ) == [
            atom("bart"),
        ]

    def test_module_qualification_rewrites_call_n_meta_arguments(self) -> None:
        project = load_swi_prolog_project(
            """
            :- module(family, [ancestor/2]).
            ancestor(homer, bart).
            ancestor(homer, lisa).
            """,
            """
            :- module(app, []).
            ?- call(family:ancestor, homer, Who).
            """,
        )

        query = project.queries[0]

        assert solve_all(
            project.program,
            query.variables["Who"],
            adapt_prolog_goal(query.goal),
        ) == [
            atom("bart"),
            atom("lisa"),
        ]

    def test_module_qualification_rewrites_apply_family_closures(self) -> None:
        project = load_swi_prolog_project(
            """
            :- module(apply_helpers, [
                increment/2,
                convert/2,
                small/1,
                pair_push/4,
                push/3
            ]).
            increment(1, 2).
            increment(2, 3).
            convert(1, one).
            convert(3, three).
            small(1).
            small(2).
            pair_push(Left, Right, Acc, [pair(Left, Right)|Acc]).
            push(Item, Acc, [Item|Acc]).
            """,
            """
            :- module(app, []).
            :- use_module(apply_helpers, [
                increment/2,
                convert/2,
                small/1,
                pair_push/4,
                push/3
            ]).
            ?- maplist(increment, [1,2], Ys),
               convlist(convert, [1,2,3], Converted),
               include(small, [1,2,3], Small),
               foldl(pair_push, [a,b], [x,y], [], Folded),
               scanl(push, [a,b], [], Scanned).
            """,
        )
        query = project.queries[0]

        assert solve_all(
            project.program,
            (
                query.variables["Ys"],
                query.variables["Converted"],
                query.variables["Small"],
                query.variables["Folded"],
                query.variables["Scanned"],
            ),
            adapt_prolog_goal(query.goal),
        ) == [
            (
                logic_list([2, 3]),
                logic_list(["one", "three"]),
                logic_list([1, 2]),
                logic_list([term("pair", "b", "y"), term("pair", "a", "x")]),
                logic_list([logic_list(["a"]), logic_list(["b", "a"])]),
            ),
        ]

    def test_module_qualified_initialization_goals_execute(self) -> None:
        project = load_swi_prolog_project(
            """
            :- module(family, [main/1]).
            main(done).
            """,
            """
            :- module(app, []).
            :- initialization(family:main(Result)).
            """,
        )

        state = run_prolog_initialization_goals(project)
        result_var = project.initialization_directives[0].variables["Result"]

        assert reify(result_var, state.substitution) == atom("done")

    def test_unknown_module_qualification_raises_during_linking(self) -> None:
        family = load_swi_prolog_source(
            """
            :- module(app, []).
            ?- missing:main(Result).
            """,
        )

        with _raises(
            ValueError,
            match=r"module qualification references unknown module missing",
        ):
            link_loaded_prolog_sources(family)

    def test_load_swi_prolog_project_from_files_resolves_relative_use_module_paths(
        self,
        tmp_path: Path,
    ) -> None:
        family_path = tmp_path / "family.pl"
        family_path.write_text(
            ":- module(family, [main/1]).\nmain(done).\n",
            encoding="utf-8",
        )
        app_path = tmp_path / "app.pl"
        app_path.write_text(
            ":- module(app, []).\n"
            ":- use_module('./family.pl', [main/1]).\n"
            ":- initialization(main(Result)).\n",
            encoding="utf-8",
        )

        project = load_swi_prolog_project_from_files(app_path)
        state = run_prolog_initialization_goals(project)
        result_var = project.initialization_directives[0].variables["Result"]

        assert family_path.resolve() in {
            source.source_path for source in project.sources if source.source_path
        }
        assert reify(result_var, state.substitution) == atom("done")

    def test_use_module_file_targets_must_declare_a_module(
        self,
        tmp_path: Path,
    ) -> None:
        helper_path = tmp_path / "helper.pl"
        helper_path.write_text("helper(ok).\n", encoding="utf-8")
        app_path = tmp_path / "app.pl"
        app_path.write_text(
            ":- module(app, []).\n:- use_module(helper, [helper/1]).\n",
            encoding="utf-8",
        )

        expected_message = (
            r"use_module file target .*helper\.pl "
            r"must load a module/2 declaration"
        )
        with _raises(
            ValueError,
            match=expected_message,
        ):
            load_swi_prolog_project_from_files(app_path)

    def test_load_swi_prolog_project_from_files_splices_include_into_parent(
        self,
        tmp_path: Path,
    ) -> None:
        facts_path = tmp_path / "facts.pl"
        facts_path.write_text("parent(homer, bart).\n", encoding="utf-8")
        helper_path = tmp_path / "helpers.pl"
        helper_path.write_text(
            ":- consult('facts.pl').\nrun(Who) :- parent(homer, Who).\n",
            encoding="utf-8",
        )
        app_path = tmp_path / "app.pl"
        app_path.write_text(
            ":- module(app, [run/1]).\n"
            ":- include('helpers.pl').\n"
            "?- run(Who).\n",
            encoding="utf-8",
        )

        project = load_swi_prolog_project_from_files(app_path)
        query = project.queries[0]

        assert solve_all(project.program, query.variables["Who"], query.goal) == [
            atom("bart"),
        ]

    def test_include_target_must_not_declare_a_module(
        self,
        tmp_path: Path,
    ) -> None:
        helper_path = tmp_path / "helpers.pl"
        helper_path.write_text(
            ":- module(helpers, [helper/1]).\nhelper(ok).\n",
            encoding="utf-8",
        )
        app_path = tmp_path / "app.pl"
        app_path.write_text(
            ":- module(app, []).\n:- include('helpers.pl').\n",
            encoding="utf-8",
        )

        with _raises(
            ValueError,
            match=r"included file .*helpers\.pl must not declare module/2",
        ):
            load_swi_prolog_file(app_path)

    def test_load_swi_prolog_file_rejects_circular_includes(
        self,
        tmp_path: Path,
    ) -> None:
        first_path = tmp_path / "first.pl"
        second_path = tmp_path / "second.pl"
        first_path.write_text(":- include('second.pl').\n", encoding="utf-8")
        second_path.write_text(":- include('first.pl').\n", encoding="utf-8")

        with _raises(
            ValueError,
            match=r"circular include detected at .*first\.pl",
        ):
            load_swi_prolog_file(first_path)

    def test_load_swi_prolog_project_from_files_uses_custom_library_resolver(
        self,
        tmp_path: Path,
    ) -> None:
        library_dir = tmp_path / "lib"
        library_dir.mkdir()
        family_path = library_dir / "family.pl"
        family_path.write_text(
            ":- module(family, [ancestor/2]).\nancestor(homer, bart).\n",
            encoding="utf-8",
        )
        app_path = tmp_path / "app.pl"
        app_path.write_text(
            ":- module(app, []).\n"
            ":- use_module(library(family), [ancestor/2]).\n"
            "?- ancestor(homer, Who).\n",
            encoding="utf-8",
        )

        def resolve_library(
            term_value: object,
            source_path: Path,
        ) -> Path | None:
            del source_path
            if (
                isinstance(term_value, Compound)
                and term_value.functor.name == "library"
                and len(term_value.args) == 1
                and isinstance(term_value.args[0], Atom)
            ):
                return library_dir / f"{term_value.args[0].symbol.name}.pl"
            return None

        source_resolver: SourceResolver = resolve_library

        project = load_swi_prolog_project_from_files(
            app_path,
            source_resolver=source_resolver,
        )
        query = project.queries[0]

        assert family_path.resolve() in {
            source.source_path for source in project.sources if source.source_path
        }
        assert solve_all(project.program, query.variables["Who"], query.goal) == [
            atom("bart"),
        ]


class TestPrologGoalAdapter:
    """The shared adapter should translate common Prolog builtin shapes."""

    @_parametrize(
        "goal",
        [
            relation("var", 1)(atom("X")),
            relation("nonvar", 1)(atom("x")),
            relation("ground", 1)(atom("x")),
            relation("acyclic_term", 1)(term("box", atom("tea"))),
            relation("cyclic_term", 1)(term("box", atom("tea"))),
            relation("atom", 1)(atom("x")),
            relation("atomic", 1)(atom("x")),
            relation("integer", 1)(1),
            relation("number", 1)(1),
            relation("string", 1)("hello"),
            relation("compound", 1)(term("pair", atom("a"), atom("b"))),
            relation("callable", 1)(term("memo", atom("ok"))),
            relation("call", 1)(term("memo", atom("ok"))),
            relation(
                "phrase",
                2,
            )(term("digits"), term(".", atom("a"), term(".", atom("b"), atom("[]")))),
            relation("phrase", 3)(
                term("digits"),
                term(".", atom("a"), term(".", atom("b"), atom("[]"))),
                atom("[]"),
            ),
            relation("once", 1)(term("memo", atom("ok"))),
            relation("repeat", 0)(),
            relation("ignore", 1)(term("memo", atom("ok"))),
            relation("call_cleanup", 2)(
                term("memo", atom("ok")),
                term("memo", atom("cleaned")),
            ),
            relation("setup_call_cleanup", 3)(
                term("memo", atom("setup")),
                term("memo", atom("ok")),
                term("memo", atom("cleaned")),
            ),
            relation("->", 2)(term("memo", atom("ok")), term("memo", atom("then"))),
            relation("not", 1)(term("memo", atom("missing"))),
            relation("\\+", 1)(term("memo", atom("missing"))),
            relation("functor", 3)(term("memo", atom("ok")), atom("memo"), 1),
            relation("arg", 3)(1, term("memo", atom("ok")), atom("ok")),
            relation("=..", 2)(
                term("memo", atom("ok")),
                term(".", atom("memo"), term(".", atom("ok"), atom("[]"))),
            ),
            relation("unifiable", 3)(
                term("box", LogicVar(id=92)),
                term("box", atom("tea")),
                LogicVar(id=93),
            ),
            relation("unify_with_occurs_check", 2)(
                LogicVar(id=94),
                term("box", atom("tea")),
            ),
            relation("atom_chars", 2)(atom("tea"), logic_list(["t", "e", "a"])),
            relation("atom_codes", 2)(atom("tea"), logic_list([116, 101, 97])),
            relation("atom_concat", 3)(atom("tea"), atom("cup"), atom("teacup")),
            relation("atom_length", 2)(atom("teacup"), 6),
            relation("atomic_list_concat", 2)(
                logic_list(["tea", "cup"]),
                atom("teacup"),
            ),
            relation("atomic_list_concat", 3)(
                logic_list(["tea", "cup"]),
                atom("-"),
                atom("tea-cup"),
            ),
            relation("number_chars", 2)(42, logic_list(["4", "2"])),
            relation("number_codes", 2)(42, logic_list([52, 50])),
            relation("number_string", 2)(42, string("42")),
            relation("atom_number", 2)(atom("42"), 42),
            relation("char_code", 2)(atom("A"), 65),
            relation("string_chars", 2)(string("hi"), logic_list(["h", "i"])),
            relation("string_codes", 2)(string("hi"), logic_list([104, 105])),
            relation("string_length", 2)(string("hi"), 2),
            relation("sub_atom", 5)(
                atom("teacup"),
                3,
                3,
                0,
                atom("cup"),
            ),
            relation("sub_string", 5)(
                string("logic"),
                2,
                2,
                1,
                string("gi"),
            ),
            relation("=", 2)(LogicVar(id=14), atom("a")),
            relation("\\=", 2)(atom("a"), atom("b")),
            relation("dif", 2)(LogicVar(id=15), atom("tea")),
            relation("==", 2)(atom("a"), atom("a")),
            relation("\\==", 2)(atom("a"), atom("b")),
            relation("=@=", 2)(
                term("box", LogicVar(id=78)),
                term("box", LogicVar(id=79)),
            ),
            relation("\\=@=", 2)(
                term("pair", LogicVar(id=80), LogicVar(id=80)),
                term("pair", LogicVar(id=81), LogicVar(id=82)),
            ),
            relation("subsumes_term", 2)(
                term("box", LogicVar(id=83)),
                term("box", atom("tea")),
            ),
            relation("compare", 3)(atom("<"), atom("a"), atom("b")),
            relation("@<", 2)(atom("a"), atom("b")),
            relation("@=<", 2)(atom("a"), atom("b")),
            relation("@>", 2)(atom("b"), atom("a")),
            relation("@>=", 2)(atom("b"), atom("a")),
            relation("asserta", 1)(term("memo", atom("ok"))),
            relation("assertz", 1)(term("memo", atom("ok"))),
            relation("retract", 1)(term("memo", atom("ok"))),
            relation("retractall", 1)(term("memo", atom("ok"))),
            relation("clause", 2)(term("memo", atom("ok")), atom("true")),
            relation("dynamic", 1)(term("/", atom("memo"), 1)),
            relation("abolish", 1)(term("/", atom("memo"), 1)),
            relation("current_predicate", 1)(term("/", atom("memo"), 1)),
            relation("current_atom", 1)(atom("memo")),
            relation("current_functor", 2)(atom("memo"), 1),
            relation("predicate_property", 2)(
                term("/", atom("memo"), 1),
                atom("dynamic"),
            ),
            relation("predicate_property", 2)(atom("memo"), atom("defined")),
            relation("predicate_property", 2)(
                term("memo", atom("ok")),
                atom("defined"),
            ),
            relation("true", 0)(),
            relation("fail", 0)(),
            relation("false", 0)(),
            relation("!", 0)(),
            relation("is", 2)(LogicVar(id=10), term("+", 1, 2)),
            relation("succ", 2)(1, LogicVar(id=29)),
            relation("#=", 2)(LogicVar(id=30), term("+", LogicVar(id=31), 1)),
            relation("#\\=", 2)(LogicVar(id=32), LogicVar(id=33)),
            relation("#<", 2)(LogicVar(id=34), LogicVar(id=35)),
            relation("#=<", 2)(LogicVar(id=36), LogicVar(id=37)),
            relation("#>", 2)(LogicVar(id=38), LogicVar(id=39)),
            relation("#>=", 2)(LogicVar(id=40), LogicVar(id=41)),
            relation("in", 2)(LogicVar(id=42), logic_list([1, 2, 3])),
            relation("ins", 2)(
                logic_list([LogicVar(id=43)]),
                logic_list([1, 2, 3]),
            ),
            relation("all_different", 1)(
                logic_list([LogicVar(id=44), LogicVar(id=45)])
            ),
            relation("all_distinct", 1)(
                logic_list([LogicVar(id=46), LogicVar(id=47)])
            ),
            relation("labeling", 2)(logic_list([]), logic_list([LogicVar(id=48)])),
            relation("label", 1)(logic_list([LogicVar(id=49)])),
            relation("=:=", 2)(term("+", 1, 2), 3),
            relation("=\\=", 2)(term("+", 1, 2), 4),
            relation("<", 2)(1, 2),
            relation("=<", 2)(1, 1),
            relation(">", 2)(2, 1),
            relation(">=", 2)(2, 2),
            relation("between", 3)(1, 3, LogicVar(id=28)),
            relation("findall", 3)(
                atom("ok"),
                term("memo", atom("ok")),
                LogicVar(id=11),
            ),
            relation("bagof", 3)(atom("ok"), term("memo", atom("ok")), LogicVar(id=12)),
            relation("setof", 3)(atom("ok"), term("memo", atom("ok")), LogicVar(id=13)),
            relation("forall", 2)(term("memo", atom("ok")), term("memo", atom("ok"))),
            relation("copy_term", 2)(term("box", LogicVar(id=15)), LogicVar(id=14)),
            relation("term_variables", 2)(
                term("box", LogicVar(id=16)),
                LogicVar(id=17),
            ),
            relation("numbervars", 3)(
                term("box", LogicVar(id=83)),
                0,
                LogicVar(id=89),
            ),
            relation("compound_name_arguments", 3)(
                term("box", atom("tea")),
                LogicVar(id=92),
                LogicVar(id=93),
            ),
            relation("compound_name_arity", 3)(
                LogicVar(id=94),
                atom("box"),
                1,
            ),
            relation("term_hash", 2)(term("box", atom("tea")), LogicVar(id=90)),
            relation("term_hash", 4)(
                term("box", atom("tea")),
                2,
                1_000,
                LogicVar(id=91),
            ),
            relation("term_to_atom", 2)(term("box", atom("tea")), LogicVar(id=84)),
            relation("atom_to_term", 3)(
                atom("box(X)"),
                LogicVar(id=85),
                LogicVar(id=86),
            ),
            relation("read_term_from_atom", 3)(
                atom("box(X)"),
                LogicVar(id=87),
                logic_list([]),
            ),
            relation("write_term_to_atom", 3)(
                term("box", atom("tea")),
                LogicVar(id=88),
                logic_list([]),
            ),
            relation("current_prolog_flag", 2)(
                atom("unknown"),
                LogicVar(id=18),
            ),
            relation("set_prolog_flag", 2)(atom("unknown"), atom("error")),
            relation("is_list", 1)(
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
            ),
            relation("last", 2)(
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                atom("cake"),
            ),
            relation("length", 2)(
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                2,
            ),
            relation("member", 2)(
                atom("tea"),
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
            ),
            relation("msort", 2)(
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                LogicVar(id=20),
            ),
            relation("permutation", 2)(
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                LogicVar(id=16),
            ),
            relation("reverse", 2)(
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                LogicVar(id=17),
            ),
            relation("sort", 2)(
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                LogicVar(id=21),
            ),
            relation("append", 3)(
                term(".", atom("tea"), atom("[]")),
                term(".", atom("cake"), atom("[]")),
                LogicVar(id=18),
            ),
            relation("nth0", 3)(
                1,
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                LogicVar(id=22),
            ),
            relation("nth1", 3)(
                2,
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                LogicVar(id=23),
            ),
            relation("nth0", 4)(
                1,
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                LogicVar(id=24),
                LogicVar(id=25),
            ),
            relation("nth1", 4)(
                2,
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                LogicVar(id=26),
                LogicVar(id=27),
            ),
            relation("select", 3)(
                atom("tea"),
                term(".", atom("tea"), term(".", atom("cake"), atom("[]"))),
                LogicVar(id=19),
            ),
        ],
    )
    def test_adapt_prolog_goal_rewrites_supported_relation_calls(
        self,
        goal: RelationCall,
    ) -> None:
        adapted = adapt_prolog_goal(goal)

        assert adapted is not goal

    def test_adapt_prolog_goal_rewrites_indicator_lists(self) -> None:
        goal = relation("dynamic", 1)(
            term(
                ".",
                term("/", atom("memo"), 1),
                term(".", term("/", atom("cache"), 2), atom("[]")),
            ),
        )

        adapted = adapt_prolog_goal(goal)

        assert isinstance(adapted, ConjExpr)
        assert len(adapted.goals) == 2

    def test_adapt_prolog_goal_recurses_through_composite_expressions(self) -> None:
        composite = conj(
            relation("call", 1)(term("memo", atom("ok"))),
            disj(
                relation("dynamic", 1)(term("/", atom("memo"), 1)),
                relation("unknown", 1)(atom("value")),
            ),
            fresh(
                1,
                lambda pred: relation("predicate_property", 2)(
                    pred,
                    atom("defined"),
                ),
            ),
        )

        adapted = adapt_prolog_goal(composite)

        assert isinstance(adapted, ConjExpr)
        assert isinstance(adapted.goals[1], DisjExpr)
        assert isinstance(adapted.goals[2], FreshExpr)

    def test_adapt_prolog_goal_preserves_collection_grouping_scope(self) -> None:
        parent = relation("parent", 2)
        family = program(
            fact(parent("homer", "bart")),
            fact(parent("homer", "lisa")),
            fact(parent("marge", "maggie")),
        )
        grouped = parse_swi_query(
            "?- bagof(Child, parent(Parent, Child), Children).",
        )
        existential = parse_swi_query(
            "?- bagof(Child, Parent^parent(Parent, Child), Children).",
        )

        assert solve_all(
            family,
            (grouped.variables["Parent"], grouped.variables["Children"]),
            adapt_prolog_goal(grouped.goal),
        ) == [
            (atom("homer"), logic_list(["bart", "lisa"])),
            (atom("marge"), logic_list(["maggie"])),
        ]
        assert solve_all(
            family,
            existential.variables["Children"],
            adapt_prolog_goal(existential.goal),
        ) == [
            logic_list(["bart", "lisa", "maggie"]),
        ]

    def test_adapt_prolog_goal_enumerates_loaded_operator_table(self) -> None:
        loaded = load_swi_prolog_source(
            """
            :- op(500, yfx, ++).
            ?- current_op(500, Type, '++').
            """,
        )
        query = loaded.queries[0]

        adapted = adapt_prolog_goal(
            query.goal,
            operator_table=loaded.operator_table,
        )

        assert solve_all(loaded.program, query.variables["Type"], adapted) == [
            atom("yfx"),
        ]

    def test_adapt_prolog_goal_enumerates_visible_atoms(self) -> None:
        loaded = load_swi_prolog_source(
            """
            parent(homer, bart).
            ?- current_atom(Atom), Atom = bart.
            """,
        )
        query = loaded.queries[0]

        assert solve_all(
            loaded.program,
            query.variables["Atom"],
            adapt_prolog_goal(query.goal),
        ) == [atom("bart")]

    def test_adapt_prolog_goal_enumerates_visible_functors(self) -> None:
        loaded = load_swi_prolog_source(
            """
            parent(homer, child(bart)).
            ?- current_functor(child, Arity).
            """,
        )
        query = loaded.queries[0]

        assert solve_all(
            loaded.program,
            query.variables["Arity"],
            adapt_prolog_goal(query.goal),
        ) == [num(1)]

    def test_adapt_prolog_goal_rewrites_repeat_control(self) -> None:
        loaded = load_swi_prolog_source(
            """
            ?- repeat, member(Item, [tea, cake]).
            """,
        )
        query = loaded.queries[0]

        assert solve_n(
            loaded.program,
            5,
            query.variables["Item"],
            adapt_prolog_goal(query.goal),
        ) == [
            atom("tea"),
            atom("cake"),
            atom("tea"),
            atom("cake"),
            atom("tea"),
        ]

    def test_adapt_prolog_goal_rewrites_ignore_and_false_control(self) -> None:
        loaded = load_swi_prolog_source(
            """
            ?- ignore(member(Item, [tea, cake])), ignore(false), \\+ false.
            """,
        )
        query = loaded.queries[0]

        assert solve_all(
            loaded.program,
            query.variables["Item"],
            adapt_prolog_goal(query.goal),
        ) == [atom("tea")]

    def test_adapt_prolog_goal_rewrites_cleanup_control(self) -> None:
        loaded = load_swi_prolog_source(
            """
            :- dynamic(resource/1).
            :- dynamic(cleaned/1).

            ?- setup_call_cleanup(
                   assertz(resource(open)),
                   resource(Resource),
                   assertz(cleaned(Resource))),
               call_cleanup(true, assertz(cleaned(done))),
               cleaned(Resource),
               cleaned(done).
            """,
        )
        query = loaded.queries[0]

        assert solve_all(
            loaded.program,
            query.variables["Resource"],
            adapt_prolog_goal(query.goal),
        ) == [atom("open")]

    def test_adapt_prolog_goal_rewrites_if_then_else_control(self) -> None:
        parsed = parse_swi_query(
            "?- ((X = first ; X = second) -> Result = X ; Result = none).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            parsed.variables["Result"],
            adapted,
        ) == [atom("first")]

    def test_adapt_prolog_goal_rewrites_term_equality_predicates(self) -> None:
        parsed = parse_swi_query(
            "?- X = box(tea), X == box(tea), X \\== box(cake), "
            "X \\= box(cake), Result = ok.",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            (parsed.variables["X"], parsed.variables["Result"]),
            adapted,
        ) == [(term("box", "tea"), atom("ok"))]

    def test_adapt_prolog_goal_rewrites_variant_and_subsumes_predicates(self) -> None:
        parsed = parse_swi_query(
            "?- pair(X, X) =@= pair(Y, Y), "
            "pair(X, X) \\=@= pair(Y, Z), "
            "subsumes_term(box(A), box(tea)), Result = ok.",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            parsed.variables["Result"],
            adapted,
        ) == [atom("ok")]

    def test_adapt_prolog_goal_rewrites_text_conversion_predicates(self) -> None:
        parsed = parse_swi_query(
            "?- atom_chars(tea, Chars), "
            "atom_codes(Atom, [116, 101, 97]), "
            "number_chars(Number, ['4', '2']), "
            "number_codes(Float, [51, 46, 53]), "
            "number_string(Parsed, \"7\"), "
            "atom_number(AtomNumberText, 8), "
            "atom_number('9.5', AtomNumber), "
            "atom_concat(tea, cup, Joined), "
            "atom_concat(Prefix, cup, teacup), "
            "atom_length(teacup, AtomLength), "
            "sub_atom(teacup, 3, 3, 0, SubAtom), "
            "atomic_list_concat([tea, 2, go], '-', AtomList), "
            "atomic_list_concat(Split, '-', 'tea-cup'), "
            "char_code(Char, 90), "
            "string_chars(String, [h, i]), "
            "string_length(\"hello\", StringLength), "
            "sub_string(\"logic\", 2, 2, 1, SubString), "
            "term_to_atom(pair(tea, [cup, cake]), RenderedTerm), "
            "atom_to_term('pair(X, tea)', ParsedTerm, Bindings), "
            'string_codes("ok", Codes).',
        )

        adapted = adapt_prolog_goal(parsed.goal)

        answers = solve_all(
            program(),
            (
                parsed.variables["Chars"],
                parsed.variables["Atom"],
                parsed.variables["Number"],
                parsed.variables["Float"],
                parsed.variables["Parsed"],
                parsed.variables["AtomNumberText"],
                parsed.variables["AtomNumber"],
                parsed.variables["Joined"],
                parsed.variables["Prefix"],
                parsed.variables["AtomLength"],
                parsed.variables["SubAtom"],
                parsed.variables["AtomList"],
                parsed.variables["Split"],
                parsed.variables["Char"],
                parsed.variables["String"],
                parsed.variables["StringLength"],
                parsed.variables["SubString"],
                parsed.variables["RenderedTerm"],
                parsed.variables["ParsedTerm"],
                parsed.variables["Bindings"],
                parsed.variables["Codes"],
            ),
            adapted,
        )
        assert len(answers) == 1
        answer = answers[0]
        parsed_term = answer[18]
        assert isinstance(parsed_term, Compound)
        assert answer == (
            logic_list(["t", "e", "a"]),
            atom("tea"),
            num(42),
            num(3.5),
            num(7),
            atom("8"),
            num(9.5),
            atom("teacup"),
            atom("tea"),
            num(6),
            atom("cup"),
            atom("tea-2-go"),
            logic_list(["tea", "cup"]),
            atom("Z"),
            string("hi"),
            num(5),
            string("gi"),
            atom("pair(tea, [cup, cake])"),
            term("pair", parsed_term.args[0], "tea"),
            logic_list([term("=", "X", parsed_term.args[0])]),
            logic_list([111, 107]),
        )

    def test_adapt_prolog_goal_rewrites_file_text_io_predicates(
        self,
        tmp_path: Path,
    ) -> None:
        source_path = tmp_path / "story.txt"
        source_path.write_text("hi\n", encoding="utf-8")
        path_atom = str(source_path).replace("\\", "\\\\").replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- exists_file('{path_atom}'), "
            f"read_file_to_string('{path_atom}', Text), "
            f"read_file_to_codes('{path_atom}', Codes).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            (parsed.variables["Text"], parsed.variables["Codes"]),
            adapted,
        ) == [(string("hi\n"), logic_list([104, 105, 10]))]

    def test_adapt_prolog_goal_rewrites_file_metadata_predicates(
        self,
        tmp_path: Path,
    ) -> None:
        source_path = tmp_path / "nested" / "story.data"
        source_path.parent.mkdir()
        source_path.write_text("tea\n", encoding="utf-8", newline="\n")
        path_atom = str(source_path).replace("\\", "\\\\").replace("'", "\\'")
        dir_atom = str(source_path.parent).replace("\\", "\\\\").replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- exists_directory('{dir_atom}'), "
            f"access_file('{path_atom}', read), "
            f"absolute_file_name('{path_atom}', Absolute), "
            f"file_directory_name('{path_atom}', Directory), "
            f"file_base_name('{path_atom}', Base), "
            "directory_file_path(Directory, Base, Joined), "
            "file_name_extension(Name, Extension, Base), "
            f"same_file('{path_atom}', Joined), "
            f"size_file('{path_atom}', Size), "
            f"time_file('{path_atom}', Time).",
        )

        answers = solve_all(
            program(),
            (
                parsed.variables["Absolute"],
                parsed.variables["Directory"],
                parsed.variables["Base"],
                parsed.variables["Joined"],
                parsed.variables["Name"],
                parsed.variables["Extension"],
                parsed.variables["Size"],
                parsed.variables["Time"],
            ),
            adapt_prolog_goal(parsed.goal),
        )

        assert len(answers) == 1
        absolute, directory, base, joined, name, extension, size, timestamp = answers[0]
        assert absolute == atom(str(source_path.resolve(strict=False)))
        assert directory == atom(str(source_path.parent))
        assert base == atom("story.data")
        assert joined == atom(str(source_path))
        assert name == atom("story")
        assert extension == atom("data")
        assert size == num(len("tea\n"))
        assert isinstance(timestamp, Number)

    def test_adapt_prolog_goal_rewrites_file_operation_predicates(
        self,
        tmp_path: Path,
    ) -> None:
        source_path = tmp_path / "draft.txt"
        renamed_path = tmp_path / "final.txt"
        created_directory = tmp_path / "created"
        source_path.write_text("draft\n", encoding="utf-8")
        path_atom = str(source_path).replace("\\", "\\\\").replace("'", "\\'")
        renamed_atom = str(renamed_path).replace("\\", "\\\\").replace("'", "\\'")
        created_atom = str(created_directory).replace("\\", "\\\\").replace("'", "\\'")
        root_atom = str(tmp_path).replace("\\", "\\\\").replace("'", "\\'")
        old_cwd = Path.cwd()
        parsed = parse_swi_query(
            f"?- make_directory('{created_atom}'), "
            f"rename_file('{path_atom}', '{renamed_atom}'), "
            f"directory_files('{root_atom}', Entries), "
            f"delete_file('{renamed_atom}'), "
            f"delete_directory('{created_atom}'), "
            f"working_directory(OldDirectory, '{root_atom}'), "
            "directory_files('.', CwdEntries).",
        )

        try:
            answers = solve_all(
                program(),
                (
                    parsed.variables["Entries"],
                    parsed.variables["OldDirectory"],
                    parsed.variables["CwdEntries"],
                ),
                adapt_prolog_goal(parsed.goal),
            )
        finally:
            os.chdir(old_cwd)

        assert answers == [
            (
                logic_list(["created", "final.txt"]),
                atom(str(old_cwd)),
                logic_list([]),
            ),
        ]
        assert not source_path.exists()
        assert not renamed_path.exists()
        assert not created_directory.exists()

    def test_adapt_prolog_goal_rewrites_recursive_file_operation_predicates(
        self,
        tmp_path: Path,
    ) -> None:
        source_path = tmp_path / "source.txt"
        target_directory = tmp_path / "made" / "deep"
        copied_path = target_directory / "source-copy.txt"
        source_path.write_text("alpha\n", encoding="utf-8")
        source_atom = str(source_path).replace("\\", "\\\\").replace("'", "\\'")
        target_dir_atom = str(target_directory).replace(
            "\\",
            "\\\\",
        ).replace("'", "\\'")
        copied_atom = str(copied_path).replace("\\", "\\\\").replace("'", "\\'")
        root_atom = str(tmp_path).replace("\\", "\\\\").replace("'", "\\'")
        pattern_atom = str(tmp_path / "**" / "*.txt").replace(
            "\\",
            "\\\\",
        ).replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- make_directory_path('{target_dir_atom}'), "
            f"copy_file('{source_atom}', '{copied_atom}'), "
            f"expand_file_name('{pattern_atom}', Matches), "
            f"read_file_to_string('{copied_atom}', Contents), "
            f"delete_directory_and_contents('{root_atom}/made').",
        )

        answers = solve_all(
            program(),
            (parsed.variables["Matches"], parsed.variables["Contents"]),
            adapt_prolog_goal(parsed.goal),
        )

        assert answers == [
            (
                logic_list([str(copied_path), str(source_path)]),
                string("alpha\n"),
            ),
        ]
        assert source_path.exists()
        assert not target_directory.exists()

    def test_adapt_prolog_goal_rewrites_file_stream_predicates(
        self,
        tmp_path: Path,
    ) -> None:
        source_path = tmp_path / "stream.txt"
        path_atom = str(source_path).replace("\\", "\\\\").replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- open('{path_atom}', write, Out), "
            'write(Out, "tea"), '
            "nl(Out), "
            "write(Out, cake), "
            "close(Out), "
            f"open('{path_atom}', read, In), "
            "read_line_to_string(In, Line), "
            "get_char(In, Char), "
            "read_string(In, 3, Tail), "
            "at_end_of_stream(In), "
            "close(In).",
        )

        assert solve_all(
            program(),
            (
                parsed.variables["Line"],
                parsed.variables["Char"],
                parsed.variables["Tail"],
            ),
            adapt_prolog_goal(parsed.goal),
        ) == [(string("tea"), atom("c"), string("ake"))]

    def test_adapt_prolog_goal_rewrites_stream_options_and_properties(
        self,
        tmp_path: Path,
    ) -> None:
        source_path = tmp_path / "stream-options.txt"
        path_atom = str(source_path).replace("\\", "\\\\").replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- open('{path_atom}', write, Out, "
            "[alias(report_stream), encoding(utf8), type(text), "
            "reposition(true), eof_action(eof_code), buffer(line), "
            "close_on_abort(false)]), "
            'write(report_stream, "tea"), '
            "flush_output(report_stream), "
            "stream_property(report_stream, alias(Alias)), "
            "stream_property(report_stream, encoding(Encoding)), "
            "stream_property(report_stream, reposition(Reposition)), "
            "stream_property(report_stream, eof_action(EofAction)), "
            "stream_property(report_stream, buffer(Buffer)), "
            "stream_property(report_stream, close_on_abort(CloseOnAbort)), "
            "current_stream(Path, Mode, Out), "
            "close(report_stream).",
        )

        assert solve_all(
            program(),
            (
                parsed.variables["Alias"],
                parsed.variables["Encoding"],
                parsed.variables["Reposition"],
                parsed.variables["EofAction"],
                parsed.variables["Buffer"],
                parsed.variables["CloseOnAbort"],
                parsed.variables["Path"],
                parsed.variables["Mode"],
            ),
            adapt_prolog_goal(parsed.goal),
        ) == [
            (
                atom("report_stream"),
                atom("utf8"),
                atom("true"),
                atom("eof_code"),
                atom("line"),
                atom("false"),
                atom(str(source_path)),
                atom("write"),
            ),
        ]
        assert source_path.read_text(encoding="utf-8") == "tea"

    def test_adapt_prolog_goal_rewrites_standard_streams(
        self,
        capsys: _CaptureFixture,
    ) -> None:
        parsed = parse_swi_query(
            "?- set_input(user_input), "
            "set_output(user_output), "
            "current_input(CurrentIn), "
            "current_output(CurrentOut), "
            "at_end_of_stream, "
            'write("stdout"), '
            "nl, "
            'write(user_error, "stderr"), '
            "flush_output, "
            "flush_output(user_error), "
            "stream_property(user_input, alias(user_input)), "
            "stream_property(user_output, alias(user_output)), "
            "current_stream(user_error, append, '$stream_user_error').",
        )

        answers = solve_all(
            program(),
            (parsed.variables["CurrentIn"], parsed.variables["CurrentOut"]),
            adapt_prolog_goal(parsed.goal),
        )

        captured = capsys.readouterr()
        assert answers == [(atom("$stream_user_input"), atom("$stream_user_output"))]
        assert captured.out == "stdout\n"
        assert captured.err == "stderr"

    def test_adapt_prolog_goal_rewrites_stream_positioning(
        self,
        tmp_path: Path,
    ) -> None:
        source_path = tmp_path / "stream-position.txt"
        source_path.write_text("abcdef", encoding="utf-8")
        path_atom = str(source_path).replace("\\", "\\\\").replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- open('{path_atom}', read, In, [alias(position_stream)]), "
            "read_string(In, 2, Prefix), "
            "stream_property(In, position(Saved)), "
            "set_stream_position(position_stream, 0), "
            "read_string(In, 2, Replay), "
            "seek(In, -1, eof, Seeked), "
            "stream_property(In, position(Current)), "
            "read_string(In, 1, Suffix), "
            "at_end_of_stream(In), "
            "close(position_stream).",
        )

        assert solve_all(
            program(),
            (
                parsed.variables["Prefix"],
                parsed.variables["Saved"],
                parsed.variables["Replay"],
                parsed.variables["Seeked"],
                parsed.variables["Current"],
                parsed.variables["Suffix"],
            ),
            adapt_prolog_goal(parsed.goal),
        ) == [(string("ab"), num(2), string("ab"), num(5), num(5), string("f"))]

    def test_adapt_prolog_goal_rewrites_stream_character_code_io(
        self,
        tmp_path: Path,
    ) -> None:
        input_path = tmp_path / "char-input.txt"
        output_path = tmp_path / "char-output.txt"
        input_path.write_text("Az\n", encoding="utf-8")
        input_atom = str(input_path).replace("\\", "\\\\").replace("'", "\\'")
        output_atom = str(output_path).replace("\\", "\\\\").replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- open('{input_atom}', read, In, [alias(char_input)]), "
            "peek_char(In, Peeked), "
            "get_code(In, FirstCode), "
            "peek_code(In, PeekedCode), "
            "get_char(In, SecondChar), "
            "get_code(In, NewlineCode), "
            "get_code(In, EofCode), "
            "set_stream_position(char_input, 0), "
            "set_input(In), "
            "get_char(CurrentFirst), "
            "peek_code(CurrentNextCode), "
            "get_code(CurrentNextCode), "
            "close(In), "
            f"open('{output_atom}', write, Out, [alias(char_output)]), "
            "put_char(Out, h), "
            "put_code(Out, 105), "
            "set_output(char_output), "
            "put_char('!'), "
            "put_code(10), "
            "close(Out).",
        )

        answers = solve_all(
            program(),
            (
                parsed.variables["Peeked"],
                parsed.variables["FirstCode"],
                parsed.variables["PeekedCode"],
                parsed.variables["SecondChar"],
                parsed.variables["NewlineCode"],
                parsed.variables["EofCode"],
                parsed.variables["CurrentFirst"],
                parsed.variables["CurrentNextCode"],
            ),
            adapt_prolog_goal(parsed.goal),
        )

        assert answers == [
            (
                atom("A"),
                num(ord("A")),
                num(ord("z")),
                atom("z"),
                num(10),
                num(-1),
                atom("A"),
                num(ord("z")),
            ),
        ]
        assert output_path.read_text(encoding="utf-8") == "hi!\n"

    def test_adapt_prolog_goal_rewrites_binary_byte_stream_io(
        self,
        tmp_path: Path,
    ) -> None:
        input_path = tmp_path / "byte-input.bin"
        output_path = tmp_path / "byte-output.bin"
        input_path.write_bytes(bytes([65, 0, 255]))
        input_atom = str(input_path).replace("\\", "\\\\").replace("'", "\\'")
        output_atom = str(output_path).replace("\\", "\\\\").replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- open('{input_atom}', read, In, "
            "[alias(byte_input), type(binary)]), "
            "stream_property(In, type(binary)), "
            "peek_byte(In, Peeked), "
            "get_byte(In, First), "
            "get_byte(In, Zero), "
            "stream_property(In, position(Position)), "
            "peek_byte(In, High), "
            "get_byte(In, High), "
            "get_byte(In, Eof), "
            "at_end_of_stream(In), "
            "set_stream_position(byte_input, 1), "
            "set_input(In), "
            "peek_byte(CurrentPeek), "
            "get_byte(CurrentFirst), "
            "close(In), "
            f"open('{output_atom}', write, Out, "
            "[alias(byte_output), type(binary)]), "
            "put_byte(Out, 65), "
            "put_byte(Out, 0), "
            "set_output(byte_output), "
            "put_byte(255), "
            "close(Out).",
        )

        answers = solve_all(
            program(),
            (
                parsed.variables["Peeked"],
                parsed.variables["First"],
                parsed.variables["Zero"],
                parsed.variables["Position"],
                parsed.variables["High"],
                parsed.variables["Eof"],
                parsed.variables["CurrentPeek"],
                parsed.variables["CurrentFirst"],
            ),
            adapt_prolog_goal(parsed.goal),
        )

        assert answers == [
            (
                num(65),
                num(65),
                num(0),
                num(2),
                num(255),
                num(-1),
                num(0),
                num(0),
            ),
        ]
        assert output_path.read_bytes() == bytes([65, 0, 255])

    def test_adapt_prolog_goal_rewrites_current_stream_facade(
        self,
        tmp_path: Path,
    ) -> None:
        input_path = tmp_path / "current-input.txt"
        output_path = tmp_path / "current-output.txt"
        input_path.write_text("abcdef", encoding="utf-8")
        input_atom = str(input_path).replace("\\", "\\\\").replace("'", "\\'")
        output_atom = str(output_path).replace("\\", "\\\\").replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- open('{input_atom}', read, In, [alias(selected_input)]), "
            f"open('{output_atom}', write, Out, [alias(selected_output)]), "
            "set_input(selected_input), "
            "set_output(selected_output), "
            "current_input(CurrentIn), "
            "current_output(CurrentOut), "
            "get_char(First), "
            "read_string(2, Chunk), "
            "read_line_to_string(Line), "
            "at_end_of_stream, "
            'write("tea"), '
            "nl, "
            "write(cake(slice)), "
            "flush_output, "
            "stream_property(In, current_input), "
            "stream_property(Out, current_output), "
            "close(In), "
            "close(Out).",
        )

        answers = solve_all(
            program(),
            (
                parsed.variables["CurrentIn"],
                parsed.variables["CurrentOut"],
                parsed.variables["First"],
                parsed.variables["Chunk"],
                parsed.variables["Line"],
            ),
            adapt_prolog_goal(parsed.goal),
        )

        assert len(answers) == 1
        current_in, current_out, first, chunk, line = answers[0]
        assert current_in != current_out
        assert (first, chunk, line) == (atom("a"), string("bc"), string("def"))
        assert output_path.read_text(encoding="utf-8") == "tea\ncake(slice)"

    def test_adapt_prolog_goal_rewrites_stream_term_io(
        self,
        tmp_path: Path,
    ) -> None:
        input_path = tmp_path / "terms.pltxt"
        output_path = tmp_path / "written-terms.pltxt"
        input_path.write_text(
            "% leading layout is skipped\n"
            "box(cake).\n"
            "/* block comments are layout */\n"
            "pair(tea, X).\n",
            encoding="utf-8",
        )
        input_atom = str(input_path).replace("\\", "\\\\").replace("'", "\\'")
        output_atom = str(output_path).replace("\\", "\\\\").replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- open('{input_atom}', read, In, [alias(term_input)]), "
            "read(In, First), "
            "read_term(In, Second, "
            "[variable_names(Names), variables(Vars), singletons(Singletons)]), "
            "read(In, Eof), "
            "close(In), "
            f"open('{input_atom}', read, CurrentIn, [alias(current_term_input)]), "
            f"open('{output_atom}', write, Out, [alias(term_output)]), "
            "set_input(CurrentIn), "
            "set_output(Out), "
            "read(CurrentFirst), "
            "read_term(CurrentSecond, []), "
            "write_term(Out, First, []), "
            "write(Out, '.'), "
            "nl, "
            "write_term(CurrentFirst, []), "
            "write('.'), "
            "nl, "
            "write_term(CurrentSecond, []), "
            "close(CurrentIn), "
            "close(Out).",
        )

        answers = solve_all(
            program(),
            (
                parsed.variables["First"],
                parsed.variables["Second"],
                parsed.variables["Names"],
                parsed.variables["Vars"],
                parsed.variables["Singletons"],
                parsed.variables["Eof"],
                parsed.variables["CurrentFirst"],
                parsed.variables["CurrentSecond"],
            ),
            adapt_prolog_goal(parsed.goal),
        )

        assert len(answers) == 1
        (
            first,
            second,
            names,
            vars_value,
            singletons,
            eof,
            current_first,
            current_second,
        ) = answers[0]
        assert first == term("box", "cake")
        assert isinstance(second, Compound)
        assert second == term("pair", "tea", second.args[1])
        assert names == logic_list([term("=", "X", second.args[1])])
        assert vars_value == logic_list([second.args[1]])
        assert singletons == logic_list([term("=", "X", second.args[1])])
        assert eof == atom("end_of_file")
        assert current_first == first
        assert current_second == term("pair", "tea", current_second.args[1])
        assert output_path.read_text(encoding="utf-8") == (
            "box(cake).\nbox(cake).\npair(tea, X)"
        )

    def test_adapt_prolog_goal_rewrites_term_writer_conveniences(
        self,
        tmp_path: Path,
    ) -> None:
        output_path = tmp_path / "writer-conveniences.pltxt"
        output_atom = str(output_path).replace("\\", "\\\\").replace("'", "\\'")
        parsed = parse_swi_query(
            f"?- read_term_from_atom('pair(X, Y, X, Z)', Term, "
            "[singletons(Singletons)]), "
            f"open('{output_atom}', write, Out, [alias(writer_output)]), "
            "writeq(Out, 'two words'), "
            "nl(Out), "
            "write_canonical(Out, '$VAR'(0)), "
            "nl(Out), "
            "writeln(Out, line(one)), "
            "set_output(writer_output), "
            "portray_clause(fact('$VAR'(1))), "
            "close(Out).",
        )

        answers = solve_all(
            program(),
            (parsed.variables["Term"], parsed.variables["Singletons"]),
            adapt_prolog_goal(parsed.goal),
        )

        assert len(answers) == 1
        parsed_term, singletons = answers[0]
        assert isinstance(parsed_term, Compound)
        assert singletons == logic_list(
            [
                term("=", "Y", parsed_term.args[1]),
                term("=", "Z", parsed_term.args[3]),
            ],
        )
        assert output_path.read_text(encoding="utf-8") == (
            "'two words'\nA\nline(one)\nfact(B).\n"
        )

    def test_adapt_prolog_goal_rewrites_term_read_write_options(self) -> None:
        parsed = parse_swi_query(
            "?- read_term_from_atom('pair(X, Y, X)', Term, "
            "[variable_names(Names), variables(Vars)]), "
            "write_term_to_atom(pair(tea, [cup]), Rendered, "
            "[quoted(true), ignore_ops(false)]).",
        )

        answers = solve_all(
            program(),
            (
                parsed.variables["Term"],
                parsed.variables["Names"],
                parsed.variables["Vars"],
                parsed.variables["Rendered"],
            ),
            adapt_prolog_goal(parsed.goal),
        )

        assert len(answers) == 1
        term_value, names, vars_value, rendered = answers[0]
        assert isinstance(term_value, Compound)
        assert term_value == term(
            "pair",
            term_value.args[0],
            term_value.args[1],
            term_value.args[0],
        )
        assert names == logic_list(
            [
                term("=", "X", term_value.args[0]),
                term("=", "Y", term_value.args[1]),
            ],
        )
        assert vars_value == logic_list([term_value.args[0], term_value.args[1]])
        assert rendered == atom("pair(tea, [cup])")

    def test_adapt_prolog_goal_rewrites_numbervars_and_write_numbervars(self) -> None:
        parsed = parse_swi_query(
            "?- Term = pair(X, box(Y), X), "
            "numbervars(Term, 0, End), "
            "write_term_to_atom(Term, Rendered, [numbervars(true)]), "
            "write_term_to_atom(Term, Canonical, [numbervars(false)]).",
        )

        answers = solve_all(
            program(),
            (
                parsed.variables["Term"],
                parsed.variables["End"],
                parsed.variables["Rendered"],
                parsed.variables["Canonical"],
            ),
            adapt_prolog_goal(parsed.goal),
        )

        assert answers == [
            (
                term(
                    "pair",
                    term("$VAR", 0),
                    term("box", term("$VAR", 1)),
                    term("$VAR", 0),
                ),
                num(2),
                atom("pair(A, box(B), A)"),
                atom("pair('$VAR'(0), box('$VAR'(1)), '$VAR'(0))"),
            ),
        ]

    def test_adapt_prolog_goal_rewrites_compound_reflection_predicates(self) -> None:
        parsed = parse_swi_query(
            "?- compound_name_arguments(box(tea, cake), Name, Arguments), "
            "compound_name_arguments(Built, box, [tea, cake]), "
            "compound_name_arity(pair(left, right), PairName, PairArity), "
            "compound_name_arity(Template, pair, 2).",
        )

        answers = solve_all(
            program(),
            (
                parsed.variables["Name"],
                parsed.variables["Arguments"],
                parsed.variables["Built"],
                parsed.variables["PairName"],
                parsed.variables["PairArity"],
                parsed.variables["Template"],
            ),
            adapt_prolog_goal(parsed.goal),
        )

        assert len(answers) == 1
        name, arguments, built, pair_name, pair_arity, template = answers[0]
        assert name == atom("box")
        assert arguments == logic_list(["tea", "cake"])
        assert built == term("box", "tea", "cake")
        assert pair_name == atom("pair")
        assert pair_arity == num(2)
        assert isinstance(template, Compound)
        assert template.functor == atom("pair").symbol
        assert len(template.args) == 2
        assert all(isinstance(argument, LogicVar) for argument in template.args)
        assert template.args[0] != template.args[1]

    def test_adapt_prolog_goal_rewrites_unifiability_predicates(self) -> None:
        parsed = parse_swi_query(
            "?- unifiable(pair(X, X), pair(tea, Y), Unifier), "
            "unify_with_occurs_check(Z, box(tea)).",
        )

        answers = solve_all(
            program(),
            (
                parsed.variables["X"],
                parsed.variables["Y"],
                parsed.variables["Unifier"],
                parsed.variables["Z"],
            ),
            adapt_prolog_goal(parsed.goal),
        )

        assert answers == [
            (
                parsed.variables["X"],
                parsed.variables["Y"],
                logic_list([
                    term("=", parsed.variables["X"], atom("tea")),
                    term("=", parsed.variables["Y"], atom("tea")),
                ]),
                term("box", "tea"),
            ),
        ]

    def test_adapt_prolog_goal_rewrites_term_hash_predicates(self) -> None:
        parsed = parse_swi_query(
            "?- term_hash(pair(X, X), FirstHash), "
            "term_hash(pair(Y, Y), SecondHash), "
            "term_hash(pair(X, Y), DifferentHash), "
            "term_hash(box(tea), 2, 1000, BoundedHash).",
        )

        answers = solve_all(
            program(),
            (
                parsed.variables["FirstHash"],
                parsed.variables["SecondHash"],
                parsed.variables["DifferentHash"],
                parsed.variables["BoundedHash"],
            ),
            adapt_prolog_goal(parsed.goal),
        )

        assert len(answers) == 1
        first, second, different, bounded = answers[0]
        assert first == second
        assert first != different
        assert isinstance(bounded, Number)
        assert 0 <= bounded.value < 1000

    def test_adapt_prolog_goal_rejects_unsupported_term_io_options(self) -> None:
        parsed_read = parse_swi_query(
            "?- read_term_from_atom('pair(X)', Term, [unknown(true)]).",
        )
        parsed_write = parse_swi_query(
            "?- write_term_to_atom(pair(tea), Atom, [quoted(maybe)]).",
        )

        assert (
            solve_all(
                program(),
                parsed_read.variables["Term"],
                adapt_prolog_goal(parsed_read.goal),
            )
            == []
        )
        assert (
            solve_all(
                program(),
                parsed_write.variables["Atom"],
                adapt_prolog_goal(parsed_write.goal),
            )
            == []
        )

    def test_adapt_prolog_goal_rewrites_term_equality_failures(self) -> None:
        parsed_unifiable = parse_swi_query("?- X \\= box(tea).")
        parsed_identical = parse_swi_query("?- X = box(tea), X \\== box(tea).")
        parsed_equal = parse_swi_query("?- X = box(tea), X \\= box(tea).")

        assert solve_all(
            program(),
            parsed_unifiable.variables["X"],
            adapt_prolog_goal(parsed_unifiable.goal),
        ) == []
        assert solve_all(
            program(),
            parsed_identical.variables["X"],
            adapt_prolog_goal(parsed_identical.goal),
        ) == []
        assert solve_all(
            program(),
            parsed_equal.variables["X"],
            adapt_prolog_goal(parsed_equal.goal),
        ) == []

    def test_adapt_prolog_goal_rewrites_dif_as_delayed_disequality(self) -> None:
        parsed = parse_swi_query(
            "?- dif(X, tea), X = cake, dif(Left, Right), "
            "Left = box(tea), Right = box(cake).",
        )
        parsed_failure = parse_swi_query("?- dif(X, tea), X = tea.")

        assert solve_all(
            program(),
            (
                parsed.variables["X"],
                parsed.variables["Left"],
                parsed.variables["Right"],
            ),
            adapt_prolog_goal(parsed.goal),
        ) == [(atom("cake"), term("box", "tea"), term("box", "cake"))]
        assert solve_all(
            program(),
            parsed_failure.variables["X"],
            adapt_prolog_goal(parsed_failure.goal),
        ) == []

    def test_adapt_prolog_goal_uses_else_branch_from_original_state(self) -> None:
        parsed = parse_swi_query(
            "?- (fail -> Result = then ; Result = else).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            parsed.variables["Result"],
            adapted,
        ) == [atom("else")]

    def test_adapt_prolog_goal_rewrites_between_generator(self) -> None:
        parsed = parse_swi_query(
            "?- between(1, 4, Value), succ(Value, Next), integer(Next), Next > 3.",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            (parsed.variables["Value"], parsed.variables["Next"]),
            adapted,
        ) == [
            (num(3), num(4)),
            (num(4), num(5)),
        ]

    def test_adapt_prolog_goal_rewrites_call_n(self) -> None:
        parsed = parse_swi_query(
            "?- call(member, Item, [tea, cake]).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            parsed.variables["Item"],
            adapted,
        ) == [atom("tea"), atom("cake")]

    def test_adapt_prolog_goal_rewrites_higher_order_list_builtins(self) -> None:
        loaded = load_swi_prolog_source(
            """
            small(1).
            small(2).
            increment(1, 2).
            increment(2, 3).
            increment(3, 4).
            push(Item, Acc, [Item|Acc]).

            ?- maplist(increment, [1,2,3], Ys),
               include(small, [1,2,3], Small),
               exclude(small, [1,2,3], Big),
               partition(small, [1,2,3], Yes, No),
               foldl(push, [a,b,c], [], Stack).
            """,
        )
        query = loaded.queries[0]
        adapted = adapt_prolog_goal(query.goal)

        assert solve_all(
            loaded.program,
            (
                query.variables["Ys"],
                query.variables["Small"],
                query.variables["Big"],
                query.variables["Yes"],
                query.variables["No"],
                query.variables["Stack"],
            ),
            adapted,
        ) == [
            (
                logic_list([2, 3, 4]),
                logic_list([1, 2]),
                logic_list([3]),
                logic_list([1, 2]),
                logic_list([3]),
                logic_list(["c", "b", "a"]),
            ),
        ]

    def test_adapt_prolog_goal_rewrites_apply_family_builtins(self) -> None:
        loaded = load_swi_prolog_source(
            """
            join4(A, B, C, joined(A, B, C)).
            convert(1, one).
            convert(3, three).
            pair_push(Left, Right, Acc, [pair(Left, Right)|Acc]).
            push(Item, Acc, [Item|Acc]).

            ?- maplist(join4, [a,b], [x,y], [1,2], Joined),
               convlist(convert, [1,2,3], Converted),
               foldl(pair_push, [a,b], [x,y], [], Folded),
               scanl(push, [a,b], [], Scanned).
            """,
        )
        query = loaded.queries[0]
        adapted = adapt_prolog_goal(query.goal)

        assert solve_all(
            loaded.program,
            (
                query.variables["Joined"],
                query.variables["Converted"],
                query.variables["Folded"],
                query.variables["Scanned"],
            ),
            adapted,
        ) == [
            (
                logic_list([term("joined", "a", "x", 1), term("joined", "b", "y", 2)]),
                logic_list(["one", "three"]),
                logic_list([term("pair", "b", "y"), term("pair", "a", "x")]),
                logic_list([logic_list(["a"]), logic_list(["b", "a"])]),
            ),
        ]

    def test_adapt_prolog_goal_rewrites_clpfd_callable_forms(self) -> None:
        parsed = parse_swi_query(
            "?- ins([X,Y], [1,2,3]), "
            "in(Z, [1,2,3,4,5,6]), "
            "#<(X,Y), "
            "#=(Z, +(X,Y)), "
            "all_different([X,Y]), "
            "labeling([], [X,Y,Z]).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            (parsed.variables["X"], parsed.variables["Y"], parsed.variables["Z"]),
            adapted,
        ) == [
            (num(1), num(2), num(3)),
            (num(1), num(3), num(4)),
            (num(2), num(3), num(5)),
        ]

    def test_adapt_prolog_goal_flattens_clpfd_sum_equality(self) -> None:
        parsed = parse_swi_query(
            "?- [X,Y] ins 1..3, "
            "Z in 4..6, "
            "X #< Y, "
            "Z #= X + Y + 1, "
            "labeling([], [X,Y,Z]).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            (parsed.variables["X"], parsed.variables["Y"], parsed.variables["Z"]),
            adapted,
        ) == [
            (num(1), num(2), num(4)),
            (num(1), num(3), num(5)),
            (num(2), num(3), num(6)),
        ]

    def test_adapt_prolog_goal_honors_labeling_order_options(self) -> None:
        parsed = parse_swi_query(
            "?- X in 1..3, "
            "labeling([down], [X]).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            parsed.variables["X"],
            adapted,
        ) == [num(3), num(2), num(1)]

    def test_adapt_prolog_goal_rewrites_clpfd_sum_global(self) -> None:
        parsed = parse_swi_query(
            "?- [X,Y,Z] ins 1..4, "
            "sum([X,Y,Z], #=, 6), "
            "X #< Y, "
            "Y #< Z, "
            "labeling([], [X,Y,Z]).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            (parsed.variables["X"], parsed.variables["Y"], parsed.variables["Z"]),
            adapted,
        ) == [
            (num(1), num(2), num(3)),
        ]

    def test_adapt_prolog_goal_rewrites_clpfd_scalar_product(self) -> None:
        parsed = parse_swi_query(
            "?- [X,Y] ins 0..4, "
            "scalar_product([2,3], [X,Y], #=, 12), "
            "X #< Y, "
            "labeling([], [X,Y]).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            (parsed.variables["X"], parsed.variables["Y"]),
            adapted,
        ) == [
            (num(0), num(4)),
        ]

    def test_adapt_prolog_goal_rewrites_clpfd_modeling_globals(self) -> None:
        parsed = parse_swi_query(
            "?- [I,X,Y,Z] ins 1..4, "
            "I #= 2, "
            "element(I, [X,Y,Z], 4), "
            "sum([X,Y,Z], #=<, 8), "
            "scalar_product([2,1,1], [X,Y,Z], #>, 8), "
            "all_different([X,Y,Z]), "
            "labeling([], [I,X,Y,Z]).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            (
                parsed.variables["I"],
                parsed.variables["X"],
                parsed.variables["Y"],
                parsed.variables["Z"],
            ),
            adapted,
        ) == [
            (num(2), num(1), num(4), num(3)),
            (num(2), num(2), num(4), num(1)),
            (num(2), num(3), num(4), num(1)),
        ]

    def test_adapt_prolog_goal_rewrites_clpfd_reification(self) -> None:
        parsed = parse_swi_query(
            "?- [X,Y] ins 1..2, "
            "(X #< Y) #<==> B, "
            "(#\\ B) #<==> NB, "
            "labeling([], [X,Y,B,NB]).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            (
                parsed.variables["X"],
                parsed.variables["Y"],
                parsed.variables["B"],
                parsed.variables["NB"],
            ),
            adapted,
        ) == [
            (num(1), num(1), num(0), num(1)),
            (num(1), num(2), num(1), num(0)),
            (num(2), num(1), num(0), num(1)),
            (num(2), num(2), num(0), num(1)),
        ]

    def test_adapt_prolog_goal_rewrites_common_list_predicates(self) -> None:
        parsed = parse_swi_query(
            "?- member(Item, [tea, cake]), "
            "append([Item], [jam], Combined), "
            "reverse(Combined, Reversed), "
            "sort([Item, jam, Item], UniqueSorted), "
            "msort([Item, jam, Item], Sorted), "
            "nth0(1, Reversed, ZeroBased), "
            "nth1(2, Reversed, OneBased), "
            "nth0(1, Reversed, ZeroRestBased, ZeroRest), "
            "nth1(2, Reversed, OneRestBased, OneRest), "
            "length(Reversed, Count).",
        )

        adapted = adapt_prolog_goal(parsed.goal)

        assert solve_all(
            program(),
            (
                parsed.variables["Item"],
                parsed.variables["Combined"],
                parsed.variables["Reversed"],
                parsed.variables["UniqueSorted"],
                parsed.variables["Sorted"],
                parsed.variables["ZeroBased"],
                parsed.variables["OneBased"],
                parsed.variables["ZeroRestBased"],
                parsed.variables["ZeroRest"],
                parsed.variables["OneRestBased"],
                parsed.variables["OneRest"],
                parsed.variables["Count"],
            ),
            adapted,
        ) == [
            (
                atom("tea"),
                logic_list(["tea", "jam"]),
                logic_list(["jam", "tea"]),
                logic_list(["jam", "tea"]),
                logic_list(["jam", "tea", "tea"]),
                atom("tea"),
                atom("tea"),
                atom("tea"),
                logic_list(["jam"]),
                atom("tea"),
                logic_list(["jam"]),
                num(2),
            ),
            (
                atom("cake"),
                logic_list(["cake", "jam"]),
                logic_list(["jam", "cake"]),
                logic_list(["cake", "jam"]),
                logic_list(["cake", "cake", "jam"]),
                atom("cake"),
                atom("cake"),
                atom("cake"),
                logic_list(["jam"]),
                atom("cake"),
                logic_list(["jam"]),
                num(2),
            ),
        ]

    def test_adapt_prolog_goal_preserves_unsupported_shapes(self) -> None:
        variable_indicator = LogicVar(id=1)
        bad_dynamic = relation("dynamic", 1)(variable_indicator)
        bad_abolish = relation("abolish", 1)(atom("memo"))
        bad_current = relation("current_predicate", 1)(atom("memo"))
        unknown = relation("unknown_builtin", 1)(atom("memo"))

        assert adapt_prolog_goal(bad_dynamic) is bad_dynamic
        assert adapt_prolog_goal(bad_abolish) is bad_abolish
        assert adapt_prolog_goal(bad_current) is bad_current
        assert adapt_prolog_goal(unknown) is unknown

    def test_adapt_prolog_goal_exposes_variable_indicator_forms(self) -> None:
        predicate_indicator = LogicVar(id=2)
        current_goal = relation("current_predicate", 1)(predicate_indicator)
        property_goal = relation("predicate_property", 2)(
            predicate_indicator,
            atom("defined"),
        )

        assert isinstance(adapt_prolog_goal(current_goal), FreshExpr)
        assert isinstance(adapt_prolog_goal(property_goal), FreshExpr)


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _invoke_with_fixtures(
    cls: type[Any],
    method_name: str,
    extra_args: tuple[Any, ...] = (),
) -> None:
    method = getattr(cls(), method_name)
    params = [p for p in inspect.signature(method).parameters if p != "self"]
    needs_tmp = "tmp_path" in params
    needs_cap = "capsys" in params
    kwargs: dict[str, Any] = {}
    if needs_tmp and needs_cap:
        out_buf = io.StringIO()
        err_buf = io.StringIO()
        with (
            tempfile.TemporaryDirectory() as td,
            redirect_stdout(out_buf),
            redirect_stderr(err_buf),
        ):
            kwargs["tmp_path"] = Path(td)
            kwargs["capsys"] = _CaptureFixture(out_buf, err_buf)
            method(*extra_args, **kwargs)
    elif needs_tmp:
        with tempfile.TemporaryDirectory() as td:
            kwargs["tmp_path"] = Path(td)
            method(*extra_args, **kwargs)
    elif needs_cap:
        out_buf = io.StringIO()
        err_buf = io.StringIO()
        with redirect_stdout(out_buf), redirect_stderr(err_buf):
            kwargs["capsys"] = _CaptureFixture(out_buf, err_buf)
            method(*extra_args, **kwargs)
    else:
        method(*extra_args)


def build_suite() -> Suite:
    """Collect all prolog-loader tests into a deterministic ``Suite``."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("Test") and isinstance(obj, type):
            for method_name, member in obj.__dict__.items():
                if not (method_name.startswith("test_") and callable(member)):
                    continue
                param = getattr(member, "_parametrize", None)
                if param is None:

                    def _call(
                        cls: type[Any] = obj, m: str = method_name
                    ) -> None:
                        _invoke_with_fixtures(cls, m)

                    suite.add(f"{obj.__name__}.{method_name}", _wrap(_call))
                else:
                    argnames, cases = param
                    multi = isinstance(argnames, (tuple, list)) or (
                        isinstance(argnames, str) and "," in argnames
                    )
                    for idx, case in enumerate(cases):
                        args = tuple(case) if multi else (case,)

                        def _call_p(
                            cls: type[Any] = obj,
                            m: str = method_name,
                            a: tuple[Any, ...] = args,
                        ) -> None:
                            _invoke_with_fixtures(cls, m, a)

                        suite.add(
                            f"{obj.__name__}.{method_name}-{idx}",
                            _wrap(_call_p),
                        )
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
