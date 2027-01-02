## 0.1.0

- Initial Haskell lane of `event-loop` (`base >= 4.14 && < 5` only, zero
  third-party dependencies): `ControlFlow(Continue, Exit)`, `EventSource`,
  `StopHandle`, and `EventLoop e` (`newEventLoop`, `newEventLoopWithIdle`,
  `addSource`, `onEvent`, `stopHandle`, `stop`, `run`, `runBounded`).
- Standing Rule #20 compliance: centralized `EventLoop.Constants` and
  `EventLoop.Messages`, closed `EventLoopError` ADT with zero caller payload
  reflection, and bounded source/handler/queue/iteration limits.
- Verified against all 26 `event-loop-v1` neutral trace vectors, 5-Class
  Security Showcase, 200-case deterministic PRNG property tests, and
  10,000-iteration fuzz loop.
