- Security: the generated TypeScript program template now requires `electron`
  `^43.10.1`, up from `^34.3.0`. With the `electron-builder` 26 change, a
  fresh lock of the template's registry dependencies has no `npm audit`
  findings. Programs generated earlier are not rewritten.
  The template also overrides the `minimatch` that `@electron/universal` pins
  (GHSA-c859-jr93-m5j4), and bounds the `tar` override to `^8.0.4` so it
  cannot resolve to a later major. The nested `minimatch` override keeps
  `@electron/asar` and `dir-compare` on `minimatch` 3, whose API they need.
  Both `minimatch` 11 overrides now start at `^11.0.10`, and the range
  selector reaches 11.0.9, because GHSA-3924-r96c-gp9w covers 11.0.6 through
  11.0.9.
