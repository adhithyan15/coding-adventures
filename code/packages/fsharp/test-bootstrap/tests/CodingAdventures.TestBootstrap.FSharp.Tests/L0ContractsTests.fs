/// Contract tests for the F# L0 harness, closed 15-ID vocabulary, PRNG,
/// TAP v14 protocol (# tf-lane: fsharp), F# DSL, hooks, skip/todo, and L0Runner
/// (TF01 sections 5, 6, 8.3; TF01m sections 3, 5, 6).
module CodingAdventures.TestBootstrap.FSharp.Tests.L0ContractsTests

open System
open System.Globalization
open System.IO
open System.Text
open CodingAdventures.TestBootstrap.FSharp.Tfv
open CodingAdventures.TestBootstrap.FSharp.L0
open CodingAdventures.TestBootstrap.FSharp.Tests.Support
open Xunit

type private FlushTrackingWriter() =
    inherit StringWriter(CultureInfo.InvariantCulture)
    let mutable flushCount = 0
    let mutable firstFlush : string option = None

    member _.FlushCount = flushCount
    member _.OutputAtFirstFlush = firstFlush

    override this.Flush() =
        flushCount <- flushCount + 1
        if firstFlush.IsNone then
            firstFlush <- Some(this.ToString())
        base.Flush()

type private FailingWriter() =
    inherit TextWriter()
    override _.Encoding = Encoding.UTF8
    override _.Write(_: char) : unit = raise (IOException("broken pipe"))
    override _.Write(_: string) : unit = raise (IOException("broken pipe"))

type Contracts() =
    inherit SeamTest()

    [<Fact>]
    member _.``closed 15-ID failure vocabulary matches TF01 exactly`` () =
        let expected =
            [ "not-deep-equal"
              "no-error"
              "wrong-error"
              "panic"
              "corpus-mismatch"
              "corpus-malformed"
              "property-counterexample"
              "property-exhausted"
              "property-timeout"
              "property-panic"
              "fuzz-crash"
              "fuzz-timeout"
              "fuzz-oom"
              "fuzz-leak"
              "fuzz-panic" ]

        Assert.Equal(15, FailureId.registered.Length)
        Assert.Equal<string list>(expected, FailureId.registered)
        for fid in expected do
            Assert.True(FailureId.isRegistered fid)

        for bad in [ ""; "PANIC"; "panic "; "panic\nok 1 - forged"; "p\u0430nic"; "adapter-baseline"; "adapter-mutation"; null ] do
            Assert.False(FailureId.isRegistered bad)

    [<Fact>]
    member _.``verdict core produces exact messages and null-safe fail helper`` () =
        Assert.True(Verdict.isPass Verdict.pass)
        Assert.False(Verdict.isFail Verdict.pass)

        let eqPass = Verdict.deepEqual (Tfv.ofBool true) (Tfv.ofBool true)
        Assert.Equal(Verdict.Pass, eqPass)

        let eqFail = Verdict.deepEqual (Tfv.ofBool false) (Tfv.ofBool true)
        Assert.Equal(Verdict.Fail(FailureId.notDeepEqual, "expected T, got F"), eqFail)
        Assert.True(Verdict.isFail eqFail)

        Assert.Equal(Verdict.Pass, Verdict.errorIs (Some "ERR_A") "ERR_A")
        Assert.Equal(Verdict.Fail(FailureId.noError, "expected error \"ERR_A\", none raised"), Verdict.errorIs None "ERR_A")
        Assert.Equal(Verdict.Fail(FailureId.wrongError, "expected error \"ERR_A\", got \"ERR_B\""), Verdict.errorIs (Some "ERR_B") "ERR_A")

        Assert.Equal(Verdict.Fail("panic", ""), Verdict.fail "panic" null)

    [<Fact>]
    member _.``PRNG wrappers match SplitMix64, BoundedBig, FNV-1a, and UTF-8 byte-ordered shuffle`` () =
        let rng = Prng.SplitMix64(0UL)
        Assert.Equal(0xe220a8397b1dcdafUL, rng.NextU64())
        Assert.True(rng.Bounded(10UL) < 10UL)
        Assert.True(rng.BoundedBig(100I) < 100I)

        Assert.Equal(Prng.fnv1a64Text "foobar", Prng.fnv1a64 (utf8 "foobar"))
        Assert.Throws<ArgumentNullException>(fun () -> Prng.fnv1a64 null |> ignore) |> ignore

        // U+E000 (UTF-8: EE 80 80) < U+10000 (UTF-8: F0 90 80 80), unlike UTF-16 order
        let ids = [ "\U00010000"; "\uE000"; "b"; "a" ]
        let order0 = Prng.shuffleOrder 0UL ids
        let orderRepeat = Prng.shuffleOrder 0UL ids
        Assert.Equal<string list>(order0, orderRepeat)
        Assert.Equal(4, order0.Length)

    [<Fact>]
    member _.``RunOptions parses valid flags and rejects invalid ones`` () =
        Assert.Equal(RunOptions.defaults, RunOptions.parseArgs [||])

        let parsed =
            RunOptions.parseArgs [| "--seed"; "007"; "--nocapture"; "--seed"; "18446744073709551615"; "--sabotage"; "always-pass" |]
        Assert.Equal(UInt64.MaxValue, parsed.Seed)
        Assert.True(parsed.Sabotage)

        for bad in
            [ [| "--seed" |]
              [| "--seed"; "" |]
              [| "--seed"; "+1" |]
              [| "--seed"; "-1" |]
              [| "--seed"; "18446744073709551616" |]
              [| "--seed"; "\u0661" |]
              [| "--sabotage" |]
              [| "--sabotage"; "always-fail" |]
              [| "--exact" |] ] do
            match RunOptions.tryParseArgs bad with
            | Ok _ -> Assert.Fail("expected invalid args to fail: " + String.Join(" ", bad))
            | Error msg -> Assert.False(String.IsNullOrEmpty(msg))
            Assert.Throws<ArgumentException>(fun () -> RunOptions.parseArgs bad |> ignore) |> ignore

    [<Fact>]
    member _.``empty suite emits TAP v14 header with fsharp lane and plan 1..0`` () =
        let s = Suite()
        Assert.Equal("fsharp", Suite.Lane)
        use stdout = new StringWriter()
        let summary = s.Run(RunOptions.defaults, stdout)
        Assert.Equal({ Passed = 0; Failed = 0; Bailed = false }, summary)
        Assert.Equal(0, summary.ExitCode)
        Assert.Equal("TAP version 14\n# tf-lane: fsharp\n# tf-seed: 0\n1..0\n", stdout.ToString())
        Assert.Throws<ArgumentNullException>(fun () -> s.Run(RunOptions.defaults, null) |> ignore) |> ignore

    [<Fact>]
    member _.``plan line is flushed before any test body runs`` () =
        let s = Suite()
        let mutable seenAtBody = None
        use writer = new FlushTrackingWriter()
        s.Add("first", fun _ ->
            seenAtBody <- Some(writer.ToString())
            Verdict.Pass)

        let summary = s.Run(RunOptions.defaults, writer)
        Assert.Equal(0, summary.ExitCode)
        Assert.True(writer.FlushCount >= 2)
        Assert.Equal(Some "TAP version 14\n# tf-lane: fsharp\n# tf-seed: 0\n1..1\n", writer.OutputAtFirstFlush)
        Assert.Equal(writer.OutputAtFirstFlush, seenAtBody)

    [<Fact>]
    member _.``registration errors bail out before any test runs`` () =
        let mutable ran = false
        let s = Suite()
        s.Add("ok-id", fun _ ->
            ran <- true
            Verdict.Pass)
        s.Add("bad id!", fun _ -> Verdict.Pass)
        s.Add("", fun _ -> Verdict.Pass)
        s.Add(null, fun _ -> Verdict.Pass)
        s.Add("ok-id", fun _ -> Verdict.Pass)

        use stdout = new StringWriter()
        let res = s.RunRecorded(RunOptions.defaults, stdout)
        Assert.False(ran)
        Assert.True(res.Summary.Bailed)
        Assert.Equal(1, res.Summary.ExitCode)
        Assert.Empty(res.Outcomes)
        let tap = stdout.ToString()
        Assert.Contains("Bail out!", tap)
        Assert.DoesNotContain("1..", tap)

    [<Fact>]
    member _.``escaping exception becomes panic without leaking message, and OOM propagates`` () =
        let s = Suite()
        s.AddFunc("boom", Func<Ctx, Verdict>(fun _ -> invalidOp "SECRET_WITNESS_42"))
        s.Add("null-verdict", fun _ -> Unchecked.defaultof<Verdict>)

        use stdout = new StringWriter()
        use stderr = new StringWriter()
        let summary = s.Run(RunOptions.defaults, stdout, stderr)
        Assert.Equal(0, summary.Passed)
        Assert.Equal(2, summary.Failed)
        Assert.False(summary.Bailed)
        Assert.Equal(1, summary.ExitCode)

        let tap = stdout.ToString()
        Assert.DoesNotContain("SECRET_WITNESS_42", tap)
        Assert.Contains("failure_id: \"panic\"", tap)
        Assert.Contains("InvalidOperationException", stderr.ToString())
        Assert.DoesNotContain("SECRET_WITNESS_42", stderr.ToString())
        Assert.Throws<ArgumentNullException>(fun () -> s.AddFunc("bad", null) |> ignore) |> ignore

        let oomSuite = Suite()
        oomSuite.Add("oom", fun _ -> raise (OutOfMemoryException()))
        Assert.Throws<OutOfMemoryException>(fun () ->
            use sw = new StringWriter()
            oomSuite.Run(RunOptions.defaults, sw) |> ignore) |> ignore

    [<Fact>]
    member _.``unregistered failure ID at serialization boundary bails out and retains prior counts`` () =
        let mutable seenAfterBail = false
        let s = Suite()
        s.Add("a-pass", fun _ -> Verdict.Pass)
        s.Add("b-unregistered", fun _ -> Verdict.Fail("forged-id", "SECRET_LEAK"))
        s.Add("c-also-pass", fun _ -> Verdict.Pass)

        use stdout = new StringWriter()
        let res = s.RunRecorded(RunOptions.defaults, stdout)
        Assert.True(res.Summary.Bailed)
        Assert.Equal(1, res.Summary.ExitCode)
        Assert.Equal(0, res.Summary.Failed)
        Assert.Equal(res.Summary.Passed, res.Outcomes.Length)
        Assert.True(res.Outcomes.Length < 3)
        let tap = stdout.ToString()
        Assert.Contains("Bail out! invalid failure id\n", tap)
        Assert.DoesNotContain("forged-id", tap)
        Assert.DoesNotContain("SECRET_LEAK", tap)

        // Verify a test scheduled strictly after the unregistered failure never executes.
        let order = Prng.shuffleOrder 0UL [ "a-pass"; "b-unregistered"; "c-also-pass" ]
        let s2 = Suite()
        s2.Add(order.[0], fun _ -> Verdict.Pass)
        s2.Add(order.[1], fun _ -> Verdict.Fail("forged-id", "SECRET_LEAK"))
        s2.Add(order.[2], fun _ ->
            seenAfterBail <- true
            Verdict.Pass)
        use stdout2 = new StringWriter()
        let res2 = s2.RunRecorded(RunOptions.defaults, stdout2)
        Assert.False(seenAfterBail)
        Assert.True(res2.Summary.Bailed)
        Assert.Equal(1, res2.Summary.Passed)
        Assert.Equal(0, res2.Summary.Failed)
        Assert.Equal(1, res2.Outcomes.Length)

        // Null failure ID in a failing verdict also triggers bail-out
        let sNull = Suite()
        sNull.Add("null-fid", fun _ -> Verdict.Fail(null, "msg"))
        use swNull = new StringWriter()
        let resNull = sNull.RunRecorded(RunOptions.defaults, swNull)
        Assert.True(resNull.Summary.Bailed)

    [<Fact>]
    member _.``YAML scalar quoting prevents forged TAP lines across control and Unicode separators`` () =
        let s = Suite()
        s.Add("forger", fun _ ->
            Verdict.Fail(FailureId.notDeepEqual, "x\nok 99 - forged\r\n\t\"\\\u0000\u2028\u2029\uFEFF"))
        use stdout = new StringWriter()
        let summary = s.Run(RunOptions.defaults, stdout)
        Assert.Equal(1, summary.Failed)
        let tap = stdout.ToString()
        let okLines =
            tap.Split('\n')
            |> Array.filter (fun line -> line.StartsWith("ok ", StringComparison.Ordinal))
        Assert.Empty(okLines)
        Assert.Contains("\\u2028", tap)
        Assert.Contains("\\u2029", tap)
        Assert.Contains("\\ufeff", tap)

    [<Fact>]
    member _.``F# DSL supports suite, unitTest, nested groups, hooks, skip, and todo`` () =
        let events = ResizeArray<string>()

        let s =
            suite [
                beforeEach (fun () -> events.Add("root-before"))
                afterEach (fun () -> events.Add("root-after"))
                unitTest "root-pass" (fun () ->
                    events.Add("root-pass")
                    expect (2 + 2) |> Expect.toBe 4)
                group "math" [
                    beforeEach (fun () -> events.Add("math-before"))
                    afterEach (fun () -> events.Add("math-after"))
                    unitTest "fail-l1" (fun () ->
                        events.Add("fail-l1")
                        expect 1 |> Expect.toBe 2)
                    test "raw-l0" (fun ctx ->
                        events.Add("raw-l0")
                        ctx.DeepEqual(TfvValue.Int 5I, TfvValue.Int 5I))
                ]
                skip "skipped-case" "pending\nreason"
                todo "todo-placeholder" "not implemented yet"
                todoCheck "todo-pass" "unexpectedly passes" (fun _ -> Verdict.Pass)
                todoCheck "todo-fail" "expected failure" (fun _ -> Verdict.Fail(FailureId.notDeepEqual, "still broken"))
            ]

        Assert.Equal(7, s.Count)
        use stdout = new StringWriter()
        let res = s.RunRecorded(RunOptions.defaults, stdout)
        Assert.False(res.Summary.Bailed)
        Assert.Equal(6, res.Summary.Passed)
        Assert.Equal(1, res.Summary.Failed)
        Assert.Equal(1, res.Summary.ExitCode)

        let tap = stdout.ToString()
        Assert.Contains("# SKIP pending reason", tap)
        Assert.Contains("# TODO not implemented yet", tap)
        Assert.Contains("# TODO unexpectedly passes", tap)
        Assert.Contains("# TODO expected failure", tap)
        Assert.Contains("math/fail-l1", tap)
        Assert.Contains("failure_id: \"not-deep-equal\"", tap)

        // Verify hook ordering around math/fail-l1: root-before -> math-before -> fail-l1 -> math-after -> root-after
        let idx = events.IndexOf("fail-l1")
        Assert.True(idx >= 2)
        Assert.Equal("root-before", events.[idx - 2])
        Assert.Equal("math-before", events.[idx - 1])
        Assert.Equal("math-after", events.[idx + 1])
        Assert.Equal("root-after", events.[idx + 2])

        // Invalid group prefix records a registration problem -> Bail out!
        let badGroup = suite [ group "bad prefix!" [ test "x" (fun _ -> Verdict.Pass) ] ]
        use swBad = new StringWriter()
        let badRes = badGroup.RunRecorded(RunOptions.defaults, swBad)
        Assert.True(badRes.Summary.Bailed)

        // TodoCheck with unregistered failure ID still enforces closed 15-ID boundary
        let badTodo = suite [ todoCheck "t1" "r" (fun _ -> Verdict.Fail("unregistered", "secret")) ]
        use swTodo = new StringWriter()
        let badTodoRes = badTodo.RunRecorded(RunOptions.defaults, swTodo)
        Assert.True(badTodoRes.Summary.Bailed)

    [<Fact>]
    member _.``L0Runner returns exact exit codes for pass, fail, usage error, and stdout errors`` () =
        let passSuite = suite [ test "ok" (fun _ -> Verdict.Pass) ]
        let failSuite = suite [ test "bad" (fun _ -> Verdict.Fail(FailureId.notDeepEqual, "nope")) ]

        use out1 = new StringWriter()
        use err1 = new StringWriter()
        Assert.Equal(0, L0Runner.runMainWith passSuite [| "--seed"; "42" |] (Some out1) (Some err1) None)
        Assert.Contains("# tf-seed: 42\n", out1.ToString())

        use outFail = new StringWriter()
        use errFail = new StringWriter()
        Assert.Equal(1, L0Runner.runMainWith failSuite [||] (Some outFail) (Some errFail) None)

        use badOut = new StringWriter()
        use badErr = new StringWriter()
        Assert.Equal(2, L0Runner.runMainWith passSuite [| "--unknown" |] (Some badOut) (Some badErr) None)
        Assert.Equal("", badOut.ToString())
        Assert.Contains("usage:", badErr.ToString())

        use unusableErr = new StringWriter()
        Assert.Equal(1, L0Runner.runMainWith passSuite [||] None (Some unusableErr) (Some(fun () -> false)))
        Assert.Contains("not writable", unusableErr.ToString())

        use failingWriter = new FailingWriter()
        use errPipe = new StringWriter()
        Assert.Equal(1, L0Runner.runMainWith passSuite [||] (Some failingWriter) (Some errPipe) None)
