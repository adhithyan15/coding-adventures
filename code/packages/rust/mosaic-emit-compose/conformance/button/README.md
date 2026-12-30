# Headless Compose Button check

Compile the unchanged Kotlin emitted for the toolkit Button against a small
recording Compose SDK fake. The check reads the toolkit's existing stories,
then validates the material Button call's visible and accessible label,
identifier, enabled state, text size, padding, opacity and dispatched action.
A composition that does not construct the Button must fail inspection.

From this crate, use JDK 21, Gradle, and a local Mosaic compiler.

```sh
./conformance/button/check.sh /absolute/path/to/mosaic-compile
```

The fake models the Compose calls the generated Button uses and supplies
declarations for unused imports. The harness runs on the JVM. It checks
emitted bindings without claiming Android layout, accessibility-service, or
device validation. Run the same stories on Android for those checks.
