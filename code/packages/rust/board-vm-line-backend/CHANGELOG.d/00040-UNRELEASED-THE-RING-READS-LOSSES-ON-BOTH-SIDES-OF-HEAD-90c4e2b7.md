### Changed

- `RxRing::pop` reads `losses`, `head`, then `losses` again, and uses `head`
  only when the two loss counts agree. `PopPoint` names the four gaps.
