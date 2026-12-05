// ===========================================================================
// CodingAdventures.TestBootstrap.FSharp.L0: TF01 Level 0 harness & run protocol
// ===========================================================================
//
// This file implements the F# Level 0 bootstrap harness (`TF01m`, `TF01`),
// delegating pure primitives (SplitMix64, FNV-1a 64, UTF-8 byte-ordered
// shuffling, argument parsing, YAML scalar quoting, closed 15-ID failure
// vocabulary, and verdict core) to `CodingAdventures.TestBootstrap` while
// owning the F# `Suite`/`Harness` (`# tf-lane: fsharp`), F# test DSL
// (`suite`, `test`, `unitTest`, `group`, `beforeEach`, `afterEach`, `skip`,
// `todo`), and `L0Runner` / `runMain`.
//
//   ids ──sort UTF-8──► SplitMix64(runSeed) shuffle ──► "1..N" flushed
//                                                          │
//   TAP v14 (# tf-lane: fsharp) ◄── 15-ID gate ◄── try/catch (non-OOM) ◄── Ctx(subSeed)

namespace CodingAdventures.TestBootstrap.FSharp.L0

open System
open System.Collections.Generic
open System.Globalization
open System.IO
open System.Text
open CodingAdventures.TestBootstrap.FSharp.Tfv

[<AutoOpen>]
module internal L0EngineTypes =
    type CsSplitMix64 = CodingAdventures.TestBootstrap.Prng.SplitMix64
    type CsL0FailureIds = CodingAdventures.TestBootstrap.L0.L0FailureIds
    type CsVerdict = CodingAdventures.TestBootstrap.L0.Verdict
    type CsCtx = CodingAdventures.TestBootstrap.L0.Ctx
    type CsRunOptions = CodingAdventures.TestBootstrap.L0.RunOptions
    type CsSuite = CodingAdventures.TestBootstrap.L0.Suite
    type CsAssertionFailedException = CodingAdventures.TestBootstrap.L0.AssertionFailedException

/// <summary>Recoverable-exception policy matching the C# engine: never swallow <see cref="OutOfMemoryException"/>.</summary>
module internal Safe =

    let recoverable (ex: exn) : bool = not (ex :? OutOfMemoryException)

    let clip (s: string) (limit: int) : string =
        if isNull s then ""
        elif s.Length <= limit then s
        else s.Substring(0, limit) + "..."

    let safeString (value: obj) : string =
        try
            let rendered = if isNull value then "null" else value.ToString()
            clip (if isNull rendered then "null" else rendered) 200
        with ex when recoverable ex ->
            if isNull value then "null" else value.GetType().FullName

/// <summary>Test-only sabotage switches for the F# L0 layer. Production code never writes them.</summary>
module internal L0Seams =
    let mutable seedOffset = 0UL
    let mutable forceDeepEqualPass = false
    let mutable forceErrorIsPass = false
    let mutable acceptAnyFailureId = false

    let reset () =
        seedOffset <- 0UL
        forceDeepEqualPass <- false
        forceErrorIsPass <- false
        acceptAnyFailureId <- false

// ---------------------------------------------------------------------------
// PRNG & Hashing (delegated to CodingAdventures.TestBootstrap.Prng)
// ---------------------------------------------------------------------------

/// <summary>
/// Deterministic SplitMix64 PRNG, FNV-1a 64 hash, per-test sub-seed derivation,
/// and UTF-8 byte-ordered Fisher–Yates shuffle (TF01 section 5.1–5.2).
/// </summary>
[<RequireQualifiedAccess>]
module Prng =

    /// <summary>Wrapper around the C# SplitMix64 generator.</summary>
    type SplitMix64(seed: uint64) =
        let rng = CsSplitMix64(seed + L0Seams.seedOffset)

        /// <summary>Draws the next 64-bit unsigned word.</summary>
        member _.NextU64() : uint64 = rng.NextU64()

        /// <summary>Draws a uniform integer in <c>[0, n)</c> for <c>1 &lt;= n &lt;= 2^32</c>.</summary>
        member _.Bounded(n: uint64) : uint64 = rng.Bounded(n)

        /// <summary>Draws a uniform non-negative integer strictly below <paramref name="span"/>.</summary>
        member _.BoundedBig(span: bigint) : bigint = rng.BoundedBig(span)

    /// <summary>64-bit FNV-1a hash of <paramref name="data"/>.</summary>
    let fnv1a64 (data: byte[]) : uint64 =
        if isNull data then
            raise (ArgumentNullException(nameof data))
        CsSplitMix64.Fnv1a64(ReadOnlySpan<byte>(data))

    /// <summary>64-bit FNV-1a hash of the UTF-8 encoding of <paramref name="text"/>.</summary>
    let fnv1a64Text (text: string) : uint64 = CsSplitMix64.Fnv1a64(text)

    /// <summary>Derives an isolated per-test sub-seed: <c>SplitMix64(runSeed ^^^ fnv1a64(utf8(id))).NextU64()</c>.</summary>
    let subSeed (runSeed: uint64) (id: string) : uint64 =
        CsSplitMix64.SubSeed(runSeed + L0Seams.seedOffset, id)

    /// <summary>
    /// Sorts a copy of <paramref name="ids"/> by unsigned UTF-8 byte order and shuffles with
    /// Fisher–Yates driven by <c>SplitMix64(runSeed)</c>.
    /// </summary>
    let shuffleOrder (runSeed: uint64) (ids: string seq) : string list =
        CsSplitMix64.ShuffleOrder(runSeed + L0Seams.seedOffset, ids) |> List.ofSeq

// ---------------------------------------------------------------------------
// Closed 15-ID failure vocabulary
// ---------------------------------------------------------------------------

/// <summary>The closed 15-ID failure vocabulary across TF01 (L0), VER05 (PBT), and VER06 (Fuzz).</summary>
[<RequireQualifiedAccess>]
module FailureId =

    [<Literal>]
    let notDeepEqual = CsL0FailureIds.NotDeepEqual

    [<Literal>]
    let noError = CsL0FailureIds.NoError

    [<Literal>]
    let wrongError = CsL0FailureIds.WrongError

    [<Literal>]
    let panic = CsL0FailureIds.Panic

    [<Literal>]
    let corpusMismatch = CsL0FailureIds.CorpusMismatch

    [<Literal>]
    let corpusMalformed = CsL0FailureIds.CorpusMalformed

    [<Literal>]
    let propertyCounterexample = CsL0FailureIds.PropertyCounterexample

    [<Literal>]
    let propertyExhausted = CsL0FailureIds.PropertyExhausted

    [<Literal>]
    let propertyTimeout = CsL0FailureIds.PropertyTimeout

    [<Literal>]
    let propertyPanic = CsL0FailureIds.PropertyPanic

    [<Literal>]
    let fuzzCrash = CsL0FailureIds.FuzzCrash

    [<Literal>]
    let fuzzTimeout = CsL0FailureIds.FuzzTimeout

    [<Literal>]
    let fuzzOom = CsL0FailureIds.FuzzOom

    [<Literal>]
    let fuzzLeak = CsL0FailureIds.FuzzLeak

    [<Literal>]
    let fuzzPanic = CsL0FailureIds.FuzzPanic

    /// <summary>All 15 registered failure IDs in canonical order.</summary>
    let registered : string list = CsL0FailureIds.RegisteredFailureIds |> List.ofSeq

    /// <summary>True iff <paramref name="candidate"/> is an exact ordinal match for one of the 15 registered IDs.</summary>
    let isRegistered (candidate: string) : bool =
        if L0Seams.acceptAnyFailureId then
            true
        else
            CsL0FailureIds.IsRegisteredFailureId(candidate)

// ---------------------------------------------------------------------------
// Verdict core
// ---------------------------------------------------------------------------

/// <summary>
/// The outcome of a Level 0 check or test body (TF01 section 3).
/// </summary>
/// <remarks>
/// Constructing <see cref="Fail"/> directly does not restrict <c>failureId</c>; the runner enforces
/// <see cref="FailureId.isRegistered"/> at the TAP serialization boundary (TF01 section 5.3).
/// </remarks>
type Verdict =
    | Pass
    | Fail of failureId: string * message: string

/// <summary>Pure verdict functions delegating to the C# L0 verdict core.</summary>
[<RequireQualifiedAccess>]
module Verdict =

    /// <summary>The passing verdict.</summary>
    let pass : Verdict = Verdict.Pass

    /// <summary>Constructs a failing verdict with <paramref name="failureId"/> and <paramref name="message"/>.</summary>
    let fail (failureId: string) (message: string) : Verdict =
        Verdict.Fail(failureId, if isNull message then "" else message)

    /// <summary>True when <paramref name="verdict"/> is <see cref="Verdict.Pass"/>.</summary>
    let isPass (verdict: Verdict) : bool =
        match verdict with
        | Verdict.Pass -> true
        | Verdict.Fail _ -> false

    /// <summary>True when <paramref name="verdict"/> is <see cref="Verdict.Fail"/>.</summary>
    let isFail (verdict: Verdict) : bool = not (isPass verdict)

    let internal ofEngine (verdict: CsVerdict) : Verdict =
        if verdict.IsPass then
            Verdict.Pass
        else
            Verdict.Fail(verdict.FailureId, if isNull verdict.Message then "" else verdict.Message)

    /// <summary>Pure TF01 §3.1 deep equality returning <c>Pass</c> or <c>Fail("not-deep-equal", ...)</c>.</summary>
    let deepEqual (actual: TfvValue) (expected: TfvValue) : Verdict =
        CsVerdict.DeepEqual(TfvConvert.toEngine actual, TfvConvert.toEngine expected) |> ofEngine

    /// <summary>Pure TF01 §3.2 error check returning <c>Pass</c>, <c>Fail("no-error", ...)</c>, or <c>Fail("wrong-error", ...)</c>.</summary>
    let errorIs (raised: string option) (expectedId: string) : Verdict =
        CsVerdict.ErrorIs(Option.toObj raised, expectedId) |> ofEngine

// ---------------------------------------------------------------------------
// Run protocol types
// ---------------------------------------------------------------------------

/// <summary>Command-line options for an L0 test run (TF01 sections 5.2, 6, and 8.3).</summary>
type RunOptions = { Seed: uint64; Sabotage: bool }

/// <summary>Command-line parsing helpers for <see cref="RunOptions"/>.</summary>
[<RequireQualifiedAccess>]
module RunOptions =

    /// <summary>Exit code returned on invalid CLI flags (TF01 section 5.3).</summary>
    [<Literal>]
    let usageExit = CsRunOptions.UsageExit

    /// <summary>Default run options: seed 0, sabotage disabled.</summary>
    let defaults : RunOptions = { Seed = 0UL; Sabotage = false }

    /// <summary>Parses CLI arguments without throwing, returning <c>Ok options</c> or <c>Error message</c>.</summary>
    let tryParseArgs (args: string seq) : Result<RunOptions, string> =
        let mutable parsed = Unchecked.defaultof<CsRunOptions>
        let mutable err = null
        if CsRunOptions.TryParseArgs(args, &parsed, &err) then
            Ok { Seed = parsed.Seed; Sabotage = parsed.Sabotage }
        else
            Error(if isNull err then "invalid arguments" else err)

    /// <summary>Parses CLI arguments or raises <see cref="ArgumentException"/> on invalid input.</summary>
    let parseArgs (args: string seq) : RunOptions =
        let parsed = CsRunOptions.ParseArgs(args)
        { Seed = parsed.Seed; Sabotage = parsed.Sabotage }

/// <summary>
/// Per-test execution context carrying the isolated sub-seed and mediating access to the
/// verdict core so <c>--sabotage always-pass</c> stands between the test and the core.
/// </summary>
[<Sealed>]
type Ctx internal (seed: uint64, sabotage: bool) =

    /// <summary>This test's isolated sub-seed (<c>Prng.subSeed runSeed testId</c>), unchanged by sabotage mode.</summary>
    member _.Seed : uint64 = seed

    /// <summary>True when running under <c>--sabotage always-pass</c>.</summary>
    member _.IsSabotage : bool = sabotage

    /// <summary>Evaluates <see cref="Verdict.deepEqual"/>, or returns <see cref="Verdict.Pass"/> under sabotage mode.</summary>
    member _.DeepEqual(actual: TfvValue, expected: TfvValue) : Verdict =
        if sabotage || L0Seams.forceDeepEqualPass then
            Verdict.Pass
        else
            Verdict.deepEqual actual expected

    /// <summary>Evaluates <see cref="Verdict.errorIs"/>, or returns <see cref="Verdict.Pass"/> under sabotage mode.</summary>
    member _.ErrorIs(raised: string option, expectedId: string) : Verdict =
        if sabotage || L0Seams.forceErrorIsPass then
            Verdict.Pass
        else
            Verdict.errorIs raised expectedId

/// <summary>The recorded outcome of a single L0 test execution.</summary>
type Outcome =
    { Id: string
      Verdict: Verdict }

    /// <summary>True when the runner reported <c>ok</c> for this test.</summary>
    member this.Passed : bool = Verdict.isPass this.Verdict

/// <summary>Aggregate counts and protocol status of a <see cref="Suite"/> run.</summary>
type RunSummary =
    { Passed: int
      Failed: int
      Bailed: bool }

    /// <summary>0 when every test passed without bail-out; otherwise 1.</summary>
    member this.ExitCode : int = if this.Bailed || this.Failed > 0 then 1 else 0

/// <summary>Combined summary and execution-ordered outcomes of a suite run.</summary>
type RunResult =
    { Summary: RunSummary
      Outcomes: Outcome list }

// ---------------------------------------------------------------------------
// Suite / Harness & TAP v14 runner
// ---------------------------------------------------------------------------

type internal TestEntry =
    | RunBody of (Ctx -> Verdict)
    | SkipEntry of reason: string
    | TodoEntry of reason: string * body: (Ctx -> Verdict) option

/// <summary>Declarative F# test specification item for building an L0 <see cref="Suite"/>.</summary>
type TestItem =
    | Case of id: string * body: (Ctx -> Verdict)
    | Group of prefix: string * items: TestItem list
    | BeforeEach of hook: (unit -> unit)
    | AfterEach of hook: (unit -> unit)
    | Skip of id: string * reason: string
    | Todo of id: string * reason: string * body: (Ctx -> Verdict) option

/// <summary>
/// A collection of uniquely named Level 0 tests executed under TF01's deterministic run
/// protocol and TAP v14 reporter (<c># tf-lane: fsharp</c>).
/// </summary>
[<Sealed>]
type Suite() =
    let entries = ResizeArray<string * TestEntry>()
    let seenIds = HashSet<string>(StringComparer.Ordinal)
    let problems = ResizeArray<string>()

    static let isValidId (id: string) : bool =
        if String.IsNullOrEmpty(id) then
            false
        else
            let mutable ok = true
            let mutable i = 0
            while ok && i < id.Length do
                let c = id.[i]
                ok <-
                    (c >= 'a' && c <= 'z')
                    || (c >= 'A' && c <= 'Z')
                    || (c >= '0' && c <= '9')
                    || c = '.'
                    || c = '_'
                    || c = '/'
                    || c = '-'
                i <- i + 1
            ok

    let registerEntry (id: string) (entry: TestEntry) =
        if isNull id || not (isValidId id) then
            let quoted = CsSuite.YamlQuote(if isNull id then "" else id)
            problems.Add("invalid test id " + quoted)
        elif not (seenIds.Add(id)) then
            problems.Add("duplicate test id " + CsSuite.YamlQuote(id))
        else
            entries.Add(id, entry)

    static let sanitizeDirective (reason: string) : string =
        let text = if isNull reason then "" else reason
        let sb = StringBuilder(text.Length)
        for ch in text do
            if Char.IsControl(ch) || ch = '\u2028' || ch = '\u2029' then
                sb.Append(' ') |> ignore
            else
                sb.Append(ch) |> ignore
        sb.ToString().Trim()

    /// <summary>The lane identifier emitted in <c># tf-lane:</c> (<c>"fsharp"</c>).</summary>
    static member Lane : string = "fsharp"

    /// <summary>True iff <paramref name="id"/> is non-empty and matches <c>[A-Za-z0-9._/-]+</c>.</summary>
    static member IsValidTestId(id: string) : bool = isValidId id

    /// <summary>Formats <paramref name="text"/> as a YAML double-quoted scalar escaping control and line-breaking code points.</summary>
    static member YamlQuote(text: string) : string = CsSuite.YamlQuote(text)

    /// <summary>Number of validly registered tests in this suite.</summary>
    member _.Count : int = entries.Count

    /// <summary>Registers a test whose ID must match <c>[A-Za-z0-9._/-]+</c> and be unique within the suite.</summary>
    member _.Add(id: string, body: Ctx -> Verdict) : unit =
        registerEntry id (RunBody body)

    /// <summary>Registers a <see cref="Func{Ctx, Verdict}"/> test body.</summary>
    member this.AddFunc(id: string, body: Func<Ctx, Verdict>) : unit =
        if isNull body then
            raise (ArgumentNullException(nameof body))
        this.Add(id, fun ctx -> body.Invoke(ctx))

    /// <summary>Registers a skipped test emitting <c>ok &lt;n&gt; - &lt;id&gt; # SKIP &lt;reason&gt;</c>.</summary>
    member _.AddSkip(id: string, reason: string) : unit =
        registerEntry id (SkipEntry reason)

    /// <summary>Registers a TODO test emitting <c># TODO &lt;reason&gt;</c> without failing the suite.</summary>
    member _.AddTodo(id: string, reason: string, ?body: Ctx -> Verdict) : unit =
        registerEntry id (TodoEntry(reason, body))

    member internal _.AddProblem(problem: string) : unit =
        problems.Add(problem)

    /// <summary>Runs the suite with <paramref name="options"/>, writing TAP v14 to <paramref name="output"/>.</summary>
    member this.Run(options: RunOptions, output: TextWriter, ?errorOutput: TextWriter) : RunSummary =
        this.RunRecorded(options, output, ?errorOutput = errorOutput).Summary

    /// <summary>Runs the suite with <paramref name="options"/>, returning both the summary and ordered outcomes.</summary>
    member _.RunRecorded(options: RunOptions, output: TextWriter, ?errorOutput: TextWriter) : RunResult =
        if isNull output then
            raise (ArgumentNullException(nameof output))

        output.Write("TAP version 14\n")
        output.Write(sprintf "# tf-lane: %s\n" Suite.Lane)
        output.Write(sprintf "# tf-seed: %s\n" (options.Seed.ToString(CultureInfo.InvariantCulture)))

        if problems.Count > 0 then
            output.Write("Bail out! " + String.Join("; ", problems) + "\n")
            output.Flush()
            { Summary = { Passed = 0; Failed = 0; Bailed = true }; Outcomes = [] }
        else
            let table = Dictionary<string, TestEntry>(entries.Count, StringComparer.Ordinal)
            let ids = ResizeArray<string>(entries.Count)
            for id, entry in entries do
                table.[id] <- entry
                ids.Add(id)

            let order = Prng.shuffleOrder options.Seed ids

            // Flush the plan line before any test runs so a mid-run exit leaves an
            // observable count mismatch for supervisors (TF01 sections 6 and 8.3).
            output.Write(sprintf "1..%s\n" (order.Length.ToString(CultureInfo.InvariantCulture)))
            output.Flush()

            let mutable passed = 0
            let mutable failed = 0
            let mutable bailed = false
            let outcomes = ResizeArray<Outcome>(order.Length)
            let mutable idx = 0

            let execBody (id: string) (ctx: Ctx) (body: Ctx -> Verdict) : Verdict =
                try
                    let v = body ctx
                    if isNull (box v) then
                        Verdict.Fail(FailureId.panic, "the test returned a null verdict")
                    else
                        v
                with ex when Safe.recoverable ex ->
                    // Never copy escaping exception messages into TAP (VER00 §7.3 / TF01 §5.2).
                    match errorOutput with
                    | Some err -> err.Write(sprintf "test %s panicked (%s)\n" id (ex.GetType().FullName))
                    | None -> ()
                    Verdict.Fail(FailureId.panic, "the test panicked")

            while idx < order.Length && not bailed do
                let number = idx + 1
                let id = order.[idx]
                let numStr = number.ToString(CultureInfo.InvariantCulture)
                let ctx = Ctx(Prng.subSeed options.Seed id, options.Sabotage)

                match table.[id] with
                | SkipEntry reason ->
                    passed <- passed + 1
                    outcomes.Add({ Id = id; Verdict = Verdict.Pass })
                    let directive = sanitizeDirective reason
                    if String.IsNullOrEmpty(directive) then
                        output.Write(sprintf "ok %s - %s # SKIP\n" numStr id)
                    else
                        output.Write(sprintf "ok %s - %s # SKIP %s\n" numStr id directive)
                | TodoEntry(reason, bodyOpt) ->
                    let directive = sanitizeDirective reason
                    let suffix = if String.IsNullOrEmpty(directive) then "# TODO" else "# TODO " + directive
                    match bodyOpt with
                    | None ->
                        passed <- passed + 1
                        outcomes.Add({ Id = id; Verdict = Verdict.Pass })
                        output.Write(sprintf "not ok %s - %s %s\n" numStr id suffix)
                    | Some body ->
                        let v = execBody id ctx body
                        match v with
                        | Verdict.Pass ->
                            passed <- passed + 1
                            outcomes.Add({ Id = id; Verdict = Verdict.Pass })
                            output.Write(sprintf "ok %s - %s %s\n" numStr id suffix)
                        | Verdict.Fail(fid, _) ->
                            if not (FailureId.isRegistered fid) then
                                output.Write("Bail out! invalid failure id\n")
                                output.Flush()
                                bailed <- true
                            else
                                passed <- passed + 1
                                outcomes.Add({ Id = id; Verdict = v })
                                output.Write(sprintf "not ok %s - %s %s\n" numStr id suffix)
                | RunBody body ->
                    let verdict = execBody id ctx body
                    match verdict with
                    | Verdict.Pass ->
                        passed <- passed + 1
                        outcomes.Add({ Id = id; Verdict = verdict })
                        output.Write(sprintf "ok %s - %s\n" numStr id)
                    | Verdict.Fail(fid, msg) ->
                        // Closed 15-ID vocabulary check at the TAP serialization boundary (TF01 §5.3).
                        if not (FailureId.isRegistered fid) then
                            output.Write("Bail out! invalid failure id\n")
                            output.Flush()
                            bailed <- true
                        else
                            failed <- failed + 1
                            outcomes.Add({ Id = id; Verdict = verdict })
                            output.Write(sprintf "not ok %s - %s\n" numStr id)
                            output.Write("  ---\n")
                            output.Write(sprintf "  failure_id: %s\n" (CsSuite.YamlQuote(fid)))
                            output.Write(sprintf "  message: %s\n" (CsSuite.YamlQuote(if isNull msg then "" else msg)))
                            output.Write("  ...\n")

                idx <- idx + 1

            if not bailed then
                output.Flush()

            { Summary = { Passed = passed; Failed = failed; Bailed = bailed }
              Outcomes = List.ofSeq outcomes }

/// <summary>Alias matching TF01's Harness terminology.</summary>
type Harness = Suite

/// <summary>
/// Process-level runner for L0 <see cref="Suite"/>s under TF01 §5.3 exit codes:
/// <c>0</c> on all-pass, <c>1</c> on failure/bail-out/I/O error, <c>2</c> on invalid CLI flags.
/// </summary>
[<RequireQualifiedAccess>]
module L0Runner =

    /// <summary>Exit code returned when CLI arguments are invalid (<c>2</c>).</summary>
    [<Literal>]
    let usageExit = RunOptions.usageExit

    let private isStandardOutputUsable () : bool =
        try
            let s = Console.OpenStandardOutput()
            s <> Stream.Null && s.CanWrite
        with
        | :? IOException
        | :? ObjectDisposedException ->
            false

    /// <summary>
    /// Parses <paramref name="args"/>, checks standard output usability, runs <paramref name="suite"/>,
    /// and returns <c>0</c>, <c>1</c>, or <c>2</c>.
    /// </summary>
    let runMainWith
            (suite: Suite)
            (args: string[])
            (stdout: TextWriter option)
            (stderr: TextWriter option)
            (stdoutUsableCheck: (unit -> bool) option)
            : int =
        let errWriter = defaultArg stderr Console.Error
        let argSeq : string seq = if isNull args then Seq.empty else upcast args

        match RunOptions.tryParseArgs argSeq with
        | Error err ->
            errWriter.Write(sprintf "test-bootstrap: %s\n" err)
            errWriter.Write("usage: <test binary> [--seed <u64>] [--sabotage always-pass]\n")
            usageExit
        | Ok options ->
            let usable =
                match stdout with
                | Some _ -> true
                | None ->
                    match stdoutUsableCheck with
                    | Some check -> check ()
                    | None -> isStandardOutputUsable ()

            if not usable then
                errWriter.Write("test-bootstrap: standard output is not writable; refusing to run\n")
                1
            else
                let outWriter = defaultArg stdout Console.Out
                try
                    let res = suite.RunRecorded(options, outWriter, errWriter)
                    outWriter.Flush()
                    res.Summary.ExitCode
                with
                | :? IOException
                | :? ObjectDisposedException ->
                    1

    /// <summary>Parses <paramref name="args"/> and runs <paramref name="suite"/> against <see cref="Console.Out"/> and <see cref="Console.Error"/>.</summary>
    let runMain (suite: Suite) (args: string[]) : int =
        runMainWith suite args None None None

// ---------------------------------------------------------------------------
// Idiomatic F# Suite DSL
// ---------------------------------------------------------------------------

/// <summary>Idiomatic F# test registration DSL (<c>suite</c>, <c>test</c>, <c>unitTest</c>, <c>group</c>, hooks, <c>skip</c>, <c>todo</c>, <c>runMain</c>).</summary>
[<AutoOpen>]
module SuiteDsl =

    /// <summary>Defines a Level 0 test returning a <see cref="Verdict"/>.</summary>
    let test (id: string) (body: Ctx -> Verdict) : TestItem =
        TestItem.Case(id, body)

    /// <summary>
    /// Defines a Level 1 test whose body asserts via <c>expect</c>: returning normally passes,
    /// throwing <c>AssertionFailedException</c> maps to its closed <c>FailureId</c>, and any other
    /// recoverable exception becomes <c>panic</c>.
    /// </summary>
    let unitTest (id: string) (body: unit -> unit) : TestItem =
        TestItem.Case(
            id,
            fun _ctx ->
                try
                    body ()
                    Verdict.Pass
                with :? CsAssertionFailedException as ex ->
                    Verdict.Fail(ex.FailureId, ex.Message))

    /// <summary>Groups nested <see cref="TestItem"/>s under a <c>prefix/</c> path segment and scopes hooks.</summary>
    let group (prefix: string) (items: TestItem list) : TestItem =
        TestItem.Group(prefix, items)

    /// <summary>Registers a setup hook executed before each test in the current group/suite (outer-to-inner).</summary>
    let beforeEach (hook: unit -> unit) : TestItem =
        TestItem.BeforeEach hook

    /// <summary>Registers a teardown hook executed after each test in the current group/suite (inner-to-outer).</summary>
    let afterEach (hook: unit -> unit) : TestItem =
        TestItem.AfterEach hook

    /// <summary>Registers a skipped test (<c># SKIP</c>).</summary>
    let skip (id: string) (reason: string) : TestItem =
        TestItem.Skip(id, reason)

    /// <summary>Registers a placeholder TODO test (<c># TODO</c>).</summary>
    let todo (id: string) (reason: string) : TestItem =
        TestItem.Todo(id, reason, None)

    /// <summary>Registers a TODO test with a check body (<c># TODO</c>).</summary>
    let todoCheck (id: string) (reason: string) (body: Ctx -> Verdict) : TestItem =
        TestItem.Todo(id, reason, Some body)

    /// <summary>Builds a <see cref="Suite"/> from a list of declarative <see cref="TestItem"/> entries.</summary>
    let suite (items: TestItem list) : Suite =
        let s = Suite()

        let wrapHooks (befores: (unit -> unit) list) (afters: (unit -> unit) list) (body: Ctx -> Verdict) : Ctx -> Verdict =
            if List.isEmpty befores && List.isEmpty afters then
                body
            else
                fun ctx ->
                    try
                        for b in befores do
                            b ()
                        body ctx
                    finally
                        for a in afters do
                            a ()

        let joinPrefix (prefix: string) (name: string) : string =
            if String.IsNullOrEmpty(prefix) then name
            elif isNull name then ""
            else prefix + "/" + name

        let rec flatten (prefix: string) (outerBefores: (unit -> unit) list) (outerAfters: (unit -> unit) list) (xs: TestItem list) =
            let localBefores =
                xs |> List.choose (function TestItem.BeforeEach h -> Some h | _ -> None)
            let localAfters =
                xs |> List.choose (function TestItem.AfterEach h -> Some h | _ -> None) |> List.rev
            let befores = outerBefores @ localBefores
            let afters = localAfters @ outerAfters

            for item in xs do
                match item with
                | TestItem.BeforeEach _
                | TestItem.AfterEach _ -> ()
                | TestItem.Case(id, body) ->
                    s.Add(joinPrefix prefix id, wrapHooks befores afters body)
                | TestItem.Skip(id, reason) ->
                    s.AddSkip(joinPrefix prefix id, reason)
                | TestItem.Todo(id, reason, bodyOpt) ->
                    let wrapped = bodyOpt |> Option.map (wrapHooks befores afters)
                    s.AddTodo(joinPrefix prefix id, reason, ?body = wrapped)
                | TestItem.Group(subPrefix, subItems) ->
                    if isNull subPrefix || not (Suite.IsValidTestId(subPrefix)) then
                        let quoted = Suite.YamlQuote(if isNull subPrefix then "" else subPrefix)
                        s.AddProblem("invalid group prefix " + quoted)
                    else
                        flatten (joinPrefix prefix subPrefix) befores afters subItems

        flatten "" [] [] items
        s

    /// <summary>Pipe-friendly entry point: <c>suite [...] |&gt; runMain argv</c>.</summary>
    let runMain (args: string[]) (s: Suite) : int =
        L0Runner.runMain s args
