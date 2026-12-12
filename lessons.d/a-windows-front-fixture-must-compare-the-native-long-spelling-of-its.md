---
category: Cross-platform & Windows BUILD_windows
---

# A Windows front fixture must compare the native long spelling of its temporary root

The Windows `where.exe` / PowerShell front can report a PATH executable using
the filesystem's long directory spelling even when Go's `t.TempDir()` returned
an 8.3 short alias. Comparing argv0 and an explicit path binding to a fixture
assembled from that short alias then fails, although the front chose the right
first candidate.

For an owned temporary directory, query `GetLongPathNameW` and derive every
compared child path (candidate, binding, log and broken-first control) from that
one result. Require an ordinary drive-letter DOS path; a nonempty volume name
alone also admits UNC and device paths. Verify the result names the same
existing directory and that the fixture path contains no reparse component.
Keep production path comparisons and alias policy unchanged; this is a
test-fixture spelling correction.
