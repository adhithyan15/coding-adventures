# emu-host

Console session loop for the verified OS ([VOS-006a](https://github.com/adhithyan15/coding-adventures/issues/23436)):
`run_session` pumps a console device until a pump moves nothing or a
pump budget runs out. The `main` that wires real stdin/stdout arrives
with the first real guest (VOS-007).

## Class

**H** (host orchestration, VOS01 section 1.6): the session loop runs
until quiescence, which no constant bounds, so the component shape
rules do not bind it. The pump it repeats is the verified component;
the loop itself is written to the same discipline except for the
unbounded-until-quiet repetition.
