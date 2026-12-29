## Unreleased - Unexported detection tables (#24244)

- `ImportRules` and `CallRules` are now functions returning copies; the tables
  they copy are unexported, so nothing outside the package can edit them.
  Detection is unchanged.
