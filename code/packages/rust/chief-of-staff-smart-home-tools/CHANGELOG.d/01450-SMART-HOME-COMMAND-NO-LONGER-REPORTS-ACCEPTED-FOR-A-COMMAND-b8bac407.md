- `smart_home.command` no longer reports `accepted` for a command nothing
  dispatches: it returns `not_dispatched` with `accepted: false` and records no
  optimistic state, so `get_state` keeps the last reported value. Command
  summaries gain `not_dispatched_results` and the command briefs now surface
  these results as failures (#22156).
