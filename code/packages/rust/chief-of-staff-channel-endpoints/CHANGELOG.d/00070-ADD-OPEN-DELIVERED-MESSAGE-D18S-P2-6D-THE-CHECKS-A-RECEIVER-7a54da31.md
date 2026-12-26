- Add `open_delivered_message` (D18S P2.6d): the checks a receiver makes on
  each message by itself, with no storage access. The one check that spans
  messages (a message id must not come back at another sequence) stays with
  the caller, and the doc says so. Grants come through a callback,
  once per epoch. `DurableReceiver` uses it, so a broker holding the
  receiver key runs exactly the same checks.
