## 0.5.2

- Windows manifest parent checks now treat drive and UNC prefixes as path syntax and inspect them only after the root separator is present. Drive-relative paths are refused before any metadata probe. The junction regression test converts only recognized verbatim drive and UNC paths to command-shell spellings.
