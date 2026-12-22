### Added

- **B06d: an in-house .NET coverage instrumenter** (`code/specs/B06d-dotnet-coverage-instrumenter.md`),
  the specification for replacing `coverlet.msbuild` and `coverlet.collector`
  with a tool of our own. Coverlet's MSBuild driver writes hits from
  `ProcessExit`, and vstest kills the test host about 100 ms after the session
  ends, so CI can read 0% for passing packages (#22497). The spec is built on
  the measurements of the `dotnet-assemblies` learning track:
  - a pure instrumenter over `System.Reflection.Metadata` with an
    instruction-object model, content-hash identity and a probe plan file;
  - flag probes, and an explicit flush from a vstest in-process data
    collector before completion is reported;
  - a CLI boundary that stages a copy and never instruments in place;
  - distinct exit codes for no data, not instrumented, identity mismatch and
    tool fault;
  - nine verification layers, each with a negative control;
  - a two-sided ratchet, and migration waves that start with a pilot of
    `fsharp/csharp-parser`, `fsharp/resistor` and `csharp/cli-builder`.

  Two owner decisions are recorded. The collector shim is a second binding
  site whose grant is one directory, create and rename only, in its own
  capability file. Hits delivered only by the `ProcessExit` fallback fail in
  CI and warn locally, through a required `--on-fallback fail|warn` flag that
  `ci.yml` sets explicitly.

  **Revision 2** answers the round-1 adversarial review:
  - *H1:* one offset map now moves region **ends** as well as starts onto the
    probe (chapter 3, section 7.2), worked on `Ch3.ParseOr`. The r1 rule put
    probes inside two regions at once.
  - *H2:* the ratchet gains permanent per-package floor shards and a positive
    half. Every BUILD and BUILD_windows that runs `dotnet test` must carry a
    real gate at or above its recorded floor, over its recorded modules.
    Floors may never fall.
  - *H3:* the spec now states that no C# or F# capability analyzer exists.
    The source layer is reported as not run, an IL allowlist scan is the
    interim primary layer, and extending the schema's exception-language enum
    to `csharp` is a prerequisite of slice 4.
  - *MEDIUM findings:*
    - a per-run nonce, fixed non-replacing snapshot names, and a start
      marker;
    - the same-name rule (any foreign MVID is exit 4), with the canary
      redefined as a harness self-test;
    - 83 phantom gates, not 90;
    - BUILD steps written one line per shell;
    - a single-assembly collector passed by `--collector`;
    - the missing CLI grants;
    - load-context enumeration and reflection moved from the harness into
      the shim;
    - force-JIT moved out of the testhost;
    - slice 1 split into a reader and dumper (1a) and a writer (1b);
    - F# `inline` detection recorded as gap G1, with corrected F# resource
      names;
    - child-process hits;
    - an explicit threat model.
  - Seven questions stay pending with recommendations (Q2, Q4–Q9), and three
    are new (N1 child processes, N2 hostile test code, N3 the collector-DLL
    grant).
  - The spec shrank from 1,113 to about 970 lines.

  Nothing is implemented.
