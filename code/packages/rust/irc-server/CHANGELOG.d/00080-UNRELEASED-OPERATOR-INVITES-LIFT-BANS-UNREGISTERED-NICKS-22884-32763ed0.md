## [Unreleased] — Operator invites lift bans; unregistered nicks (#22884)

### Security

- An operator's invitation lets a banned user `JOIN` (RFC 2811 §4.3.1); the
  ban still stops them sending.
- `PRIVMSG` and `WHOIS` answer `401` for a connection that has not registered,
  and a `NOTICE` to it is dropped.
- Channel names may not contain BEL.
