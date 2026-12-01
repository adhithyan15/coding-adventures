# Changelog entry 1: initial lisp-compiler port

Port the Lisp S-expression to bytecode compiler to Dart: special
forms, TCO calls, quoted data, and jump patching — 60 tests (48
reference mirrors), 95%+ coverage, fuzz-clean.
