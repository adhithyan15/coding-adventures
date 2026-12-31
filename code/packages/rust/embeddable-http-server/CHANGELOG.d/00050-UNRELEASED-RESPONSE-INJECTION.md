## Unreleased — response header injection

### Fixed

- `serialize_response` wrote header names, values and the reason phrase as
  given, so a CR LF from a request (a redirect target, say) added headers or a
  second response. Such a response is now replaced by a bare 500.
