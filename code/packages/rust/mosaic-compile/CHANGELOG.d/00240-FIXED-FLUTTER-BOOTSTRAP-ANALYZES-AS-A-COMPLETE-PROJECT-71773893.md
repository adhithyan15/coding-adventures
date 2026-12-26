### Fixed - Flutter bootstrap analyzes as a complete project

Flutter project emission now writes Mosaic-owned analyzer configuration and a
package-name-correct widget smoke test. The documented `flutter create`
bootstrap preserves both files, and Linux acceptance runs whole-project
`flutter analyze` plus the generated permissive test rather than checking only
`lib/`.

