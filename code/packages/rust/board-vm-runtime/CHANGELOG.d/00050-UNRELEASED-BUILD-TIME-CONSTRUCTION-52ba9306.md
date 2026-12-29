## Unreleased — Build-time construction

- `Runtime::new` is now a `const fn`, so firmware can place the runtime in a `static` laid out by the image rather than build it on a boot stack (the Uno R4 WiFi's main stack is 1 KB).
