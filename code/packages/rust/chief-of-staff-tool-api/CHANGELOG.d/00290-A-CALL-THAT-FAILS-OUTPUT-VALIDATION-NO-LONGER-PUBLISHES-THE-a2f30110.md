- A call that fails output validation no longer publishes the handler's events.
  They were assembled before validation and forwarded on the rejection path, so
  the runtime declared a call invalid and shipped that call's side effects
  anyway -- a handler whose output was refused could still say whatever it liked
  to every event sink. The runtime's own framing events remain — not because
  they "describe the call rather than its result", which is false of the
  terminal event, but because a caller has to learn the outcome, and the
  terminal payload is now bounded to the error kind and a runtime-chosen
  message.
