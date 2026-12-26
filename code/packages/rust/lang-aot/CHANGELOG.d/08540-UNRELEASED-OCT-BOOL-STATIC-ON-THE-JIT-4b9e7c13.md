## Unreleased — an Oct `bool` static runs on the JIT column

Two Oct rows in `lang_matrix` hold every column, the JIT included, to a `static f: bool` that stores a comparison's result and is loaded back: once only branched on, once copied into a second static. Oct types every `global_load` `i64`, and the compiled load aborted on the `Bool` with `CompiledKindMismatch`.
