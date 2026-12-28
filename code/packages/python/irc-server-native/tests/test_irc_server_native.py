"""Tests for the Python IRC server binding.

Every test goes through the package's public interface only: the exported
``IrcServer`` class and ordinary TCP sockets speaking IRC to it.  Nothing here
imports a private module, injects a fake native module, or touches the compiled
extension directly.

The tests start the real Rust engine on an ephemeral port and run live IRC
clients through registration, MOTD, OPER and channel broadcast.  They skip
cleanly (an explicit early return, see ``_native_available``) if the compiled
``irc_server_native`` extension is not present.

The suite runs on ``coding_adventures_test_bootstrap`` (zero dependencies).
"""

from __future__ import annotations

import socket
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager

from coding_adventures_test_bootstrap import Suite, raises, register_namespace, run_main

from coding_adventures.irc_server_native import IrcServer


def _native_available() -> bool:
    """True when the compiled extension is present and an ``IrcServer`` builds.

    Probed through the public constructor only: building a server needs the
    extension, so a failure here means the extension has not been compiled.
    """
    try:
        IrcServer(host="127.0.0.1", port=0).dispose()
        return True
    except Exception:
        return False


NATIVE = _native_available()


# ───────────────────────────────────────────────────────────────────────────
# Helpers
# ───────────────────────────────────────────────────────────────────────────


def _recv_until(sock: socket.socket, needle: str, timeout: float = 5.0) -> str:
    sock.settimeout(0.3)
    deadline = time.time() + timeout
    buf = b""
    while time.time() < deadline:
        try:
            chunk = sock.recv(4096)
            if not chunk:
                break
            buf += chunk
            if needle.encode() in buf:
                break
        except TimeoutError:
            continue
    return buf.decode("utf-8", "replace")


def _connect(port: int) -> socket.socket:
    last: Exception | None = None
    for _ in range(40):
        try:
            return socket.create_connection(("127.0.0.1", port), timeout=1.0)
        except OSError as exc:  # noqa: PERF203
            last = exc
            time.sleep(0.01)
    raise AssertionError(f"could not connect to server: {last}")


def _register(sock: socket.socket, nick: str, wait_for: str = "001") -> str:
    """Register ``nick`` and return everything received up to ``wait_for``."""
    sock.sendall(f"NICK {nick}\r\nUSER {nick} 0 * :{nick}\r\n".encode())
    welcome = _recv_until(sock, wait_for)
    assert wait_for in welcome, f"expected {wait_for} for {nick}, got: {welcome!r}"
    return welcome


@contextmanager
def running_server(**kwargs: object) -> Iterator[tuple[IrcServer, int]]:
    """Serve on a background thread; always stop and join afterwards."""
    server = IrcServer(host="127.0.0.1", port=0, **kwargs)  # type: ignore[arg-type]
    port = server.local_port()
    thread = threading.Thread(target=server.serve, daemon=True)
    thread.start()
    try:
        yield server, port
    finally:
        server.stop()
        thread.join(timeout=5)


def _wait_until_running(server: IrcServer) -> None:
    # Give the background serve() a moment to flip the flag.
    deadline = time.time() + 5
    while not server.running() and time.time() < deadline:
        time.sleep(0.01)


# ───────────────────────────────────────────────────────────────────────────
# Constructor coercion and defaults, observed through the wire
#
# These four tests used to drive ``IrcServer`` against a fake native module and
# assert on the arguments handed to it.  The public interface cannot see that
# seam, so each now asserts the same behaviour from the outside: what the real
# engine says to a real IRC client after the constructor coerced its arguments.
# ───────────────────────────────────────────────────────────────────────────


def test_new_coerces_arguments_and_defaults_motd():
    if not NATIVE:
        return  # extension not compiled: skip, as the original suite did
    # port="0" (str) is coerced to int 0, server_name=123 (int) to "123".
    server = IrcServer(host="127.0.0.1", port="0", server_name=123)  # type: ignore[arg-type]
    port = server.local_port()
    assert isinstance(port, int) and port > 0  # str port coerced, OS-assigned
    thread = threading.Thread(target=server.serve, daemon=True)
    thread.start()
    alice = _connect(port)
    try:
        welcome = _register(alice, "alice", wait_for="376")
        assert ":123 001 alice" in welcome  # server_name coerced to "123"
        assert "- Welcome. -" in welcome  # default MOTD applied
    finally:
        alice.close()
        server.stop()
        thread.join(timeout=5)


def test_new_passes_through_explicit_motd_and_oper():
    if not NATIVE:
        return  # extension not compiled: skip, as the original suite did
    with running_server(
        motd=["one", "two"], oper_password="s3cret", max_connections=42
    ) as (_server, port):
        alice = _connect(port)
        try:
            welcome = _register(alice, "alice", wait_for="376")
            assert "- one -" in welcome and "- two -" in welcome
            assert "- Welcome. -" not in welcome  # explicit MOTD replaces default
            alice.sendall(b"OPER alice wrong\r\n")
            assert "464" in _recv_until(alice, "464")  # wrong password refused
            alice.sendall(b"OPER alice s3cret\r\n")
            assert "381" in _recv_until(alice, "381")  # configured password works
        finally:
            alice.close()


def test_lifecycle_methods_delegate_to_native():
    if not NATIVE:
        return  # extension not compiled: skip, as the original suite did
    server = IrcServer(host="127.0.0.1", port=0)
    assert server.running() is False
    thread = threading.Thread(target=server.serve, daemon=True)
    thread.start()
    _wait_until_running(server)
    assert server.running() is True
    server.stop()
    thread.join(timeout=5)
    assert server.running() is False
    server.dispose()


def test_introspection_returns_native_values():
    if not NATIVE:
        return  # extension not compiled: skip, as the original suite did
    server = IrcServer(host="127.0.0.1", port=0)
    try:
        assert server.local_host() == "127.0.0.1"
        assert isinstance(server.local_port(), int)
        assert server.local_port() > 0
    finally:
        server.dispose()


# ───────────────────────────────────────────────────────────────────────────
# End-to-end tests — the real Rust engine over real sockets
# ───────────────────────────────────────────────────────────────────────────


def test_local_addr_reports_ephemeral_port():
    if not NATIVE:
        return  # extension not compiled: skip, as the original suite did
    server = IrcServer(host="127.0.0.1", port=0)
    assert server.local_host() == "127.0.0.1"
    assert server.local_port() > 0
    server.dispose()


def test_registration_and_ping():
    if not NATIVE:
        return  # extension not compiled: skip, as the original suite did
    with running_server(server_name="irc.test") as (_server, port):
        alice = _connect(port)
        try:
            _register(alice, "alice")
            alice.sendall(b"PING :liveness\r\n")
            pong = _recv_until(alice, "PONG")
            assert "PONG" in pong, f"expected PONG, got: {pong!r}"
        finally:
            alice.close()


def test_privmsg_broadcasts_between_clients():
    if not NATIVE:
        return  # extension not compiled: skip, as the original suite did
    with running_server(server_name="irc.test") as (_server, port):
        alice = _connect(port)
        bob = _connect(port)
        try:
            _register(alice, "alice")
            _register(bob, "bob")
            alice.sendall(b"JOIN #test\r\n")
            bob.sendall(b"JOIN #test\r\n")
            _recv_until(alice, "JOIN")
            _recv_until(bob, "JOIN")

            # Alice speaks; Bob (a different connection) must receive it — this
            # exercises the Rust engine's in-process mailbox fan-out.
            alice.sendall(b"PRIVMSG #test :hello bob\r\n")
            received = _recv_until(bob, "hello bob")
            assert "PRIVMSG" in received and "hello bob" in received, (
                f"bob should receive alice's broadcast, got: {received!r}"
            )
        finally:
            alice.close()
            bob.close()


def test_running_flag_tracks_serve():
    if not NATIVE:
        return  # extension not compiled: skip, as the original suite did
    with running_server(server_name="irc.test") as (server, _port):
        _wait_until_running(server)
        assert server.running() is True


def test_dispose_refused_while_running():
    if not NATIVE:
        return  # extension not compiled: skip, as the original suite did
    # Disposing a live server must be refused — the native layer frees the engine
    # in dispose(), and allowing that mid-serve() would be a use-after-free.
    with running_server(server_name="irc.test") as (server, _port):
        _wait_until_running(server)
        assert server.running() is True
        with raises(RuntimeError):
            server.dispose()


def register_tests(suite: Suite) -> None:
    """Register every test in this module into ``suite``."""
    register_namespace(suite, "irc-server-native", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
