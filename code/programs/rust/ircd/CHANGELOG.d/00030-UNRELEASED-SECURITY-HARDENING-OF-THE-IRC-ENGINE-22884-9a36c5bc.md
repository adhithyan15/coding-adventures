## [Unreleased] — Security hardening of the IRC engine (#22884)

### Security

- Refuses to start with a server name, MOTD or OPER password that could forge
  protocol lines, and reports (rather than sends) an unwritable response.
