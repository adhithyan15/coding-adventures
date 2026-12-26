- Second review: a source's own source map could mark code that never ran as
  covered. Test compiles now need `sourceMap: true`, and no source or test may
  contain `sourceMappingURL` or `sourceURL`. Every import form is held to
  builtins and declared packages; lockfile addresses must be the entry's own.
