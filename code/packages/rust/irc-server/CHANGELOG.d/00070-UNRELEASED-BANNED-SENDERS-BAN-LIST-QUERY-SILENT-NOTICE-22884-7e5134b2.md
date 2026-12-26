## [Unreleased] — Banned senders, ban list query, silent NOTICE (#22884)

### Security

- A banned user who is neither operator nor voiced cannot send to the channel
  (`404`), member or not (CWE-863).
- `MODE <channel> +b` lists the bans (`367`, `368`) to members (`442`).
- No `NOTICE` is ever answered, whatever is wrong with it (CWE-406).
