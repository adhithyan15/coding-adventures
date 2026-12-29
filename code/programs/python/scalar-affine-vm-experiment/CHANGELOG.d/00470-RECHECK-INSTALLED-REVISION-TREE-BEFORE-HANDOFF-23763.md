# Recheck installed revision tree before plan handoff

The installed controller retains its pre-probe canonical HEAD/tree pair and
re-observes both IDs after the final selected-input check and before returning
the plan/capture pair. Any head or tree drift, malformed result, or observer
refusal fails under existing owned-case cleanup. The later production query
uses a fresh fixed ROOT observer deadline; inert controls reuse the injected
fake observer and leave successful capture ownership with the caller.
