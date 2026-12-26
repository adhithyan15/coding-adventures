---
category: Testing & coverage
---

# Reserving a port by binding 0 and dropping the listener is a race; let the server bind 0 and report the address it got

`chief-of-staff-daemon`'s smoke test bound `127.0.0.1:0` twice, read the port
numbers, dropped both listeners and put the numbers in the daemon's config
(#22671). Between the drop and the daemon's bind any process on the runner can
take either port. On a busy CI runner it did: the daemon exited with only
`chief daemon: runtime failed`, on a PR that had not touched it. Holding one of
the chosen ports with a second listener reproduces that message exactly.

A retry or a longer timeout only hides the window. Remove it: configure the
server with port `0`, have it report the address it actually bound, and have the
test read that. Here the daemon already printed the addresses; only the config
parser refused `0`.

Do differently: when a test spawns a server, never choose its port in the test.
If the server cannot bind `0` or cannot say what it bound, add that to the
server. The one port a test may name is one it keeps holding for as long as it
matters, for example to force a bind failure.
