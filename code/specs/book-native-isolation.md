# Native Books filesystem isolation (#20405)

TeX's `openin_any=p` does not govern every native PDF stream or SVG decoder
read. The canonical Linux Books driver must put the complete converter and
latexmk/XeTeX/xdvipdfmx process trees behind an operating-system boundary.

## Inputs and execution

Before native execution, copy only tracked, regular public book inputs, shared
TeX files and font data into a fresh private staging tree. Reject symlinks,
special files and paths outside the selected roots. Overlay the generated TeX
compile inputs there; do not mount the checkout, Git metadata, credentials or
the caller's home. The existing explicit static-fixture test root may supply
untracked public inputs, but normal production builds must use Git's inventory.

On Linux require Bubblewrap and working unprivileged namespaces. Every native
invocation gets a new user, PID and network namespace, read-only installed
system tools/data and staged shared resources, a writable private book, fresh
`/tmp`, `/dev` and `/proc`, and a cleared environment. Supply only fixed tool
paths, private home/cache locations and the existing paranoid TeX policies.
Every native invocation receives `/dev/null` as stdin: an inherited descriptor
can expose caller data through `/proc/self/fd/0` even without a host path mount.
Keep `latexmk -norc`, the trusted rc and disabled shell escape. Missing tools
or an unavailable boundary must fail closed without running on the host.
Non-Linux runs retain their existing behavior and explicitly report that this
Linux isolation guarantee is unavailable.

Converter arguments must name validated paths inside the private book. All
native calls have finite timeouts. Killing their namespace must kill remaining
children. Keep Bubblewrap's trusted C PID-1 reaper; native commands must not run
as namespace PID 1 because their exec transitions or code may clear their own
parent-death signal. Each invocation has a dedicated trusted Python supervisor
which becomes a subreaper, owns only this invocation's children, kills remaining
owned children, and reaps them before reporting completion. Subreaper state must
not affect the importing caller or its unrelated children.

Launch that worker with isolated Python startup, a cleared environment and
empty stdin. Install its parent-death cancellation handler, check both required
`prctl` calls, and compare its parent PID against the original caller's supplied
PID before starting Bubblewrap. Parent death and ordinary cancellation must
enter bounded cleanup. Keep the existing 120/900-second native execution
budgets; use a separate finite supervisor/cleanup grace and fail closed if
cleanup cannot be confirmed. Distinguish execution timeout, native exit failure,
supervisor failure and success in a bounded private result channel. No native
process may inherit that result descriptor. Completion/export requires the
worker's success and finished cleanup; an outer supervisor timeout is a failure.

Real tests must cover a native command clearing its own parent-death signal,
successful calls without adopted zombies, and caller cancellation in addition
to the synchronized survival controls. Do not change host namespace policy,
AppArmor or sysctls to enable a build. An explicit stub-test bypass requires both the existing self-test gate
and an explicit fixture root; it is forbidden for production books.

## Outputs

Native tools never receive a writable checkout mount. After a successful
compile, the trusted host driver may export only `book.pdf` and `book.log` to
the original book directory. Require regular files, a nonempty PDF with its
header, no symlink destination and no tracked destination. Copy atomically;
never copy auxiliary files, arbitrary native-selected paths or figure outputs
back. Keep the manifest's existing source-directory contract and append only
after a successful compile and export. Remove staging on exit.

Stream PDF/log exports in fixed-size chunks; native-controlled output sizes
must not cause proportional allocations in the trusted host process. Validate
both opened regular-file descriptors, PDF prefix/nonempty log and protected
destinations before publishing either artifact. Finish both temporary copies
before replacing their named outputs, and clean temporary files on failure.
Do not impose an arbitrary page or artifact-size limit on course length.

## Acceptance

* Real ordinary TeX, shared inputs, fonts and SVG conversion remain functional.
* A test-owned external sentinel reaches an unrestricted PDF stream control
  even with paranoid TeX reads; the production driver cannot disclose it.
  Inspect PDF streams, not merely extracted visible text.
* Native tests observe unavailable host-private files, cleared credentials,
  read-only public resources, private writable outputs and no host-loopback
  network access. Missing Bubblewrap/namespaces fail, never fall back.
* Unit tests cover staging allowlists, tracked inventory, links, path traversal,
  command construction, output validation and protected export destinations.
  A child-only memory-limited sparse-artifact test verifies bounded host export
  memory. A real-driver PDF-stream fixture uses a test-owned regular stdin file
  to prove that private descriptor content cannot reach a production PDF.
* The timeout regression must first prove its native descendant started. Gate
  its output on a host-owned release token written only after timeout handling
  returns, so a delayed host waiter cannot mistake pre-timeout output for a
  surviving child. Include a live-child release control, delayed-host-wait
  coverage, and a fault control that deliberately omits timeout cleanup and
  must be detected. Keep startup and observation waits bounded; preserve the
  production timeout, isolation flags, and refusal assertions.
* Existing Bash guard/compatibility and real TeX policy suites still pass.
  Compile all 23 books and run the unchanged warning baseline locally before
  considering this issue ready for publication.

## CI TeX dependency readiness

Install `texlive-lang-arabic` in the same distribution-managed transaction as
the other TeX packages; it supplies `bidi.sty`. Do not overlay a newer upstream
bidi on an older LaTeX base. Before native checks, require the base, Arabic and
XeTeX packages to be installed, log their versions, require readable regular
TeX assets, and confirm the resolved bidi file belongs to the Arabic package.
The existing real bilingual contents/table fixture remains the compatibility
check; a successful filename lookup alone is insufficient. Keep the bounded
installer, cache integrity, warning baselines and sandbox controls unchanged.
