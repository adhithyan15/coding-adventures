- Security: the generated TypeScript program template now requires `electron`
  `^43.10.1`, up from `^34.3.0`. With the `electron-builder` 26 change, a
  fresh lock of the template's registry dependencies has no `npm audit`
  findings. Programs generated earlier are not rewritten.
