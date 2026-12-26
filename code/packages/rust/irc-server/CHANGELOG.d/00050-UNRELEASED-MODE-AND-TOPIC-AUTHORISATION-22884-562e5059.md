## [Unreleased] — MODE and TOPIC authorisation (#22884)

### Security

- Changing channel modes needs membership (`442`) and channel operator status
  (`482`); a query does not (CWE-862).
- Setting the topic of a `+t` channel needs channel operator status (`482`).
- `+o`/`-o` and `+v`/`-v` change that member's status (`441` for a non-member);
  before, the letter was stored on the channel.
- One `MODE` makes at most `MAX_MODE_PARAM_CHANGES` (3) changes that take a
  param (CWE-770). The members are sent the changes made, not the input.
