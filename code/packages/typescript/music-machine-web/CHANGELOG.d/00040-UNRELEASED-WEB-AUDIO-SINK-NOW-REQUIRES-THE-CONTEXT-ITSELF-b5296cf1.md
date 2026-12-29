## Unreleased - web-audio-sink now requires the context itself

- `@coding-adventures/web-audio-sink` no longer has a global-device fallback, so the check here only fails fast before rendering. The audio-output need is noted in `required_capabilities.json`; schema v1 has no category for it.
