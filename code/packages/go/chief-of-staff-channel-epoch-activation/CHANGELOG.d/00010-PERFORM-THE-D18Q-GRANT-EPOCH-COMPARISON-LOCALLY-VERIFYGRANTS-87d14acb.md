- Perform the D18Q grant epoch comparison locally. `VerifyGrantSignature`
  deliberately takes no expected epoch, so a validly signed grant for another
  epoch would otherwise pass; D18T step 5 owns that check.

Prerequisite landed separately: `VerifyGrantSignature` in
`go/chief-of-staff-channel-crypto` (#11882).
