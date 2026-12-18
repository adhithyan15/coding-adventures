"""Unified TAP v14 test runner for python build-tool."""

from __future__ import annotations

import test_cache
import test_ci_gate_selection
import test_ci_workflow
import test_cli
import test_cli_new_features
import test_discovery
import test_executor
import test_gitdiff
import test_gitexec
import test_glob_match
import test_graph_diff
import test_hasher
import test_new_resolver_features
import test_plan
import test_reporter
import test_resolver
import test_source_input_registry
import test_starlark_evaluator
import test_toolchain_detection
import test_validator
from _harness import register_module
from coding_adventures_test_bootstrap import Suite, run_main


def build_suite() -> Suite:
    """Collect all python build-tool test modules into one Suite."""
    suite = Suite()
    for mod in (
        test_cache,
        test_ci_gate_selection,
        test_ci_workflow,
        test_cli,
        test_cli_new_features,
        test_discovery,
        test_executor,
        test_gitdiff,
        test_gitexec,
        test_glob_match,
        test_graph_diff,
        test_hasher,
        test_new_resolver_features,
        test_plan,
        test_reporter,
        test_resolver,
        test_source_input_registry,
        test_starlark_evaluator,
        test_toolchain_detection,
        test_validator,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
