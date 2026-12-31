- **Lane-loader toolchain-version fixtures follow the manifest.** The digest and loader tests now read `toolchain.version` from the parsed manifest, mutate only that field, and assert that every unrelated field is preserved. The digest test covers the two observed manifest versions (`3.12.14` and `3.13.18`) plus a third synthetic version, while retaining the toolchain-name sensitivity check.

