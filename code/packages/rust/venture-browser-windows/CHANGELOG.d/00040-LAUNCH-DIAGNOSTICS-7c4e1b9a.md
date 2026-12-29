## Unreleased

- Name each step of host construction to a caller-supplied callback, through
  `new_reporting` and `venture_browser_windows_new_reporting`: bookmarks, text
  backend, start page fetch, first text measurement, first text shaping, and
  why construction failed. The library opens no file for this, and without a
  callback the constructors wrap and format nothing.

- Phase lines carry little: the start page URL without user name, password,
  query or fragment and at most 200 characters (the scheme alone for `data:`
  and other non-HTTP URLs); nothing for the resources a page names; and a kind
  rather than the message for fetch, load and bookmark errors. A panic message
  is cut to 200 characters, and withheld if it names a path or URL.

- The WinUI launch gate's timeout now reports the steps the app reached, what
  it printed and the matching Windows Application events. It shows the phases
  of the last launch, however many lines later renders append, and gives the
  event query 15 seconds before stopping it.
