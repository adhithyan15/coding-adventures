- Scope the RESET source-mutant anchor to the full `RESET_VM` exchange and
  payload guard so a repeated generic payload guard in another command cannot
  satisfy the regression. The controller now fails closed for missing or
  duplicate RESET context; the correlated board-error control retains its
  shared `exchange_checked` anchor. The 19 Python source tests and two compiled
  mutant controls preserve the existing PONG and RESET refusal oracles.

