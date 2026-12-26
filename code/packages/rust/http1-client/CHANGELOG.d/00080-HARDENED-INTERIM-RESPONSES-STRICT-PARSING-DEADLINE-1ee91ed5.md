- Hardened interim responses, strict parsing, deadline and limits.

  ### Changed (breaking)

  - `Connection` is `write_all`, `flush` and `read_chunk`; `read_until_limit`
    and `read_exact` are gone.
  - `get_with` and `post_form_with` take a `Clock`.
  - `HttpClient` has `max_interim_responses` and `total_timeout`.

  ### Fixed

  - A `100 Continue` or `103 Early Hints` was returned as the final, empty
    response (#23174). `101` is now an error.
  - Conflicting or signed `Content-Length`, other HTTP versions and status
    values outside 100 to 599 were accepted.
  - A declared length was allocated before any byte arrived.
  - A server trickling bytes could hold a call almost indefinitely; there is now
    an overall deadline (#23098; name resolution is still unbounded).
  - Out-of-range settings, including absent socket timeouts, are refused, as are
    over-long URLs and over-long transport reads.
  - `required_capabilities.json` declared no capability although the default
    entry points use DNS, TCP and the clock. BUILD now runs the analyzer.
  - A redirect could resolve to a URL longer than the limit, and a fragment
    with C0 controls or DEL was returned in `final_url`. Both are refused.
  - The documentation of `total_timeout` now states how far connect and write
    can overrun it.

  ### Added

  - Fault injection at every operation with every `TcpError`, property and fuzz
    tests, and `code/specs/http1-client.warrant`. Socket tests moved to
    `tests/loopback.rs`.
