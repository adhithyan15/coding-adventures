# Changelog

## Unreleased

- **Literal dependency declarations.** `app/build.gradle.kts` writes the Room version (2.6.1) literally instead of through a `val`, so the third-party dependency policy can read it literally. No behaviour change.
- **Gradle wrapper pins its download.** `gradle-wrapper.properties` gains
  `distributionSha256Sum` (gradle-8.11.1-bin.zip), Gradle's published checksum for the zip it
  names, so the wrapper refuses a download that does not match.

## [1.0.0] — 2026-03-30

### Added
- `WaterEntry` `@Entity` — autoGenerate PK, timestampMs (Long), amountMl (Int, default 250)
- `WaterDao` — `suspend insert()` + `COALESCE(SUM) WHERE timestampMs >= :startOfDayMs` returning `Flow<Int>`
- `WaterDatabase` — `@Database` singleton with double-checked locking
- `WaterRepository` — wraps DAO, `logDrink()` on `Dispatchers.IO`, `startOfDayMs()` via Calendar
- `WaterViewModel` — `StateFlow<Int>` via `stateIn(Eagerly, initialValue=0)`
- `MainActivity` — Compose UI matching 02-water-counter layout, "Saved locally" badge
- Room 2.6.1 + KSP 2.1.0-1.0.29 dependencies
- README.md and CHANGELOG.md
