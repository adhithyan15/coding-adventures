## Unreleased

- Fix (CWE-20, CWE-843): wrong argument types that were accepted or crashed
  with a `TypeError` are now refused with a typed error: `forms.read` field
  names, `geometry.elementAt` coordinates, component lifecycle shapes, array
  budget overrides, `utf8LengthUpTo`, `isScriptUrl`, and `createHostileDom`'s
  port, plan and `rewriteText` result.
