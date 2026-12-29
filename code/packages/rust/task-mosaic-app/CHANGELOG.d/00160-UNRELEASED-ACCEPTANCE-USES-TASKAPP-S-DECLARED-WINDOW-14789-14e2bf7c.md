## [Unreleased] — acceptance uses TaskApp's declared window (#14789)

The 1280 x 900 Compose acceptance viewport is now pinned to TaskApp's `[app]`
manifest declaration. The generated desktop app and its fit/overflow assertions
therefore measure the same window instead of two unrelated constants.

