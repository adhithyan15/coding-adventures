- Tests: "write stops short and takes nothing more" set a 50 ms write timeout
  that also bounded the start-up HELLO on the real clock, so a preempted VM
  failed before the fault was injected. It is now 500 ms.
