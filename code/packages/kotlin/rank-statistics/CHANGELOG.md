# Changelog

## 0.1.0

- Add a non-mutating sample median and exact median interval.
- Pin exact cutoff endpoints for samples up to 10,000 observations.
- Declare the package's explicit pure-computation capability profile.
- Configure `kotlin.compiler.execution.strategy=in-process` and `kotlin.incremental=false` in `gradle.properties` so Kotlin Gradle Plugin 2.1.20 does not leave a background compile daemon holding output pipes open on Windows.
