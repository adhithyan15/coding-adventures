# Network Stack

A complete layered networking stack implementation — from raw Ethernet frames to HTTP requests — built as a teaching tool using Knuth-style literate programming.

## Where It Fits

This package implements the TCP/IP networking stack that sits between user applications and the simulated hardware:

```
User Program (HTTP client, web server, etc.)
    |
Socket API          <-- application interface
    |
+-- HTTP Client     <-- Layer 7 (Application)
+-- DNS Resolver    <-- Layer 7 (Application)
+-- TCP             <-- Layer 4 (Transport state machine)
+-- UDP             <-- Layer 4 (Transport, fast)
+-- IP              <-- Layer 3 (Network, routing)
+-- ARP             <-- Layer 2.5 (IP-to-MAC resolution)
+-- Ethernet        <-- Layer 2 (Data Link, local delivery)
    |
NetworkWire         <-- Simulated physical medium
```

`NetworkWire` keeps its original immediate, FIFO delivery behavior.
`DeterministicLink` is an optional learning link for replaying delay, loss,
duplication, and reordering with a virtual clock. It has no host sockets or
wall-clock sleeps, and it does not add retransmission behavior to TCP.

## Modules

| Module | Layer | Description |
|--------|-------|-------------|
| `ethernet` | 2 | Frame serialization, ARP table |
| `ipv4` | 3 | IP headers, checksums, routing table |
| `tcp` | 4 | Full TCP state machine, three-way handshake |
| `udp` | 4 | Connectionless datagrams |
| `socket_api` | - | BSD socket interface (STREAM/DGRAM) |
| `dns` | 7 | Static hostname-to-IP resolution |
| `http` | 7 | HTTP request/response serialization |
| `network_wire` | 1 | Simulated Ethernet cable |
| `network_simulation` | 1 | Bounded virtual-time link with scripted impairments |

## Usage

```python
from network_stack import (
    DNSResolver, HTTPClient, HTTPRequest, HTTPResponse,
    TCPConnection, TCPState, SocketManager, SocketType,
    EthernetFrame, IPv4Header, NetworkWire,
)

# DNS resolution
resolver = DNSResolver()
resolver.add_static("myserver.local", 0x0A000001)
ip = resolver.resolve("myserver.local")  # 0x0A000001

# HTTP request building
client = HTTPClient(resolver)
host, port, req = client.build_request("GET", "http://myserver.local/page")
raw_request = req.serialize()

# TCP three-way handshake
client_conn = TCPConnection(local_port=49152, remote_port=80)
syn = client_conn.initiate_connect()  # SYN

server_conn = TCPConnection(local_port=80)
server_conn.initiate_listen()
synack = server_conn.handle_segment(syn)  # SYN+ACK
ack = client_conn.handle_segment(synack)   # ACK -> ESTABLISHED

# Socket API
mgr = SocketManager()
fd = mgr.socket(SocketType.DGRAM)
mgr.bind(fd, 0, 12345)
mgr.sendto(fd, b"hello", 0x08080808, 53)
```

### Replaying a Link Impairment

```python
from network_stack import DeterministicLink, LinkImpairment

link = DeterministicLink()
link.send_a(b"first", LinkImpairment(delay=5))
link.send_a(b"second", LinkImpairment(delay=1, copies=2))
link.advance_to(1)
assert link.receive_b() == b"second"
assert link.receive_b() == b"second"  # the scripted duplicate
assert link.receive_b() is None
link.advance_to(5)
assert link.receive_b() == b"first"
```

Every impairment is caller supplied and deterministic. See
[`NET08-network-simulation.md`](../../../specs/NET08-network-simulation.md)
and the shared vectors in `code/specs/fixtures/network-simulation-v1/` for
ordering, resource limits, validation, and trace semantics.

`DeterministicLink` also takes optional `max_pending_copies`,
`max_pending_frame_bytes`, `max_trace_events` and `max_trace_frame_hex_bytes`
keywords. Each can only tighten the built-in cap; zero, negative and non-`int`
values raise `ValueError`.

## Development

```bash
PYTHONPATH="src:../test-bootstrap/src" python3 tests/run_tests.py
```

This runs the package's dependency-free TAP v14 suite through
`coding_adventures_test_bootstrap`, including the shared deterministic-link
conformance vectors.

## Specification

See [D17-network-stack.md](../../../specs/D17-network-stack.md) for the full
stack specification and [NET08-network-simulation.md](../../../specs/NET08-network-simulation.md)
for the deterministic link contract.
