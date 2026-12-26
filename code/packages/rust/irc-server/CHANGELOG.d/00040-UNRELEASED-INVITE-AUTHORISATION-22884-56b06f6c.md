## [Unreleased] — INVITE authorisation (#22884)

### Security

- `INVITE` is authorised (CWE-862): the sender must be on an existing channel
  (`442`) and be its operator if it is `+i` (`482`); the target must be
  registered (`401`) and not already there (`443`). It is named as registered.
- `+i` is enforced on `JOIN` (`473`). An operator's invitation admits the
  target once and is dropped if it quits or changes nick.
- A channel holds at most `MAX_CHANNEL_INVITES` (50) invitations (CWE-770);
  the next is refused with `478`.
