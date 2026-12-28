### Fixed — a named pipe at the manifest path no longer hangs `parse_path`

Opening a FIFO with no writer waits for ever, and `parse_path` opened the
path before asking what it was (CWE-400). This closes the known gap recorded
in the entries above. The path is now checked before it is opened, and the
open handle is still checked afterwards. On Linux, Android and Apple targets
listed in `src/open.rs`, the open also passes `O_NONBLOCK` and `O_NOCTTY`,
so a pipe swapped in between the check and the open does not block. Other
targets keep that one race. A link to a regular file is still read; a link
to anything else is `NotARegularFile`. No new dependency and no `unsafe`.
