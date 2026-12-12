// ===========================================================================
// CodingAdventures.TestBootstrap.FSharp.SelfCorpus: TF01 self-corpus runner
// ===========================================================================
//
// Pure, capability-free evaluator for the shared `test-bootstrap-v1` corpus
// (`code/specs/fixtures/test-bootstrap-v1/cases.tfv`, 85 cases across 8 ops).
// Evaluates exclusively through the F# L0 and TFV surfaces (never calling
// C#'s `SelfCorpus`):
//
//   deep_equal / error_is   ──► ctx.DeepEqual / ctx.ErrorIs (sabotage-aware)
//   failure_id_valid        ──► FailureId.isRegistered
//   splitmix64 / fnv1a64    ──► Prng.SplitMix64 / Prng.fnv1a64
//   shuffle / sub_seed      ──► Prng.shuffleOrder / Prng.subSeed
//   tfv_reject              ──► Tfv.parseFile (must raise InvalidTfvException)

namespace CodingAdventures.TestBootstrap.FSharp.L0

open System
open CodingAdventures.TestBootstrap.FSharp.Tfv

/// <summary>
/// Pure, capability-free evaluator for the shared <c>test-bootstrap-v1</c> self-corpus
/// (TF01 section 4, TF01m section 8).
/// </summary>
[<RequireQualifiedAccess>]
module SelfCorpus =

    /// <summary>Number of records in the committed <c>test-bootstrap-v1</c> corpus.</summary>
    [<Literal>]
    let expectedCaseCount = 85

    exception private MalformedCorpusException of string

    let private requireField (record: TfvRecord) (name: string) : TfvValue =
        match record.Field(name) with
        | Some v -> v
        | None -> raise (MalformedCorpusException(sprintf "missing field \"%s\"" name))

    let private requireText (record: TfvRecord) (name: string) : string =
        match requireField record name |> Tfv.asText with
        | Some s -> s
        | None -> raise (MalformedCorpusException(sprintf "%s must be text" name))

    let private requireBool (record: TfvRecord) (name: string) : bool =
        match requireField record name |> Tfv.asBool with
        | Some b -> b
        | None -> raise (MalformedCorpusException(sprintf "%s must be bool" name))

    let private requireUInt64 (record: TfvRecord) (name: string) : uint64 =
        match requireField record name |> Tfv.asUInt64 with
        | Some u -> u
        | None -> raise (MalformedCorpusException(sprintf "%s must be a u64" name))

    let private requireBytes (record: TfvRecord) (name: string) : byte[] =
        match requireField record name |> Tfv.asBytes with
        | Some bs -> bs
        | None -> raise (MalformedCorpusException(sprintf "%s must be bytes" name))

    let private requireList (record: TfvRecord) (name: string) : TfvValue list =
        match requireField record name |> Tfv.asList with
        | Some xs -> xs
        | None -> raise (MalformedCorpusException(sprintf "%s must be a list" name))

    let private requireUInt64List (record: TfvRecord) (name: string) : uint64 list =
        requireList record name
        |> List.map (fun item ->
            match Tfv.asUInt64 item with
            | Some u -> u
            | None -> raise (MalformedCorpusException(sprintf "%s must contain u64 items" name)))

    let private requireTextList (record: TfvRecord) (name: string) : string list =
        requireList record name
        |> List.map (fun item ->
            match Tfv.asText item with
            | Some s -> s
            | None -> raise (MalformedCorpusException(sprintf "%s must contain text items" name)))

    let private agree (ok: bool) (detail: string) : Verdict =
        if ok then
            Verdict.Pass
        else
            Verdict.Fail(FailureId.corpusMismatch, "disagrees with the corpus: " + detail)

    let private expectVerdict (record: TfvRecord) (got: Verdict) : Verdict =
        let want = requireText record "verdict"
        let matches =
            match want with
            | "pass" -> Verdict.isPass got
            | "fail" ->
                let wantId = requireText record "failure_id"
                match got with
                | Verdict.Fail(fid, _) -> String.Equals(fid, wantId, StringComparison.Ordinal)
                | Verdict.Pass -> false
            | other ->
                raise (MalformedCorpusException(sprintf "verdict must be pass or fail, got %s" (Suite.YamlQuote(other))))
        let said =
            match got with
            | Verdict.Pass -> "pass"
            | Verdict.Fail(fid, _) -> sprintf "fail (%s)" fid
        agree matches (sprintf "corpus expects %s, the core said %s" want said)

    let private evaluateInner (ctx: Ctx) (record: TfvRecord) : Verdict =
        let op = requireText record "op"
        match op with
        | "deep_equal" ->
            let got = ctx.DeepEqual(requireField record "actual", requireField record "expected")
            expectVerdict record got
        | "error_is" ->
            let raised =
                match requireField record "raised" with
                | TfvValue.Null -> None
                | TfvValue.Text s -> Some s
                | _ -> raise (MalformedCorpusException "raised must be null or text")
            let got = ctx.ErrorIs(raised, requireText record "expected")
            expectVerdict record got
        | "failure_id_valid" ->
            let candidate = requireText record "input"
            let want = requireBool record "valid"
            let got = FailureId.isRegistered candidate
            agree (got = want) (sprintf "failure-ID membership disagrees for %s" (Suite.YamlQuote(candidate)))
        | "splitmix64" ->
            let seed = requireUInt64 record "seed"
            let want = requireUInt64List record "outputs"
            let rng = Prng.SplitMix64(seed)
            let got = [ for _ in want -> rng.NextU64() ]
            agree (got = want) (sprintf "splitmix64 outputs mismatch for seed %u" seed)
        | "fnv1a64" ->
            let input = requireBytes record "input"
            let want = requireUInt64 record "hash"
            let got = Prng.fnv1a64 input
            agree (got = want) (sprintf "fnv1a64 hash %u != %u" got want)
        | "shuffle" ->
            let seed = requireUInt64 record "seed"
            let ids = requireTextList record "ids"
            let want = requireTextList record "order"
            let got = Prng.shuffleOrder seed ids
            agree (got = want) "shuffle order mismatch"
        | "sub_seed" ->
            let seed = requireUInt64 record "seed"
            let testId = requireText record "test_id"
            let want = requireUInt64 record "sub_seed"
            let got = Prng.subSeed seed testId
            agree (got = want) (sprintf "sub_seed %u != %u" got want)
        | "tfv_reject" ->
            let text = requireText record "text"
            try
                Tfv.parseFile text |> ignore
                Verdict.Fail(FailureId.corpusMismatch, "the parser accepted a text it must reject")
            with :? InvalidTfvException ->
                Verdict.Pass
        | other ->
            raise (MalformedCorpusException(sprintf "unknown op %s" (Suite.YamlQuote(other))))

    /// <summary>Evaluates one parsed <see cref="TfvRecord"/> against the F# L0 harness.</summary>
    let evaluateRecord (ctx: Ctx) (record: TfvRecord) : Verdict =
        try
            evaluateInner ctx record
        with MalformedCorpusException msg ->
            Verdict.Fail(FailureId.corpusMalformed, msg)

    /// <summary>Builds an F# <see cref="Suite"/> (<c># tf-lane: fsharp</c>) with one test per record in <paramref name="records"/>.</summary>
    let buildSuite (records: TfvRecord seq) : Suite =
        if isNull records then
            raise (ArgumentNullException(nameof records))
        let suite = Suite()
        for record in records do
            let captured = record
            suite.Add(captured.Id, fun ctx -> evaluateRecord ctx captured)
        suite

    /// <summary>Parses <paramref name="tfvText"/> and registers one L0 test per record in a new <see cref="Suite"/>.</summary>
    let buildSuiteFromText (tfvText: string) : Suite =
        Tfv.parseFile tfvText |> buildSuite
