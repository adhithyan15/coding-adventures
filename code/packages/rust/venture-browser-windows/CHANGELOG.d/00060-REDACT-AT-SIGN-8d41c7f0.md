## Unreleased

- The `fetch-started` phase line no longer carries any part of the start page
  URL, so that user names, passwords and tokens stay out of the log whatever
  shape the URL has. It names the scheme of the URL the caller passed in.
