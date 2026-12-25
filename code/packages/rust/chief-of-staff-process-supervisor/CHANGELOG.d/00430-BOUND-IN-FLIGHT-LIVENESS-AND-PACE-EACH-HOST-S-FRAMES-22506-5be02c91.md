# Changelog

## Unreleased

- Two bounds on the host-request pump (#22506). An unanswered request now
  counts as proof of life for at most `max_in_flight` (15 minutes by default,
  `with_max_in_flight`), so a wedged dispatch lets its host go stale instead of
  keeping it running for good. Every frame, heartbeats and refused requests
  included, is now charged to a per-host frame budget (burst 256, 128 a second,
  `with_frame_budget`) before it is decrypted; over it, the pump waits through
  an injected `Pacer` and the host is throttled by its own pipe,
  not ended. `paced_frames` counts the frames that waited. The budget counts
  frames, not bytes. Breaking: `ProcessHostSupervisor::new` takes the `Pacer`
  after the clock; the library builds none itself.
