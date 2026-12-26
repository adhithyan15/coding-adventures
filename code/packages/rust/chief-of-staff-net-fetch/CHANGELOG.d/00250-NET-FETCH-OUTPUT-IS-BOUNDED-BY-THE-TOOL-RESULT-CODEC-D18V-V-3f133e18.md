- **`net.fetch` output is bounded by the tool-result codec** (D18V V-R5a;
  #22146). The 256 KiB read bound could hand the data plane a result its
  64 KiB codec refused, after the request was made and any lease redeemed.
  The returned body is now the longest prefix whose JSON-escaped size fits
  `MODEL_TOOL_RESULT_JSON_BYTES - RESULT_ENVELOPE_RESERVE_BYTES -
  encoded_len(headers)` (`body_budget`), with `truncated = true` when it is
  cut. Response headers keep only the first occurrence of each allowlisted
  name and drop values over 1 KiB or containing control characters, so they
  cannot starve the budget. New public `escaped_len`, `body_budget`,
  `MODEL_TOOL_RESULT_JSON_BYTES`, `RESULT_ENVELOPE_RESERVE_BYTES`,
  `MAX_RESPONSE_HEADER_VALUE_BYTES`. A test pins the budget constant to
  the codec's `MAX_MODEL_TOOL_JSON_BYTES` (new dev-dependencies on the
  protocol crate, `serde_json` and `json-serializer`).

