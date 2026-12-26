- Host allow-list, a work meter and honest controls.

  ### Fixed

  - Hosts that are not hostnames reached the connector and `Host`. glibc reads
    DNS presentation escapes, so `git\hub.com` connected to `github.com`, and a
    redirect to `local\host` passed a blocklist on `localhost`. A host is now
    only `A-Z a-z 0-9 . - _`, or a bracketed IPv6 address.
  - A `205` with a `Transfer-Encoding` was refused where a `204` was not.

  ### Added

  - `get_metered_with`, `WorkMeter` and `NoMeter`: the CWE-407 test now bounds
    the bytes the head reader scans as well as the bytes allocated, the largest
    head arriving a byte a read included.

  ### Changed

  - 295 and 326 are excluded by the family `no-dependency:tls`.
  - 208, 330, 345, 350, 362 and 565 declare no negative control, with a reason:
    their earlier controls exercised nothing of the client's. 1389 is
    `reference-succeeds`.
  - The Chromium oracle holds a chunked response to no single `Content-Length`,
    as Chromium does.

  ### Known gaps

  - The work meter reports the head reader's passes only. The NUL check, the head
    rewrite and the shared parser are single passes covered by the allocation
    count.
  - The 208 test does not measure CPU time. No secret is compared.
