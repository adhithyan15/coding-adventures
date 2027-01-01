"""Run the tape showcase checks with the repository's bootstrap harness."""

import json

from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main
from turing_tape_showcase import compare, parse_description, report


def counts(_ctx):
    observations = report()["unary_extension"]
    assert [case["row_comparisons"] for case in observations] == [
        134,
        392,
        162,
        4032,
        258,
        16512,
    ]
    for case in observations:
        assert case["head_moves"] == 129
        assert case["visited_cells"] == 130
        assert case["nonblank_cells"] == 129
        assert case["index_lookups"] == 130
        assert case["index_build_rows"] == case["rows"]
        assert case["stop"] == "no transition"
    return PASS


def tape_and_budget(_ctx):
    evidence = report()
    complete, prefix = evidence["erase_and_revisit"], evidence["bounded_prefix"]
    assert complete["tape"] == ((-1, "0"),)
    assert complete["visited_cells"] == 2
    assert [step["read"] for step in complete["steps"]] == ["1", "_", "_"]
    assert [step["write"] for step in complete["steps"]] == ["_", "0", "_"]
    assert [step["next_head"] for step in complete["steps"]] == [-1, 0, 0]
    assert complete["stop"] == "no transition"
    assert prefix["steps"] == complete["steps"][:2]
    assert prefix["stop"] == "step limit"
    empty, scan, index = compare(
        parse_description('{"initial":"start","rows":[]}'), "_", 0
    )
    assert not empty.steps and not empty.tape
    assert empty.visited_cells == 1 and empty.stop == "step limit"
    assert scan.row_comparisons == index.index_lookups == 0
    return PASS


def invalid_description(_ctx):
    definition = {"initial": "start", "rows": [["start", "_", "1", 1, "done"]]}
    for invalid in (
        {},
        {"initial": "", "rows": []},
        {"initial": "start", "rows": [definition["rows"][0][:4]]},
        {"initial": "start", "rows": [["start", "_", "1", True, "done"]]},
        {"initial": "start", "rows": [definition["rows"][0]] * 2},
    ):
        with raises(ValueError):
            parse_description(json.dumps(invalid))
    with raises(ValueError):
        compare(parse_description(json.dumps(definition)), "", -1)
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add("turing-tape/dispatch-counts", counts)
    suite.add("turing-tape/tape-and-budget", tape_and_budget)
    suite.add("turing-tape/invalid-description", invalid_description)
    raise SystemExit(run_main(suite))
