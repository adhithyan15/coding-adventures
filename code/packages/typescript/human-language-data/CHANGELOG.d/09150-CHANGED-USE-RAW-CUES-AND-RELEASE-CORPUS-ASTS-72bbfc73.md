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
  narration chapters. The complete 254-file coverage command is still pending;
  no suite-speedup claim is made yet.
