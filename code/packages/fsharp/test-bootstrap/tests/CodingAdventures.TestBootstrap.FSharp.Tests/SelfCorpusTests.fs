/// Self-corpus replay (all 85 cases of test-bootstrap-v1/cases.tfv),
/// --sabotage always-pass set equality, malformed/mismatch diagnostics, and
/// F#-layer L0 sabotage seams (TF01m section 8).
module CodingAdventures.TestBootstrap.FSharp.Tests.SelfCorpusTests

open System
open System.IO
open System.Text
open CodingAdventures.TestBootstrap.FSharp.Tfv
open CodingAdventures.TestBootstrap.FSharp.L0
open CodingAdventures.TestBootstrap.FSharp.Tests.Support
open Xunit

let private loadCorpusText () : string =
    File.ReadAllText(tfvCorpusPath (), UTF8Encoding(false, true))

type Replay() =
    inherit SeamTest()

    [<Fact>]
    member _.``replays all 85 cases of test-bootstrap-v1 through the F# L0 surface`` () =
        let text = loadCorpusText ()
        let records = Tfv.parseFile text
        Assert.Equal(SelfCorpus.expectedCaseCount, records.Length)
        Assert.Equal(85, records.Length)

        let ops =
            records
            |> List.map (fun r -> r.Field("op").Value |> Tfv.asText |> Option.get)
            |> Set.ofList
        Assert.Equal(8, ops.Count)

        let s = SelfCorpus.buildSuite records
        use stdout = new StringWriter()
        let res = s.RunRecorded(RunOptions.defaults, stdout)

        Assert.False(res.Summary.Bailed)
        Assert.Equal(85, res.Summary.Passed)
        Assert.Equal(0, res.Summary.Failed)
        Assert.Equal(0, res.Summary.ExitCode)
        Assert.Equal(85, res.Outcomes.Length)
        let tap = stdout.ToString()
        Assert.Contains("# tf-lane: fsharp\n", tap)
        Assert.Contains("1..85\n", tap)

        Assert.Throws<ArgumentNullException>(fun () -> SelfCorpus.buildSuite null |> ignore) |> ignore

    [<Fact>]
    member _.``sabotage always-pass fails exactly the expected-fail deep_equal and error_is cases`` () =
        let text = loadCorpusText ()
        let records = Tfv.parseFile text
        let expectedFailIds =
            records
            |> List.filter (fun r ->
                let op = r.Field("op").Value |> Tfv.asText |> Option.get
                (op = "deep_equal" || op = "error_is")
                && (r.Field("verdict").Value |> Tfv.asText) = Some "fail")
            |> List.map (fun r -> r.Id)
            |> Set.ofList

        Assert.NotEmpty(expectedFailIds)

        let s = SelfCorpus.buildSuiteFromText text
        use stdout = new StringWriter()
        let res = s.RunRecorded({ Seed = 7UL; Sabotage = true }, stdout)

        Assert.False(res.Summary.Bailed)
        Assert.Equal(1, res.Summary.ExitCode)
        Assert.Equal(expectedFailIds.Count, res.Summary.Failed)
        Assert.Equal(85 - expectedFailIds.Count, res.Summary.Passed)

        let actualFailIds =
            res.Outcomes
            |> List.filter (fun o -> not o.Passed)
            |> List.map (fun o ->
                match o.Verdict with
                | Verdict.Fail(fid, _) -> Assert.Equal(FailureId.corpusMismatch, fid)
                | Verdict.Pass -> Assert.Fail("expected Fail verdict")
                o.Id)
            |> Set.ofList

        Assert.Equal<Set<string>>(expectedFailIds, actualFailIds)

    [<Fact>]
    member _.``malformed and mismatched corpus records report exact failure IDs`` () =
        let ctx = Ctx(0UL, false)
        let recOf id pairs =
            { Id = id
              Fields = pairs |> List.map (fun (k, v) -> { Name = k; Value = v }) }

        let malformed =
            [ recOf "m1" []
              recOf "m2" [ ("op", Tfv.ofText "unknown_op") ]
              recOf "m3" [ ("op", Tfv.ofText "error_is"); ("raised", Tfv.ofInt64 1L); ("expected", Tfv.ofText "E"); ("verdict", Tfv.ofText "pass") ]
              recOf "m4" [ ("op", Tfv.ofText "failure_id_valid"); ("input", Tfv.ofText "panic"); ("valid", Tfv.ofInt64 1L) ]
              recOf "m5" [ ("op", Tfv.ofText "fnv1a64"); ("input", Tfv.ofText "not-bytes"); ("hash", Tfv.ofUInt64 0UL) ]
              recOf "m6" [ ("op", Tfv.ofText "splitmix64"); ("seed", Tfv.ofInt64 -1L); ("outputs", Tfv.ofList []) ]
              recOf "m7" [ ("op", Tfv.ofText "splitmix64"); ("seed", Tfv.ofUInt64 0UL); ("outputs", Tfv.ofList [ Tfv.ofNull ]) ]
              recOf "m8" [ ("op", Tfv.ofText "shuffle"); ("seed", Tfv.ofUInt64 0UL); ("ids", Tfv.ofList [ Tfv.ofInt64 1L ]); ("order", Tfv.ofList []) ]
              recOf "m9" [ ("op", Tfv.ofText "deep_equal"); ("actual", Tfv.ofNull); ("expected", Tfv.ofNull); ("verdict", Tfv.ofText "maybe") ]
              recOf "m10" [ ("op", Tfv.ofText "splitmix64"); ("seed", Tfv.ofUInt64 0UL); ("outputs", Tfv.ofNull) ] ]

        for r in malformed do
            match SelfCorpus.evaluateRecord ctx r with
            | Verdict.Fail(fid, _) -> Assert.Equal(FailureId.corpusMalformed, fid)
            | Verdict.Pass -> Assert.Fail("expected corpus-malformed for " + r.Id)

        let mismatched =
            [ recOf "x1" [ ("op", Tfv.ofText "failure_id_valid"); ("input", Tfv.ofText "panic"); ("valid", Tfv.ofBool false) ]
              recOf "x2" [ ("op", Tfv.ofText "splitmix64"); ("seed", Tfv.ofUInt64 0UL); ("outputs", Tfv.ofList [ Tfv.ofUInt64 1UL ]) ]
              recOf "x3" [ ("op", Tfv.ofText "fnv1a64"); ("input", Tfv.ofBytes [||]); ("hash", Tfv.ofUInt64 0UL) ]
              recOf "x4" [ ("op", Tfv.ofText "shuffle"); ("seed", Tfv.ofUInt64 0UL); ("ids", Tfv.ofList [ Tfv.ofText "a"; Tfv.ofText "b" ]); ("order", Tfv.ofList [ Tfv.ofText "b" ]) ]
              recOf "x5" [ ("op", Tfv.ofText "sub_seed"); ("seed", Tfv.ofUInt64 0UL); ("test_id", Tfv.ofText "a"); ("sub_seed", Tfv.ofUInt64 0UL) ]
              recOf "x6" [ ("op", Tfv.ofText "tfv_reject"); ("text", Tfv.ofText "tfv 1\n") ] ]

        for r in mismatched do
            match SelfCorpus.evaluateRecord ctx r with
            | Verdict.Fail(fid, _) -> Assert.Equal(FailureId.corpusMismatch, fid)
            | Verdict.Pass -> Assert.Fail("expected corpus-mismatch for " + r.Id)

    [<Fact>]
    member _.``F# L0 sabotage seams make the corpus run fail`` () =
        let text = loadCorpusText ()

        let runWithSeam (apply: unit -> unit) =
            L0Seams.reset ()
            apply ()
            use sw = new StringWriter()
            let res = (SelfCorpus.buildSuiteFromText text).Run(RunOptions.defaults, sw)
            L0Seams.reset ()
            res

        Assert.True((runWithSeam (fun () -> L0Seams.seedOffset <- 1UL)).Failed > 0)
        Assert.True((runWithSeam (fun () -> L0Seams.forceDeepEqualPass <- true)).Failed > 0)
        Assert.True((runWithSeam (fun () -> L0Seams.forceErrorIsPass <- true)).Failed > 0)
        Assert.True((runWithSeam (fun () -> L0Seams.acceptAnyFailureId <- true)).Failed > 0)
