- The IPv6-only listener test now reserves `127.0.0.1:P` itself before
  binding `[::]:P`, instead of hoping no other process listens on the IPv4
  side of a random port. On main's busy sharded runner an unrelated IPv4
  listener on the same port number made the old test fail although
  `set_only_v6(true)` was in effect.
