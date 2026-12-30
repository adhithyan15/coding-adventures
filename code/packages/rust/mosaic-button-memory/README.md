# mosaic-button-memory

A live in-memory implementation of `mosaic-button-host`. Construct it at the
application boundary and register it with `ProviderRegistry`. It applies
state, focus, reachability, and invoke commands to a live Button object. Invoke
is an acknowledgement; the host owns the authored event name and sends it to
its injected sink only after authorization.

The provider reports that visual output is unavailable for both styled and
native-default requests. The host still exposes role, accessible name, state,
focus, reachability, and action dispatch semantics.
