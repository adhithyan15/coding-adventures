# Independently observed pure seccomp program

ver35_seccomp.inspect_pure_installation(trace_bytes, argv=trusted_argv) is a pure
data checker for the x86_64 rcg-baseline-1 profile. It assumes the caller supplies
the independently captured trace; a hash does not authenticate trace origin.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_seccomp.py

Strict single-subject framing must cover expected exec through normal exit0.
Exactly one successful TSYNC filter installation and an earlier successful
no-new-privileges setup are required. The complete 28-instruction strace BPF
listing is decoded into bounded classic BPF words and compared with a separately
authored closed program. Every opcode, operand and jump must agree. Unknown,
abbreviated, alternate or failed installations refuse. No candidate marker
selects the boundary, and no package filter generator is imported.

The profile checks x86_64 architecture, denies other syscall numbers, limits
write to fd1/2, forbids executable mmap and allows only wake futex operations.
Every post-install call must also have a supported narrow argument spelling.
The observer profile recognizes anonymous private allocator mappings only;
unknown forms remain refusals even if the kernel filter might permit them.

The real installed-validator trace matches the observed program at record94,
followed by27 writes and exit_group. Its94 earlier startup records remain
not-evaluated. A result identifies trace/program bytes and bounded post-install
agreement; it does not certify startup, entry coverage, memory/vDSO effects,
source/tools, generated interfaces or release eligibility. The single-subject,
no-signal trace and protected observer/root are explicit input premises for
interpreting the observed program before the kernel copies it. Capability
verdict and eligibility remain not-evaluated; F13 stays unavailable.
See VER35t and #21220.
