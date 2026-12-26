## Unreleased - bound resources and stop leaks from issue 22609

### Security

- Spec size, depth, counts and string lengths are limited, and so are the
  number and length of arguments (CWE-400, CWE-674). Over a limit is a
  `SpecLimitError`, or `ParseErrors` of type `argv_limit_exceeded`.
- "Did you mean?" does a bounded amount of work, and at most 16 errors are
  reported (`ParseErrors.truncated`).
- Positional errors stop being made once the list is full, and an enum's
  values are listed in a message only up to 200 characters.
- Error messages no longer contain typed values (CWE-209); they are in the new
  `ParseError.value`. An unknown single-dash token is named by its first
  character only; a long one is quoted only with an `=value` (which is cut) or
  a suggestion; a command after an unknown flag is not quoted.
- Spec strings with control, text-direction or zero-width characters are
  refused at load, and help and version output are escaped (CWE-150). So are
  all default-ignorable characters (variation selectors among them) and lone
  surrogates, which also count 3 bytes toward a limit.
- Loading no longer searches the global flags' `requires` graph once per
  command.
- The built-in help and version flag definitions are frozen.
- A raised `maxArgs` with very many bad values no longer overflows the stack.

### Changed

- The core takes spec text and an injected `pathKind` (P28). New `src/core.ts`
  links no host access; the package root keeps the path-taking `Parser`,
  `SpecLoader`, `PositionalResolver`, `coerceValue` and `validateSpec`.
- `required_capabilities.json` names `src/node.host.ts` as the one reader.

### May refuse what was accepted before

- A `default` that is an object, and any non-string in `enum_values`,
  `aliases`, `requires` and the other lists (each a `SpecError`; some were a
  raw `TypeError` later). Help shows a list default as `["a","b"]`.

- A spec over a limit, or with a newline or other control character in any
  string but a `default`.
- More than 4096 arguments, or one above 32768 bytes (raise with `limits`).
