- **An oversized tool result is a bounded tool error, not a failed request**
  (D18V V-R5a; #22146). When a successful `ExecuteTool` result would not
  encode within the data-plane bounds, the service answers `ToolExecuted`
  with an `is_error` result `{ kind: "result_too_large", message,
  details: { reason: "result_too_large" } }` for that call and echoes
  nothing from the original output. It used to answer `Failed { Internal }`.

