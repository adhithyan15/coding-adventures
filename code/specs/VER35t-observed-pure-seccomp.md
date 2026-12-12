# VER35t — Independently observed pure seccomp installation

Work item #21220. Parent VER35s/VER35m and #21161/#21189. This pure data
checker assumes its caller supplies the independently captured trace and exact
trusted launch context. Trace hashes alone do not authenticate that origin.

Reuse strict single-subject framing. Require a normal exit0 and exactly one
seccomp syscall with SET_MODE_FILTER, FILTER_FLAG_TSYNC, a complete28-instruction
classic BPF program and successful return0. Require an earlier successful exact
PR_SET_NO_NEW_PRIVS call. Reject any PR_SET_SECCOMP alternative and unknown,
abbreviated, failed or multiple filter installations. No candidate stdout or
ARMED marker selects a phase. The observed kernel installation is the boundary.

Decode only the closed strace BPF_STMT/BPF_JUMP grammar for LD|W|ABS, RET|K,
JMP|K|JEQ and JMP|K|JSET, with bounded unsigned operands and byte jump offsets.
Normalize to classic BPF words. Compare all words against a separately authored,
reviewed x86_64 rcg-baseline-1 pure program: architecture c000003e or KILL,
syscall numbers write1/mmap9/munmap11/brk12/futex202/exit_group231 only, default
KILL_PROCESS. Write checks arg0 low word at offset16 for fd1/2. Mmap checks
arg2 low word at offset32 for no PROT_EXEC bit4. Futex checks arg1 low word at
offset24 for WAKE1 or WAKE_PRIVATE129. All comparisons and jumps, including
terminal kill/allow and branch offsets, must match; alternate programs refuse
even when possibly equivalent. Do not import the candidate/shared filter
generator. Document independent instruction/control-flow reasoning inline.

Report the normalized instruction-byte identity using little-endian HBBI words.
Equality to this closed expected program provides a finite reviewed profile,
not a general BPF verifier or proof of the kernel/compiler/tracer. The single
subject/no-signal structural profile and protected observer/root are explicit
premises for reading the program before the kernel copies it. Do not assume
this interpretation generalizes to concurrent mutation or other architectures.

After installation, inspect every syscall under a deliberately narrow supported
argument spelling: write(fd1/2, quoted bytes or pointer, unsigned count),
brk(pointer), munmap(pointer, positive length), anonymous private mmap(pointer,
positive length, PROT_NONE or READ/WRITE flags only, PRIVATE|ANONYMOUS, -1, 0),
wake-only futex(pointer, WAKE/WAKE_PRIVATE or1/129, unsigned count), exit_group.
Pointers are NULL or bounded lowercase hex; unsigned integers are bounded64bit
canonical decimal or hex. Split only structurally complete top-level arguments.
Unknown calls, flags or argument forms refuse. This recognition is narrower
than the kernel baseline and must not treat an unresolved form as allowed.

Return trace/program identities, install position and post-install syscall
counts. Earlier startup records remain explicitly not-evaluated, without any
resource/permission approval. Capability verdict and eligibility remain
not-evaluated. This check does not establish library entry coverage, purity of
startup, vDSO/memory effects, complete static/generated interfaces, provenance,
Warrant or artifact approval. F13 remains unavailable.

Tests use harmless complete trace text and mutated architecture/default action/
jump/fd/mmap/futex/flags/status/length/unknown forms, marker-independent boundary,
unknown post-install operations and argument refusal. Check the separately
captured installed diagnostic without running new native code. No host tool or
file operation in the pure API; optional CLI reads only a bounded exact trace
through the existing hardened descriptor reader and requires trusted argv JSON.
Independent security review before push. No registry/account/key operation.
