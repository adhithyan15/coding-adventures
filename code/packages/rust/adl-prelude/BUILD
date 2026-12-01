load("code/packages/starlark/library-rules/rust_library.star", "rust_library")

_targets = [
    rust_library(
        name = "adl-prelude",
        srcs = ["src/**/*.rs", "tests/**/*.rs"],
        deps = ["lean-kernel", "pif-writer", "sha256", "pif-check"],
    ),
]
