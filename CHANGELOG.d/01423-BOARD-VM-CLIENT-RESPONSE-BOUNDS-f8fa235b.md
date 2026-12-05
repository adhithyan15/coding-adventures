### Board VM client response bounds

- Reject impossible RUN report return counts before allocation, report
  reservation failure as a typed client error, and check response lengths
  returned by custom raw-frame transports before slicing.
- Accept board errors only from response-marked `ERROR` frames whose payload
  request id matches the outer frame and outstanding request.
