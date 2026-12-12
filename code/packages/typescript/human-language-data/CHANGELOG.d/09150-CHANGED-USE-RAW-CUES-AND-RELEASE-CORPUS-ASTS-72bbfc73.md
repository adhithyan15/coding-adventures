### Performance — Avoid unused speech rendering in corpus modality checks

- Added a raw delivery-cue view that shares the public narration bracket scan.
  Driver-safety detectors now read raw cue content directly, without rendering
  Markdown to speech and reparsing authored cues. Public narration output is
  unchanged.
- Modality corpus tests still derive the full manifest from every real lesson,
  then retain only `lessonId`, `language`, and `type` for later assertions and
  release the parsed AST references before the independent committed-owner
  check.
- A warm 63,268-lesson profile attributed about 1.017 seconds per manifest
  build to speech rendering in the detector path. A bounded exact-text cache
  simulation saved about 0.06 seconds and was rejected. The earlier full
  coverage run timed out in the modality hook, so no full-suite speedup is
  claimed until the unchanged full coverage command passes.
- The inventory-only fixture candidate was rejected after the unchanged output
  assertions showed that the planner needs full lesson and curriculum inputs;
  that test remains on the shared corpus.
- Focused narration-cues, drivable-instructions, and modality-manifest tests
  pass 354/354, and `tsc` passes. A pinned-baseline comparison on the same
  63,268 lessons produced byte-identical full modality manifests and rendered
  narration chapters. With Node v22.23.5 and absent task-local lesson and
  narration caches at start, the cold 254-file coverage command passed with 4,608
  tests passed, 1 skipped, and 91.95% line coverage against the unchanged 85%
  threshold. It took 1,375.923 seconds in the in-process subprocess timer. The
  earlier cold run failed one modality hook at 1,356.933 seconds, so this proves
  a complete local pass but not a wall-time speedup or a sub-ten-minute build;
  hosted CI remains pending.
