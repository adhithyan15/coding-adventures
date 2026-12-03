# D174 Windows toolchain path pin

The positive-runner preflight now asks the already selected effective `rustc`
for its sysroot and target-libdir in the existing bounded query slot. It may
admit one exact, canonical, reparse-free `<sysroot>\bin` entry in the Windows
`PATH`, after the inherited entries match exactly and in order. This
accommodates only the newly observed toolchain-bin spelling after
active-compiler validation; path prefixes, siblings, aliases, and external
`LD_LIBRARY_PATH` entries remain refused. Linux's existing sysroot-lib rule
and Darwin's command path are unchanged.

The bounded Windows refusal test now expects the existing `LD_LIBRARY_PATH`
diagnostic while still requiring an external entry to be refused. Linux local
checks pass; native Windows path-identity tests and fresh D174 native acceptance
remain pending. No evidence replay or Windows acceptance is claimed.
