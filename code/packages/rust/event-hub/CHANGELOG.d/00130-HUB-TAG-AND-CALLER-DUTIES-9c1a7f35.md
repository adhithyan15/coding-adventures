### Changed

- `Hub::new` and `Hub::with_source` take a caller-supplied `HubTag`, stored in
  every `SubId`. `poll` and `unsubscribe` return `ForeignId` for another hub's
  id; before, it could read or end a stranger's subscription.

### Documented

- The hub itself allocates nothing when publishing; `E::clone` may.
- What a publisher must do after catching a panic from `publish`, with a test.
- Every subscription must be unsubscribed.
