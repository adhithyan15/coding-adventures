# Hash Blog responsive audit fixtures

The TypeScript Blog source-input registry now includes tracked HTML and JSON
files under `fixtures/responsive`. These files are loaded by the real Chromium
audit tests, so editing a route fixture must change the Blog package hash and
select the Blog build target.
