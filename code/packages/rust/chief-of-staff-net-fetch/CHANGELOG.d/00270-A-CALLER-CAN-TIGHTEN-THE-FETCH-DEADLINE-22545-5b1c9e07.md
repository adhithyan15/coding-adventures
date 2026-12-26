- **A caller can tighten the total deadline** (D18V V-R5; #22545). New
  `NetFetch::execute_within` gives a fetch the shorter of the caller's
  remaining time and `NET_FETCH_TIMEOUT_SECONDS`; it cannot extend the limit.
  `execute` is unchanged. **Breaking:** `Fetcher::fetch` takes a
  `within: Option<Duration>` argument.
