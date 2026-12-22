### Added

- **B06d: an in-house .NET coverage instrumenter** (`code/specs/B06d-dotnet-coverage-instrumenter.md`),
  the specification for replacing `coverlet.msbuild` and `coverlet.collector`
  with a tool of our own. Coverlet's MSBuild driver writes hits from
  `ProcessExit`, and vstest kills the test host about 100 ms after the session
  ends, so CI can read 0% for passing packages (#22497). The spec is built on
  the measurements of the `dotnet-assemblies` learning track (#22519):
  - a pure instrumenter over `System.Reflection.Metadata` with an
    instruction-object model, content-hash identity and a probe plan file;
  - flag probes with a canary;
  - an explicit flush from a vstest in-process data collector, before
    completion is reported;
  - a CLI boundary that stages a copy and never instruments in place;
  - distinct exit codes for no data, not instrumented and identity mismatch;
  - nine verification layers, each with a negative control, including the
    Python decoders as a second reader once #22510 and #22512 are fixed;
  - a per-package ratchet, and migration waves that start with a pilot of
    `fsharp/csharp-parser`, `fsharp/resistor` and `csharp/cli-builder`.

  The spec also records that 90 test projects have an inert coverage gate
  today, and it lists nine open questions for the owner. Nothing is
  implemented.
