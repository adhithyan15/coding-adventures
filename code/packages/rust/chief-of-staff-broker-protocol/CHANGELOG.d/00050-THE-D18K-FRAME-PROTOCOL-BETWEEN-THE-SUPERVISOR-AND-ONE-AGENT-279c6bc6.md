- The D18K frame protocol between the supervisor and one agent's broker
  (D18S P2.6d-1):
  - Frames to the broker: `Bootstrap`, `Request`, `CallbackResult` and
    `Terminate`.
  - Frames from the broker: `Ready`, `Callback` and `Response`.
  - Eight per-operation storage callbacks, each with its reply.
  - Ten refusal codes.
  - `definition_digest`, which names an exact definition.
