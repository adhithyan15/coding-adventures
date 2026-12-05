# fsharp/test-bootstrap

An idiomatic F# face for the deterministic verification testing stack over
[`csharp/test-bootstrap`](../../csharp/test-bootstrap), referenced with a `ProjectReference`.
One engine, not two: F# compiles to the same CIL and shares the .NET runtime with C#, so
all arithmetic, PRNG streams, TFV parsing, deep equality, shrinking, and fuzzing stay
bit-exact across both lanes.

- **Level 0 bootstrap harness & Level 1 matchers**
  ([TF01m](../../../specs/TF01m-fsharp-test-bootstrap.md), parent
  [TF01](../../../specs/TF01-bootstrap-harness.md)): `CodingAdventures.TestBootstrap.FSharp.Tfv`
  and `CodingAdventures.TestBootstrap.FSharp.L0` — typed `TfvValue` union, strict parser/encoder,
  closed 15-ID failure vocabulary, `Suite`/`Harness` (`# tf-lane: fsharp`), declarative DSL
  (`suite`, `test`, `unitTest`, `group`, `beforeEach`, `afterEach`, `skip`, `todo`, `runMain`),
  `expect` / `expectThrown` / `Expect` matchers, and the 85-case `test-bootstrap-v1` self-corpus.
- **Level 2 property-based testing** ([VER05l](../../../specs/VER05l-fsharp-pbt-binding.md)):
  `CodingAdventures.TestBootstrap.FSharp` (`Gen<'T>`, `gen { }`, `Prop.check`, `Verdict`).
- **Level 2 coverage-guided fuzzing** ([VER06m](../../../specs/VER06m-fsharp-fuzz-binding.md)):
  `CodingAdventures.TestBootstrap.FSharp.Fuzzing` (`fuzz { }`, `Campaign.run`, mutators,
  signatures, TAP).

```text
 Level 1: expect x |> Expect.toEqual y
                   │
 Level 0: suite [...] |> runMain argv ──► TAP v14 (# tf-lane: fsharp, 1..N, 15-ID gate)
                   │
 Level 2: Prop.check (PBT) / Campaign.run (Fuzz)
                   │
                   ▼
          C# engine (CodingAdventures.TestBootstrap)
```

## Level 0 & Level 1 Usage

```fsharp
open CodingAdventures.TestBootstrap.FSharp.Tfv
open CodingAdventures.TestBootstrap.FSharp.L0

let mySuite =
    suite [
        test "tfv/deep-equal" (fun ctx ->
            ctx.DeepEqual(Tfv.ofInt64 (2L + 2L), Tfv.ofInt64 4L))
        group "math" [
            unitTest "expect-matchers" (fun () ->
                expect [ 1; 2; 3 ] |> Expect.toContain 2
                expect (Some 42) |> Expect.toBeSome
                expect -0.0 |> Expect.not_ |> Expect.toBe +0.0
                expectThrown (fun () -> failwith "boom") |> Expect.toThrowMessage "boom")
        ]
    ]

// Runs with --seed <u64> and --sabotage always-pass, emitting TAP v14 (# tf-lane: fsharp).
let exitCode = mySuite |> runMain [||]
```

Standalone self-corpus CLI (`code/specs/fixtures/test-bootstrap-v1/cases.tfv`, 85 cases):

```sh
dotnet run --project cli/CodingAdventures.TestBootstrap.FSharp.Cli.fsproj --disable-build-servers
python3 ../../../scripts/warrant_negctl.py -- dotnet run --no-build --project cli/CodingAdventures.TestBootstrap.FSharp.Cli.fsproj --disable-build-servers -- --sabotage always-pass
```

## Property-Based Testing (pbt-v1)

```fsharp
open CodingAdventures.TestBootstrap.FSharp

let pairs =
    gen {
        let! n = Gen.integer 1I 10I
        let! xs = Gen.list 0 5 Gen.u8
        return (n, xs)
    }

// Local run: show the seed and the minimal witness. The default options REDACT (fail closed).
let options = { Options.defaults with Ci = Off }

match Prop.check 42UL options (Gen.integer 0I 1000I) (fun x -> x < 10I) with
| Passed n -> printfn "%d cases held" n
| Failed f -> printfn "%s: minimal %A (seed %A)" f.FailureId f.Minimal f.Seed   // minimal 10
| Exhausted f -> printfn "nothing valid was evaluated: %s" f.Message
```

* `Gen.map/filter/bind/oneOf/frequency/list/tuple/tuple3`, primitives
  (`bool u8 u64 i128 integer int64 bytes`) and `Gen.custom`.
* `Prop.check seed options gen prop`, `Prop.forAll gen prop`, `Prop.toResult`,
  `Prop.assertPassed`. `prop` returns `true` when the property **holds**.
* `Verdict<'T> = Passed | Failed | Exhausted`. A redacted verdict carries
  `None` for seed, counterexample and minimal.
* An exception thrown by any F# function (generator, property, filter predicate,
  `gen { }` body) reaches the engine's own handling: `property-exhausted` while
  generating, `property-panic` in the property.
* A `Prop.check` nested inside a property is charged to the outermost check's
  shrink budget; the binding never opens a fresh budget root.

## Fuzzing (fuzz-v1)

The same package binds the coverage-guided fuzz engine of
[`csharp/test-bootstrap`](../../csharp/test-bootstrap) (spec
[VER06m](../../../specs/VER06m-fsharp-fuzz-binding.md)); again one engine, no copy.

```fsharp
open CodingAdventures.TestBootstrap.FSharp.Fuzzing

let report =
    fuzz {
        seed 7UL
        iterations 500
        seeds [ [| 1uy; 2uy |] ]
        target (fun data h ->
            h.Edge "entry"                       // caller-reported coverage
            h.Tick()                             // one unit of work: the step budget
            if data.Length > 3 && data.[0] = 0x41uy then h.Edge "long-a"
            if data.Length > 3 && data.[3] = 0uy then failwith "boom")   // any exception is a crash
    }

printfn "%A" report                              // counts only: never bytes, corpus or seed
for c in report.Crashes do printfn "%s %s" c.Signature c.Kind
for line in Tap.failures report "my-target" 1 do printfn "%s" line   // not ok 1 - my-target [fuzz-crash:...]
```

* `Campaign.run corpus options target` is the explicit form; `FuzzOptions` is a record
  (`{ FuzzOptions.defaults with MaxIterations = 5 }`) whose `%A`/`ToString` omit the seed.
* `FuzzReport` and `CrashRecord` are classes: input bytes and the seed are reachable only by
  `crash.MinimalInput ()`, `report.Corpus ()` and `report.Seed`.
* Every fuzz-v1 operation has a wrapper: `Mutate.bitFlip/byteFlip/byteArithmetic/boundaryInsert/
  blockDelete/blockInsert/blockDuplicate/splice/sequence`, `Admission.admit`, `Energy.calculate`,
  `Signature.crash/isDuplicate`, `Tap.format/failures`, `FuzzFailureId.isValid`.
* A fresh `Handle` serves each execution and is retired afterwards; budgets are sticky (a
  target that swallows the sentinel is still a timeout or OOM). An exception from F# code,
  `failwith`, `Async.RunSynchronously` or `task { }` reaches the engine unchanged.
* **Await every `async { }` you start inside a target.** A workflow started with
  `Async.Start` and forgotten outlives the run; it may call `h.Edge` (a no-op once retired) but
  not `h.Tick`/`h.Reserve` (they throw), and an exception escaping it is unhandled on the thread
  pool. Crash signatures name F# closures (which carry source line numbers), so prefer a named
  function for a target whose signature must survive edits (VER06m section 6).

## Conformance

* **L0 (`test-bootstrap-v1`)**: `SelfCorpus` replays all 85 cases (8 ops) exclusively through the
  F# L0/TFV surface, verified by unit tests, `Cli/Program.fs`, `warrant_negctl.py -- --sabotage
  always-pass`, `bootstrap_harness_conformance.py`, and four F#-layer L0 sabotage seams.
* **PBT (`pbt-v1`)**: `FsCorpusRunner` replays all 25 cases (exact outputs, minimals, shrink step
  counts) through the F# API, plus per-op negative controls and F#-layer sabotage seams.
* **Fuzz (`fuzz-v1`)**: `FsFuzzCorpusRunner` replays all 25 cases (14 ops) through the F# API,
  with nine fuzz sabotage seams.

## Build

```sh
sh BUILD   # dotnet test (Coverlet >= 95% line), standalone CLI, warrant_negctl, bootstrap_harness_conformance
```
