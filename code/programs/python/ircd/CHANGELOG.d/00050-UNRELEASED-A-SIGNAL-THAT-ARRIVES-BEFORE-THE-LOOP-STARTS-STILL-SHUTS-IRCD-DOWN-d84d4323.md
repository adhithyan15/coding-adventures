## Unreleased — a signal that arrives before the loop starts still shuts ircd down

### Fixed

- A SIGINT or SIGTERM delivered after the handlers are installed but before `loop.run()` starts is no longer lost (CWE-364, #23281). The fix is in `irc-net-selectors`; tests here deliver each signal at install time and check that `main()` returns.
