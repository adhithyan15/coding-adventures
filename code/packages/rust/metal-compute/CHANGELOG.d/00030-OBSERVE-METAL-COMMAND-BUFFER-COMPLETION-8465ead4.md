## Observe Metal command buffer completion

- Add opt-in completion observation for synchronous Metal queue dispatch.
- Return validated GPU intervals or typed missing, invalid, and unfinished
  results. Ordinary dispatch keeps its existing submission and wait behavior.
