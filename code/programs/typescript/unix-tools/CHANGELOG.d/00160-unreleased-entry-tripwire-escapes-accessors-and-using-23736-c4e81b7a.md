### [Unreleased] Close two false passes in the entry tripwire (#23736)

#### Fixed

- The test that checks a tool acts on load only through its guard compared
  names as typed, so a `\uXXXX` escape could hide a declaration that shadows
  an allowed helper. It now compares the names the parser reads.
- It let accessors and methods through to allowed helpers, which can call
  them (`fileURLToPath` reads `href`, and converts `pathname` to a string).
  Accessors, object and static members named `toString` or `valueOf`, methods
  written inside a helper's arguments, and top-level `using` are now rejected.
  No tool used any of them; no tool's behaviour changes.
