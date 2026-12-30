UNRELEASED — Declare test-bootstrap type-only module imports

Mark the harness's type-only imports and Verdict re-export explicitly so
a native TypeScript test lane can load the original source modules.
