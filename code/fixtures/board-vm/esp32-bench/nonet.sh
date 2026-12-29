#!/bin/bash
# nonet.sh: run a build with the network denied by the operating system
# (BVM21a, "Sources and builds").
#
#   nonet.sh [--sandbox-exec <path>] <command> [args...]
#       run <command> where no connection can be made
#   nonet.sh --check
#       exit 0 if this process already cannot reach the network, 1 if it can
#
# Why. A build script, a CMakeLists.txt or a package manager can fetch code
# while it builds, and what it fetches is then compiled into an image nobody
# reviewed. Telling each tool to stay offline works only for the tools we
# thought of. So the operating system refuses the connection instead: on
# macOS, sandbox-exec with a profile that denies every network operation,
# loopback included.
#
#   nonet.sh cmd
#     |  already denied? (probe) ---- yes ---> run cmd
#     |  no
#     v
#   sandbox-exec -p "(deny network*)" bash nonet.sh --inside cmd
#                                           |  probe: denied? -- no --> exit 97,
#                                           |  yes                 cmd never runs
#                                           v
#                                       exec cmd (and every child inherits)
#
# It fails closed: the command runs only after a probe, from inside, has
# seen the kernel refuse a connection (EPERM). No sandbox-exec, a profile
# that does not apply, or one that applies and denies nothing: exit
# non-zero, nothing run. No environment variable says "already sandboxed":
# a variable can be left exported, the probe cannot be.
#
# Settings a tool can ignore are a second layer, never the control: git may
# only use local files, proxies point at a closed port, NO_PROXY is unset,
# and ESP-IDF's component manager, cargo and mise are told to stay offline.
# CMake takes its own offline setting only as -D, so a build script that
# runs CMake passes -DFETCHCONTENT_FULLY_DISCONNECTED=ON itself.
#
# Limits (stated, not hidden). sandbox-exec is deprecated by Apple, though
# present on the macOS this bench uses. The profile denies this process tree's
# sockets; a system service reached over Mach IPC could still fetch on its
# behalf (nsurlsessiond, say). None of the bench's build tools does that. On
# a system without sandbox-exec (Linux) this script refuses every command.
set -euo pipefail

PROFILE='(version 1)(allow default)(deny network*)'
sandbox_exec=/usr/bin/sandbox-exec
self="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"

# The probe: a loopback connect must fail with EPERM. Without the sandbox it
# fails with "connection refused" (nothing listens on the discard port) or
# succeeds; either way the network is reachable. Only when loopback is denied
# is a second, non-loopback address tried, from the range reserved for
# documentation (192.0.2.0/24), so a profile that denies loopback alone does
# not pass. Under the sandbox no packet leaves.
denied() {
    python3 -I -c '
import socket, sys
for host in ("127.0.0.1", "192.0.2.1"):
    s = socket.socket()
    s.settimeout(2)
    try:
        s.connect((host, 9))
    except PermissionError:
        continue
    except OSError:
        sys.exit(1)
    finally:
        s.close()
    sys.exit(1)
' 2>/dev/null
}

refuse() {
    echo "nonet.sh: $1; refusing to run" >&2
    exit 97
}

# The second layer (see above).
offline_environment() {
    export GIT_ALLOW_PROTOCOL=file
    export http_proxy=http://127.0.0.1:9 https_proxy=http://127.0.0.1:9 \
        ftp_proxy=http://127.0.0.1:9 all_proxy=http://127.0.0.1:9
    export HTTP_PROXY="$http_proxy" HTTPS_PROXY="$https_proxy" ALL_PROXY="$all_proxy"
    unset NO_PROXY no_proxy
    export IDF_COMPONENT_MANAGER=0 CARGO_NET_OFFLINE=true MISE_OFFLINE=1
}

inside=0
while [[ $# -gt 0 ]]; do
    case "$1" in
        --check) if denied; then exit 0; else exit 1; fi ;;
        --inside) inside=1; shift ;;
        --sandbox-exec) sandbox_exec=${2:?--sandbox-exec needs a path}; shift 2 ;;
        *) break ;;
    esac
done
[[ $# -gt 0 ]] || { echo "usage: nonet.sh [--check] | <command> [args...]" >&2; exit 2; }

# sandbox-exec does not nest: a process already denied just runs.
if [[ $inside == 0 ]] && ! denied; then
    [[ -x $sandbox_exec ]] || refuse "no sandbox-exec at $sandbox_exec"
    # If the profile cannot be applied, sandbox-exec exits non-zero itself
    # and runs nothing.
    exec "$sandbox_exec" -p "$PROFILE" /bin/bash "$self" --inside "$@"
fi
denied || refuse "the network is still reachable inside the sandbox"
offline_environment
exec "$@"
