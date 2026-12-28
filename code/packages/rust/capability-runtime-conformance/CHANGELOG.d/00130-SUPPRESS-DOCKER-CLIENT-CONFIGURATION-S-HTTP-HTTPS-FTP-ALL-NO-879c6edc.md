- Suppress Docker client configuration's HTTP/HTTPS/FTP/ALL/NO proxy defaults,
  in both cases, using unset-only `--env NAME` directives with the cleared
  client environment. Keep the child environment audit strict and preserve
  owner configuration and daemon selection. A real-container regression uses
  a private synthetic proxy configuration; no proxy values are logged.
