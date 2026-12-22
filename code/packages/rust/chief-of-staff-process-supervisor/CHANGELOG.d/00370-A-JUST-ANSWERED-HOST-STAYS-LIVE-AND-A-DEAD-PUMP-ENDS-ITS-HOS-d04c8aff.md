- **A just-answered host stays live, and a dead pump ends its host** (D18R,
  host-request pump; issue 22136). The supervisor now stamps its clock when it
  answers a request and counts that in liveness; before, a host answered after
  a request longer than the maximum heartbeat age read as stale until its next
  frame. A panic in a `host-pump` thread, or a poisoned link or pump-state
  lock, now ends the host instead of leaving it running (the pump's failure
  also stays latched until the host is ended). An exit stops the pump before
  clearing the pending request, so the pump cannot set it again. A broker relay whose lock
  a pump panic poisoned is still stopped and read, so it no longer blocks
  every relaunch of that pipeline with `BrokerBusy`.
