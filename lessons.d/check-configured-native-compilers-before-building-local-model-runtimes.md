---
category: Native extensions & FFI
---

# Check configured native compilers before building local model runtimes

The Cloud shell exported `CC=clang`, but only GCC's `cc` and `c++` were
installed. Building the pinned llama-cpp-python runtime failed during CMake
configuration before compiling any code. Inspect the configured compiler and
available executables first; bind `CC=/usr/bin/cc` and `CXX=/usr/bin/c++` for
this build rather than installing an unrelated compiler or changing the shell.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
