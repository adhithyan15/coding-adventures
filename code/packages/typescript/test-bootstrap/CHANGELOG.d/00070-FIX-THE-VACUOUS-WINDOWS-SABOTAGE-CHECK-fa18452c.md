### Fix the vacuous Windows sabotage check

- Fixed `BUILD_windows`: the sabotage check was `findstr /b "not ok "`, which `findstr` reads as the two alternatives `not` and `ok`, so any passing `ok N` line satisfied it and the negative control passed vacuously. It is now the literal match `findstr /B /C:"not ok "` (WD-HARN1c).
