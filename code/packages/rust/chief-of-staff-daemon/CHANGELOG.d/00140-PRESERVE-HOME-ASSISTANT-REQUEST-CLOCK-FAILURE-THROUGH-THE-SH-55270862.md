- Preserve Home Assistant request-clock failure through the shared HTTP
  runtime instead of substituting timestamp zero. Each request now samples one
  Unix-millisecond value and returns 503 before authorization or mutation when
  production wall time is unavailable.
