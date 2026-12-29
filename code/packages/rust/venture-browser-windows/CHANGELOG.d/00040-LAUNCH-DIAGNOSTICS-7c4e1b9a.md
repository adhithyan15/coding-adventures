## Unreleased

- Name each step of host construction to a caller-supplied callback, through
  `new_reporting` and `venture_browser_windows_new_reporting`: bookmarks, text
  backend, start page fetch, first text measurement, first text shaping, and
  why construction failed. The library opens no file for this.

- The WinUI launch gate's timeout now reports the steps the app reached, what
  it printed and the matching Windows Application events.

