- Perform the D18Q grant epoch comparison locally. `verify_grant_signature`
  deliberately takes no expected epoch, so a validly signed grant for another
  epoch would otherwise pass; D18T step 5 owns that check.
