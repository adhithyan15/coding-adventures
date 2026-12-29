"""The closed Spec 13 taxonomy, checked against the shared fixtures."""

import json
from pathlib import Path

from _scratch import scratch
from coding_adventures_test_bootstrap import (
    Suite,
    raises,
    register_namespace,
    run_main,
)

from coding_adventures_ca_capability_analyzer.manifest import (
    load_manifest,
    normalize_capability,
)
from coding_adventures_ca_capability_analyzer.taxonomy import (
    TAXONOMY,
    is_valid_pair,
    is_valid_target,
)

_FIXTURES = (
    Path(__file__).resolve().parents[4] / "specs/fixtures/capability-security-v1"
)
_SAMPLE_TARGETS = {"hid": "1050:0407", "serial": "COM3", "bluetooth": "*"}


def _fixture(name: str) -> dict:
    return json.loads((_FIXTURES / name).read_text(encoding="utf-8"))


def _entry(category: str, action: str, target: str) -> dict:
    return {"category": category, "action": action, "target": target}


def test_exactly_36_valid_and_270_invalid_pairs() -> None:
    taxonomy = _fixture("taxonomy.json")
    valid = invalid = 0
    for category, allowed in taxonomy["categories"].items():
        for action in taxonomy["all_actions"]:
            want = action in allowed
            assert is_valid_pair(category, action) == want, f"{category}:{action}"
            entry = _entry(category, action, _SAMPLE_TARGETS.get(category, "default"))
            if want:
                assert normalize_capability(entry)
                valid += 1
            else:
                with raises(ValueError, match="Unknown capability"):
                    normalize_capability(entry)
                invalid += 1
    assert (valid, invalid) == (36, 270)
    assert sorted(TAXONOMY) == sorted(taxonomy["categories"])


def test_shared_target_grammar_vectors() -> None:
    targets = _fixture("targets.json")
    assert len(targets["valid"]) >= 40
    assert len(targets["invalid"]) >= 100
    for category, action, target in targets["valid"]:
        assert is_valid_target(category, action, target), (category, target)
        assert normalize_capability(_entry(category, action, target))
    for category, action, target in targets["invalid"]:
        assert not is_valid_target(category, action, target), (category, target)
        with raises(ValueError):
            normalize_capability(_entry(category, action, target))


@scratch
def test_one_bad_entry_rejects_the_whole_manifest(tmp_path: Path) -> None:
    path = tmp_path / "required_capabilities.json"
    bad_entries = [
        _entry("device", "write", "default"),
        _entry("camera", "read", "default"),
        _entry("audio", "read", "default"),
        _entry("process", "exec", "x"),
        _entry("dynamic", "eval", "x"),
        {"category": "audio", "action": "write"},
        {"category": "fs", "action": "read", "target": 7},
        {"category": "fs", "action": "read", "target": ""},
        {"category": "fs"},
        "filesystem:read",
        "fs:watch",
        "audio:write",
        "clipboard:read:*",
        "fs:read:",
        "",
        12345,
        None,
        ["fs:read"],
    ]
    for bad in bad_entries:
        path.write_text(
            json.dumps({"version": 1, "capabilities": ["fs:read", bad]}),
            encoding="utf-8",
        )
        with raises(ValueError):
            load_manifest(path)


def test_tables_cannot_be_widened() -> None:
    for attempt in (
        lambda: TAXONOMY.__setitem__("audio", ("read",)),
        lambda: TAXONOMY["audio"].append("read"),
    ):
        with raises((AttributeError, TypeError)):
            attempt()
    assert not is_valid_pair("audio", "read")


def test_strings_and_browser_storage() -> None:
    assert normalize_capability("audio:write:default") == "audio:write"
    assert normalize_capability("fs:read:/etc/hosts") == "fs:read:/etc/hosts"
    for entry in (
        _entry("fs", "read", "web-storage:progress"),
        "fs:read:web-storage:progress",
    ):
        assert normalize_capability(entry) == "fs:read:web-storage:progress"


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "ca-capability-analyzer/test_taxonomy", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
