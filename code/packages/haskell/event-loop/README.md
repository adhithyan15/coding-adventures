# `event-loop` (Haskell)

Pure, authority-free, pluggable event-loop core for Haskell depending **only on
`base >= 4.14 && < 5`** (zero third-party dependencies).

## API

- `ControlFlow (Continue | Exit)`
- `EventSource e` (`poll :: IO [e]`)
- `StopHandle` (`stopFromHandle :: StopHandle -> IO ()`)
- `EventLoop e`:
  - `newEventLoop :: IO (EventLoop e)`
  - `newEventLoopWithIdle :: IO () -> IO (EventLoop e)`
  - `addSource :: EventLoop e -> EventSource e -> IO ()`
  - `onEvent :: EventLoop e -> (e -> IO ControlFlow) -> IO ()`
  - `stopHandle :: EventLoop e -> StopHandle`
  - `stop :: EventLoop e -> IO ()`
  - `run :: EventLoop e -> IO ()`
  - `runBounded :: Int -> EventLoop e -> IO ()`

## 5-Class Security Showcase

1. **Zero Ambient Authority (`capabilities: []`)**: No filesystem, network,
   clock, OS sleep/yield, thread, or process access. Readiness and idle hooks
   are explicitly injected by the caller.
2. **Resource Exhaustion Bounds (CWE-400)**: Enforces `maxSources = 1024`,
   `maxHandlers = 1024`, `maxQueueEvents = 65536`,
   `defaultMaxIterations = 100000`, and `maxIterationsLimit = 1000000`.
3. **Closed Budget Validation**: `runBounded` rejects `<= 0` and
   `> maxIterationsLimit` with `InvalidBudgetError`.
4. **Zero Payload Reflection (Standing Rule #20)**: Closed `EventLoopError` ADT
   with static codes and messages from `EventLoop.Messages` — never echoing
   event payloads or caller state.
5. **Deterministic Phase Isolation**: Collect-before-dispatch barrier snapshots
   all sources into a local queue per iteration; `stop` takes effect at the
   top of the next iteration; `Exit` suppresses remaining handlers and queued
   events immediately; `run` resets the stop flag at entry.
