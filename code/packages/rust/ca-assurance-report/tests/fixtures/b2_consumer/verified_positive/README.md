# Genuine positive B2 consumer bundle

This is a byte-for-byte copy of the actual writer-produced `b2_positive` package and its matching Warrant spec from `/tmp/vos-b2-positive-validated-47614096`. The package includes the real test manifest, assurance report, effect certificate, proof manifest, profile, capability declaration, and source inputs. It is retained as a portable consumer regression input; the test does not regenerate or edit these files.

Pinned inputs:

- Test manifest SHA-256: `47614096baf33b5e37dd27275397be37efc29797339d0812813adc0b160a46f9`
- Report SHA-256: `c185f907ae113bb8c5b2a5ecc1d01ee5391c97c9bfaafb91c701084ca49e4c52`
- Source frame SHA-256: `46ebfb4340146a2a57c66fb8b7728423995ceae89a13c9c4e2069d1776bbfa58`
- Warrant spec SHA-256: `71bb03e777d511a0692701e1cad9d1eff871a20503fce41965093f3f6368183d`
- Raw bindings SHA-256: `7b145e60baae0e7de868d91e0909ba6f36f35312768db27786040b6ca8f2494f`
- Effect certificate SHA-256: `c41c6673a69bb265d5477e54196b374bd82a679587521b8264af2066b8241334`

The originating consumer check was `--check --allow-unverified`, which completed in report-only mode. The ordinary check correctly refused eight static attestations that remain unverified. The bundle includes three source-equivalence refusals and does not assert cost or constant-time proof.
