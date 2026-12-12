### Give the corpus-wide script-pace check its own test and budget

- `tests/script-pace.test.ts`: the Punjabi three-sign witness test was split in
  two. The single-lesson and report checks stay on the 30 s default; the
  whole-corpus `measureRamp(loadEverything())` assertions are now their own
  test with an explicit 120 s budget, like the package's other corpus-wide
  cases. On the macOS runner the combined test ran past 30 s (#21106). No
  assertion changed.
