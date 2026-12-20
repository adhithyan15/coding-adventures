---
category: TypeScript / JavaScript
---

# Use an explicit dynamic call for intentionally incompatible typed boundary test inputs

The first post-fix native-view rejection controls directly cast a union containing
DataView/BigInt views to Uint8Array. Strict TypeScript correctly rejected that
incompatible assertion (TS2352), so no new tests ran. Production already had the
correct typed public interface and the internal-brand fix; neither needed to
be weakened to make an intentionally ill-typed fixture compile.

Call that fixed public function with Reflect.apply and the owned invalid value
to model an untyped JavaScript caller explicitly. Keep the one-argument runtime
arity and fixed-error assertions. Rerun the full compile-and-coverage command;
a passing library-only build did not establish acceptance of the test source.
