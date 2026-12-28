# sql-csv-source (TypeScript)

A thin adapter that connects `@coding-adventures/sql-execution-engine` to
CSV text. The CSV text comes from an injected `CsvTableReader`, so the package
itself never touches the filesystem; an application adapter typically maps each
`tablename.csv` in a directory to one queryable table.

## How it fits in the stack

```
CsvTableReader (app-supplied: files, memory, ...)
       │
       ▼
 CsvDataSource          ← this package
       │
       ▼
sql-execution-engine    ← runs SELECT queries
       │
       ▼
  QueryResult
```

## Quick start

```typescript
import { CsvDataSource } from "@coding-adventures/sql-csv-source";
import { execute } from "@coding-adventures/sql-execution-engine";

// Wire the real filesystem at the application boundary, never in the library.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const dir = "path/to/csv/dir";
const source = new CsvDataSource({
  readTable: (name) => {
    // The table name comes from the SQL text, so confine it to `dir`:
    // accept plain identifiers only, never path separators or `..`.
    if (!/^[A-Za-z0-9_]+$/.test(name)) return undefined;
    const path = join(dir, `${name}.csv`);
    return existsSync(path) ? readFileSync(path, "utf-8") : undefined;
  },
});
const result = execute("SELECT name FROM employees WHERE active = true", source);
result.rows.forEach(row => console.log(row.name));
// Alice
// Bob
// Dave
```

## Type coercion

| CSV string  | TypeScript value |
|-------------|------------------|
| `""`        | `null` (SQL NULL)|
| `"true"`    | `true`           |
| `"false"`   | `false`          |
| `"42"`      | `42` (number)    |
| `"3.14"`    | `3.14` (number)  |
| `"hello"`   | `"hello"` (string)|

## Installation

```bash
npm install @coding-adventures/sql-csv-source
```

## Dependencies

- `@coding-adventures/csv-parser` — parses CSV text into row objects
- `@coding-adventures/sql-execution-engine` — executes SELECT queries
