- Add optional Chief-owned ONVIF pairing over the shared durable controller.
  One complete owner-only configuration tuple binds credential input to an
  exact bridge, startup restores transaction state, and worker failure joins
  the coordinated shutdown path without exposing credentials in durable state.
