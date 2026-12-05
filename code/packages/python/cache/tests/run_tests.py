"""Combined TAP v14 test runner for cache."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from _bootstrap_helpers import register_test_classes  # noqa: E402
from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_cache import (  # noqa: E402
    TestAddressDecomposition,
    TestCacheEdgeCases,
    TestCacheInvalidation,
    TestCacheRead,
    TestCacheWrite,
    TestDirtyEviction,
)
from test_cache_line import (  # noqa: E402
    TestCacheLineCreation,
    TestCacheLineFill,
    TestCacheLineInvalidate,
    TestCacheLineRepr,
    TestCacheLineTouch,
)
from test_cache_set import (  # noqa: E402
    TestCacheConfigValidation,
    TestCacheSetAccess,
    TestCacheSetAllocate,
    TestCacheSetLookup,
    TestDirectMappedSet,
    TestLRUReplacement,
)
from test_hierarchy import (  # noqa: E402
    TestHarvardArchitecture,
    TestHierarchyRead,
    TestHierarchyUtilities,
    TestHierarchyWrite,
    TestNoCacheHierarchy,
)
from test_stats import (  # noqa: E402
    TestCacheStatsBasics,
    TestCacheStatsRates,
    TestCacheStatsRepr,
    TestCacheStatsReset,
)


def build_suite() -> Suite:
    """Register all cache tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    register_test_classes(
        suite,
        "test_cache",
        TestAddressDecomposition,
        TestCacheRead,
        TestCacheWrite,
        TestDirtyEviction,
        TestCacheInvalidation,
        TestCacheEdgeCases,
    )
    register_test_classes(
        suite,
        "test_cache_line",
        TestCacheLineCreation,
        TestCacheLineFill,
        TestCacheLineTouch,
        TestCacheLineInvalidate,
        TestCacheLineRepr,
    )
    register_test_classes(
        suite,
        "test_cache_set",
        TestCacheConfigValidation,
        TestCacheSetLookup,
        TestCacheSetAccess,
        TestCacheSetAllocate,
        TestLRUReplacement,
        TestDirectMappedSet,
    )
    register_test_classes(
        suite,
        "test_hierarchy",
        TestHierarchyRead,
        TestHarvardArchitecture,
        TestHierarchyWrite,
        TestNoCacheHierarchy,
        TestHierarchyUtilities,
    )
    register_test_classes(
        suite,
        "test_stats",
        TestCacheStatsBasics,
        TestCacheStatsRates,
        TestCacheStatsReset,
        TestCacheStatsRepr,
    )
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
