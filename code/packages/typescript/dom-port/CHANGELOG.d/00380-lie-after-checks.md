## Unreleased

- `createHostileDom` in lie mode answered `geometry.rect` and `elementAt`
  without calling the wrapped port, so forged handles and non-points passed
  (CWE-20). The wrapped checks now run first.
