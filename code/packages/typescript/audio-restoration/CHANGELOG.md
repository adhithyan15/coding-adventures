# Changelog

## 0.1.0

- Initial TypeScript implementation of `AUD03` (`@coding-adventures/audio-restoration`).
- Implemented `error.ts` with all `AUD03` resource bounds, `RestorationError` fail-closed taxonomy, hardened `WorkBudget`, Jury stability + exact pole radius verification (`verifyBiquadPoles`, `finalizeBiquad`), `BiquadState`, FTZ canonicalization (`1.0e-30`), and all `audio-restoration.warrant` exact-domain scalar validators.
- Implemented self-contained iterative radix-2 `rfftScalar` / `irfftScalar` on `Float64Array` in `fft.ts` with `WorkBudget` charging and zero recursion.
- Implemented `SpectralDenoiser` (`denoiser.ts`), `DeClicker` & `DeCrackle` (`declicker.ts`), `DeClipper` (`declipper.ts`), `DeHummer` (`dehummer.ts`), `DeEsser` (`deesser.ts`), `DcRemover`, `removeDcMean`, `removeDcMeanInplace`, `PhaseRepair`, `repairStereoPhase` (`dc_remover.ts`), and composable transactional `RestorationChain` (`chain.ts`).
- Added byte-identical `audio-restoration.warrant`, `required_capabilities.json` (`capabilities: []`), unit tests (`tests/test_unit.ts`), hostile-input security tests (`tests/test_hostile_inputs.ts`), and `SplitMix64` property-based tests (`tests/test_pbt.ts`).
