- `validate` refuses two hosts claiming the same tool, which matters on this
  path: two agents independently declaring `artifact.write` is an ordinary
  authoring mistake and must not resolve to whichever host was seen last.
