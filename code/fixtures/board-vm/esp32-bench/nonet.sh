#!/bin/bash
# nonet.sh: run a build with the network denied by the operating system
# (BVM21a, "Sources and builds").
#
#   nonet.sh [--sandbox-exec <path>] <command> [args...]
#       run <command> where no connection can be made
#
# Why. A build script, a CMakeLists.txt or a package manager can fetch code
# while it builds, and what it fetches is then compiled into an image nobody
# reviewed. Telling each tool to stay offline works only for the tools we
# thought of. So the operating system refuses the connection instead: on
# macOS, sandbox-exec with a profile that denies every network operation,
# loopback included.
#
#   nonet.sh cmd
#     |  can our profile be applied here? -- no --> exit 97
#     v
#   sandbox-exec -p "(deny network*)" bash nonet.sh --inside cmd
#       |  can our profile be applied again? -- no --> exit 97
#       |  is every probe refused by the kernel? -- no --> exit 97
#       |  set the second layer
#       v
#   exec cmd (and every child inherits the sandbox)
#
# It always applies its own profile; it never concludes from a probe that
# some other sandbox is good enough. A sandbox that denies the addresses we
# probe may still allow one we did not (an allow-list proxy on one loopback
# port is a common one). What macOS does with a second profile (measured on
# macOS 26.7): inside a sandbox, sandbox_apply succeeds only for a profile
# identical to the one already in force, and fails ("Operation not
# permitted") for any other. So "our profile can be applied, and the network
# is refused" means the sandbox in force is ours, and under any other
# sandbox this script refuses. That is observed behaviour, not a documented
# promise; test_nonet.py checks it on the machine that runs it.
#
# The probes are a second check that the profile does what it says: every
# address an inherited *_proxy variable names, then loopback and an address
# reserved for documentation (192.0.2.1). Each must fail with EPERM.
#
# A build script calls this on every run, with these two lines:
#
#   [[ ${BVM_NONET:-} == "$$" ]] || exec "$nonet" /bin/bash "$0" "$@"
#
# nonet.sh sets BVM_NONET to its own process ID, which exec keeps, so only
# the process nonet.sh itself started matches. A value left exported in a
# shell, or inherited by a child script, does not: the child goes through
# nonet.sh again, and our identical profile applies on top of itself.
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

# Every connect must fail with EPERM. Without a sandbox a connect fails with
# "connection refused" or succeeds; either way the network is reachable.
# Arguments are proxy URLs ("http://host:port", or "host:port"); they are
# probed first, then the two fixed addresses. A proxy that cannot be parsed
# or resolved is not shown to be refused, so it fails too.
probe() {
    python3 -I -c '
import socket, sys
from urllib.parse import urlsplit

def refused(host, port):
    for family, kind, proto, _, address in socket.getaddrinfo(
        host, port, type=socket.SOCK_STREAM
    ):
        s = socket.socket(family, kind, proto)
        s.settimeout(2)
        try:
            s.connect(address)
        except PermissionError:
            continue
        finally:
            s.close()
        return False
    return True

targets = []
for url in sys.argv[1:]:
    parts = urlsplit(url if "://" in url else "http://" + url)
    default = {"https": 443, "ftp": 21}.get(parts.scheme, 80)
    if parts.scheme.startswith("socks"):
        default = 1080
    targets.append((parts.hostname, parts.port or default))
for host, port in [*targets, ("127.0.0.1", 9), ("192.0.2.1", 9)]:
    try:
        if host and refused(host, port):
            continue
    except OSError:
        pass
    sys.exit(1)
' "$@" 2>/dev/null
}

# The values of every inherited *_proxy and *_PROXY variable, one per line.
# NO_PROXY is a list of exemptions, not an address.
proxies() {
    python3 -I -c '
import os
for name, value in sorted(os.environ.items()):
    low = name.lower()
    if low.endswith("_proxy") and low != "no_proxy" and value:
        print(value)
'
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

# Can our own profile be applied here? Yes outside any sandbox, and inside
# one only if it is this same profile.
applies() {
    "$1" -p "$PROFILE" /usr/bin/true >/dev/null 2>&1
}

inside=0
while [[ $# -gt 0 ]]; do
    case "$1" in
        --inside) inside=1; shift ;;
        --sandbox-exec) sandbox_exec=${2:?--sandbox-exec needs a path}; shift 2 ;;
        *) break ;;
    esac
done
[[ $# -gt 0 && $1 != -* ]] || { echo "usage: nonet.sh <command> [args...]" >&2; exit 2; }

if [[ $inside == 0 ]]; then
    [[ -x $sandbox_exec ]] || refuse "no sandbox-exec at $sandbox_exec"
    applies "$sandbox_exec" \
        || refuse "the deny-network profile cannot be applied (inside another sandbox?)"
    exec "$sandbox_exec" -p "$PROFILE" /bin/bash "$self" --inside "$@"
fi
# The real sandbox-exec, whatever --sandbox-exec named outside.
applies /usr/bin/sandbox-exec \
    || refuse "already in a sandbox that is not this script's profile"
# Read before offline_environment replaces them.
inherited=$(proxies) || refuse "cannot read the proxy variables"
urls=()
while IFS= read -r url; do
    [[ -z $url ]] || urls+=("$url")
done <<<"$inherited"
probe ${urls[@]+"${urls[@]}"} \
    || refuse "the network is still reachable inside the sandbox (or a proxy variable names an address that is not refused)"
offline_environment
export BVM_NONET=$$
exec "$@"
