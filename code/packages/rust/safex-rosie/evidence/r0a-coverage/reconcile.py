"""Pure reconciliation of this frozen LLVM export and annotated source report.

No files, processes, compiler or test runner are accessed by this module.
An external development caller supplies the already decoded source selection
and annotated text. This is an artifact calculation, not a general reimplementation
of LLVM's coverage algorithm or a production library entry point.
"""

import re
from collections import defaultdict


def reconcile(selection, annotated):
    source = selection["files"][0]["filename"]
    groups = defaultdict(dict)
    for function in selection["functions"]:
        source_id = function["filenames"].index(source)
        regions = [r for r in function["regions"] if r[5] == source_id]
        # These 56 instantiations have 28 distinct first source extents.
        # Each extent occurs in both the integration and cfg(test) object.
        key = tuple(regions[0][:4])
        for first, _col, last, end_col, count, _file, _expanded, kind in regions:
            if kind != 0:  # Only the export's ordinary code regions.
                continue
            # A region ending at column one stops before that source line.
            for line in range(first, last + 1 - (end_col == 1)):
                groups[key][line] = max(groups[key].get(line, 0), count)
    union = defaultdict(list)
    for key, lines in groups.items():
        for line, count in lines.items():
            union[line].append((key, count))
    rows = {}
    for text in annotated.splitlines():
        match = re.match(r"^\s*(\d+)\|\s*([0-9]+(?:\.[0-9]+)?[kMGT]?)\|", text)
        if match:
            line, value = int(match[1]), match[2]
            assert line not in rows, "expected unique rendered source rows"
            rows[line] = value != "0"
    result = {
        "function_instantiations": len(selection["functions"]),
        "source_extent_groups": len(groups),
        "group_line_sum": sum(len(g) for g in groups.values()),
        "group_covered_line_sum": sum(sum(n > 0 for n in g.values()) for g in groups.values()),
        "union_lines": len(union),
        "union_covered_lines": sum(any(n > 0 for _, n in entries) for entries in union.values()),
        "annotated_unique_lines": len(rows),
        "annotated_covered_lines": sum(rows.values()),
        "overlaps": [
            {"line": line, "group_count": len(entries),
             "covered": [n > 0 for _, n in entries]}
            for line, entries in sorted(union.items()) if len(entries) > 1
        ],
    }
    summary = selection["files"][0]["summary"]["lines"]
    assert result["group_line_sum"] == summary["count"]
    assert result["group_covered_line_sum"] == summary["covered"]
    assert result["union_lines"] == result["annotated_unique_lines"]
    assert result["union_covered_lines"] == result["annotated_covered_lines"]
    return result
