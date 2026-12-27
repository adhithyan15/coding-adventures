---
category: Rust
---

# Native compiler temporary files need a separate measured workspace allowance

### What went wrong

A sequential native test plan reduced its remaining workspace allowance after checkout and dependency fetching were complete. Compilation still consumed temporary filesystem blocks that were not visible as retained target files. The monitor correctly stopped the owned process when this allowance was exceeded. This was a resource-stop result, not a failed product assertion.

### What to do differently

Budget compiler temporary and unlinked-file peaks separately from checkout growth. Measure total free-space change as well as visible target and evidence blocks; an output directory setting alone does not account for every transient allocation. Preserve the stopped run and its actual owning exit. Review a corrected bound against physical free space and the disk floor, then use a fresh target when the interrupted target has no admissible reuse receipt. Do not erase the old target, reinterpret the stop as a product result, or relax correctness assertions.
