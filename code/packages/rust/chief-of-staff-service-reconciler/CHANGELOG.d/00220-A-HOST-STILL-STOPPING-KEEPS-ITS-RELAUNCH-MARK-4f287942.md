- A host seen still `Stopping` keeps the `Restarting` mark of a stop issued to
  relaunch it (#22138). A supervisor may now take several ticks to stop a
  host; overwriting the mark with `Stopping` would have left an `on-failure`
  host down after its clean exit. New `HostSupervisor::launch_failed`
  (default false) lets a supervisor whose `start` does not wait report a
  launch failure from `inspect`; it is still classed `Start`.
