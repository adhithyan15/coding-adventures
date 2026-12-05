# Changelog

## 0.1.0

- Add one-shot held-lease bootstrap assessment and retry application.
- Add a retained-session variant for callers that continue protected work.
- Preserve first operation errors while closing the adapter, cloned root, and
  assessment session in order.
