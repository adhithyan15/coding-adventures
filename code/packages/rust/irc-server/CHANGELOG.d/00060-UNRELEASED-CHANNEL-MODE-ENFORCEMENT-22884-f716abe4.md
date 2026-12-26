## [Unreleased] — Channel mode enforcement (#22884)

### Security

- `JOIN` enforces bans (`474`), the key (`475`) and the limit (`471`); an
  invitation lifts only `+i`. `+n` and `+m` are enforced on `PRIVMSG` (`404`)
  and `NOTICE` (dropped).
- `+b` keeps at most `MAX_CHANNEL_BANS` (50) masks, matched without
  backtracking (`mask_matches`, CWE-1333).
- Bad `MODE` input is answered (`461`, `472`, `696`) and changes nothing.
  `+i-i+i` now leaves the flag set.
- `JOIN` and `INVITE` require a `#` or `&` prefix; `&` names are channels for
  `MODE`, `PRIVMSG`, `NOTICE` and `WHO`.
