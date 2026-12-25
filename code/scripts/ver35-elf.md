# Passive native loader projection

`ver35_elf.project_elf64(data, architecture=...)` consumes immutable bytes and
trusted expected architecture. It returns exact SHA-256/length, a versioned
profile, the reviewed interpreter and ordered unique DT_NEEDED sonames. It
opens no files, executes no command, loads no DSO and consults no host search
path. The initial profiles cover dynamic glibc ELF64 Linux x86_64/aarch64;
static executables, other loaders/ABIs and unknown directives are unsupported.

The parser bounds file/program/dynamic/string metadata, checks segment ranges,
rounded LOAD-page overlap and mapped program-table identity, and resolves the
dynamic table and dependency strings through actual LOAD mappings. It ignores
section tables as loader authority. RPATH/RUNPATH, audit/filter/auxiliary
directives, text relocations, executable stack, writable-executable LOADs,
unknown flags and malformed/duplicate sonames are refused.

This is a loader-requirement projection, not a valid-instruction/relocation
proof or capability certificate. Init/fini arrays and other native startup
code are not proved safe by reading their metadata. Resolve the returned names
and loader only to independently authenticated approved runtime bytes, qualify
their recursive closure, and stage immutable inputs under the first-instruction
observer before candidate execution. No host ldd or loader fallback is allowed
for an unsupported candidate. Source/evidence/policy/behavior/hardware checks
remain separate; F13 is unavailable.

See [VER35i](../specs/VER35i-passive-native-projection.md), including the mapping
granules and explicit limits. Tests use harmless metadata fixtures, never native
execution:

```sh
python3 -m unittest discover -s code/scripts/tests -p test_ver35_elf.py
```

The standalone main delivery (#21993) preserves the reviewed production parser.
Its CI-S16-compatible controls use direct byte fixtures and closed-argument /
frozen-record checks. Real64MiB original-file and512-slot dynamic-table maxima
and+1 replace historical changes to global parser limits. No host functions or
imported modules are replaced. These unit controls do not establish runtime
denial of ambient services; outer confinement remains a separate obligation.
The raw section inventory #21405 follows this dependency; the already merged
loader-request journal is a distinct data contract.
