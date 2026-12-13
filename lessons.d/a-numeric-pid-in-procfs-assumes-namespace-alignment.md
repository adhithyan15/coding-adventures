---
category: Security boundaries
---

# A numeric PID in procfs assumes namespace alignment

The first pinned-reader design opened `/proc/<os.getpid()>/fd` under an explicit
trusted current-process procfs premise. A procfs mount from another PID namespace
can violate that alignment: a post-open inode check would refuse afterward but
cannot prevent invoking another process's special FD first.

Use a dedicated fixed `/proc/self/fd` opener. Hold `/proc` without following
links, deliberately follow only the trusted kernel `self` directory magic link
with `O_DIRECTORY`, then open `fd` without following links. Keep all candidate
ancestors/leafs no-follow and do not add numeric-PID or ordinary-path fallbacks.
Host-provided real procfs remains a trust prerequisite; this does not authenticate
an adversarial host. Test with numeric PID lookup disabled, explicit fixed-link
flags and descriptor closure on both self/fd failures.
