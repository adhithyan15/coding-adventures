- Evaluate model-selected smart-home tools at their real Unix-millisecond
  invocation time. The injected clock now drives grant expiry, controller
  transactions, and durable authorization audit timestamps, and fails closed
  before dispatch when production time is unavailable.
