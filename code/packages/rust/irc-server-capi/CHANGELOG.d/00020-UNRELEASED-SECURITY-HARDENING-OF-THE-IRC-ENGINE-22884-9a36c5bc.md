## [Unreleased] — Security hardening of the IRC engine (#22884)

### Security

- A CR in the server name, MOTD or OPER password now makes `irc_server_new`
  return NULL (enforced by the engine; a test was added here).
