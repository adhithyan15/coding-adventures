## 0.5.2

- Windows manifest parent checks now treat drive and UNC prefixes as path syntax and inspect them only after the root separator is present. Drive-relative paths are refused before any metadata probe. Parent components are probed as a stream using one growing path buffer, avoiding quadratic retained prefix clones while preserving early return when a read/remove parent is absent. The junction regression test converts only recognized verbatim drive and UNC paths to command-shell spellings.
