# LANG46a: ARM64 in-process byte compilation refuses unresolved relocations

Related finding: #22944. This is a bounded correction to LANG46's ARM64 byte
interfaces, not a host execution, memory-safety or package-coverage qualification.

`compile_module_to_arm64_bytes` and `compile_typed_module_to_arm64_bytes`
return a self-contained user-function text image or an error. They must not
discard external branch relocations or global address relocations and present
the resulting placeholders as callable code. Both entry points return the typed
`AotError::UnresolvedInProcessRelocations` with the two relocation counts when
either class remains after internal calls have been resolved.

The in-process image contains only user functions. It does not inject or expose
the synthetic GC entry wrapper or registration function used by object output.
Those functions themselves require runtime linking, even when the user's scalar
functions are self-contained. Reserved GC function/entry names remain refused.
Internal calls retain the existing checked relative-branch fixups. This does not
link external symbols, provide a globals allocation or permit GC/runtime use.
No successful byte result is an arbitrary-byte execution safety certificate.

Object-producing APIs keep their existing GC wrapper, registration metadata,
external symbols and global relocations for the system linker. Their contract
and runtime archives are unchanged.

Architecture-neutral regressions first show that untyped Twig Fibonacci and
explicit runtime-I/O/global-access IIR are currently returned as bytes. The repair
must refuse both byte APIs where applicable. Positive scalar and internal-call
controls must still compile, with no synthetic entry offsets. Object-path
controls retain linker metadata and wrapper offsets. Tests inspect results;
they never execute unresolved bytes. An Apple Silicon test additionally checks
safe refusal before any in-process call, retaining actual scalar execution as a
separate host-dependent control. No Linux test claims Apple Silicon execution.
