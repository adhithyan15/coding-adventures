### Fixed: exec-head follow-ups from the #22444 review (#22697, I1 to I4)

- A first notification that vanished while its thread group was being set up
  used up the one-shot init-pidfd flag, so no later notification could bind the
  pidfd and a kill fell back to killing strace. The flag is now given back.
- `Result.Dropped` is documented as not exhaustive.
- The thread-swap test bounds `Dropped` only when the listener is killable
  (`wait_killable`); older kernels can interrupt a notification at any time.
- Negative controls for the three judge messages that had none.
