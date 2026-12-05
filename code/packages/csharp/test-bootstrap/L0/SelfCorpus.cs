using CodingAdventures.TestBootstrap.Prng;
using CodingAdventures.TestBootstrap.Tfv;

namespace CodingAdventures.TestBootstrap.L0;

/// <summary>
/// Pure, capability-free evaluator for the shared <c>test-bootstrap-v1</c> self-corpus
/// (<c>code/specs/fixtures/test-bootstrap-v1/cases.tfv</c>, TF01 section 4).
/// </summary>
/// <remarks>
/// <para>
/// Every record in <c>cases.tfv</c> becomes one test in a <see cref="Suite"/>. Missing or
/// mis-kinded fields return <c>corpus-malformed</c>; disagreements with expected answers
/// return <c>corpus-mismatch</c>. Both <c>deep_equal</c> and <c>error_is</c> route through
/// <see cref="Ctx"/> so <c>--sabotage always-pass</c> forces every expected-fail record to
/// report <c>not ok</c> in TAP output.
/// </para>
/// </remarks>
public static class SelfCorpus
{
    /// <summary>Number of records in the committed <c>test-bootstrap-v1</c> corpus.</summary>
    public const int ExpectedCaseCount = 85;

    /// <summary>
    /// Parses <paramref name="tfvText"/> and registers one L0 test per record in a new
    /// <see cref="Suite"/>. Throws <see cref="InvalidTfvException"/> if the document itself
    /// fails TFV parsing.
    /// </summary>
    public static Suite BuildSuite(string tfvText)
    {
        ArgumentNullException.ThrowIfNull(tfvText);
        IReadOnlyList<TfvRecord> records = TfvCodec.ParseFile(tfvText);
        Suite suite = new();
        foreach (TfvRecord record in records)
        {
            TfvRecord captured = record;
            suite.Add(captured.Id, ctx => EvaluateRecord(ctx, captured));
        }

        return suite;
    }

    /// <summary>Evaluates one parsed <see cref="TfvRecord"/> against the L0 harness.</summary>
    public static Verdict EvaluateRecord(Ctx ctx, TfvRecord record)
    {
        ArgumentNullException.ThrowIfNull(ctx);
        ArgumentNullException.ThrowIfNull(record);

        try
        {
            return EvaluateInner(ctx, record);
        }
        catch (CorpusMalformedException ex)
        {
            return Verdict.Fail(L0FailureIds.CorpusMalformed, ex.Message);
        }
    }

    private static Verdict EvaluateInner(Ctx ctx, TfvRecord record)
    {
        string op = RequireText(record, "op");
        switch (op)
        {
            case "deep_equal":
                {
                    Verdict got = ctx.DeepEqual(RequireField(record, "actual"), RequireField(record, "expected"));
                    return ExpectVerdict(record, got);
                }

            case "error_is":
                {
                    TfvValue raisedVal = RequireField(record, "raised");
                    string? raised = raisedVal.Kind switch
                    {
                        TfvKind.Null => null,
                        TfvKind.Text => raisedVal.AsText()!,
                        _ => throw new CorpusMalformedException("raised must be null or text"),
                    };
                    Verdict got = ctx.ErrorIs(raised, RequireText(record, "expected"));
                    return ExpectVerdict(record, got);
                }

            case "failure_id_valid":
                {
                    string candidate = RequireText(record, "input");
                    TfvValue validVal = RequireField(record, "valid");
                    bool? want = validVal.AsBool();
                    if (!want.HasValue)
                    {
                        throw new CorpusMalformedException("valid must be bool");
                    }

                    bool got = L0FailureIds.IsRegisteredFailureId(candidate);
                    return Agree(got == want.Value, $"failure-ID membership disagrees for {Suite.YamlQuote(candidate)}");
                }

            case "splitmix64":
                {
                    ulong seed = RequireUInt64(record, "seed");
                    IReadOnlyList<ulong> want = RequireUInt64List(record, "outputs");
                    SplitMix64 rng = new(seed);
                    List<ulong> got = new(want.Count);
                    for (int i = 0; i < want.Count; i++)
                    {
                        got.Add(rng.NextU64());
                    }

                    return Agree(got.SequenceEqual(want), $"splitmix64 outputs mismatch for seed {seed}");
                }

            case "fnv1a64":
                {
                    TfvValue inputVal = RequireField(record, "input");
                    byte[]? input = inputVal.AsBytes();
                    if (input == null)
                    {
                        throw new CorpusMalformedException("input must be bytes");
                    }

                    ulong want = RequireUInt64(record, "hash");
                    ulong got = SplitMix64.Fnv1a64(input);
                    return Agree(got == want, $"fnv1a64 hash {got} != {want}");
                }

            case "shuffle":
                {
                    ulong seed = RequireUInt64(record, "seed");
                    IReadOnlyList<string> ids = RequireTextList(record, "ids");
                    IReadOnlyList<string> want = RequireTextList(record, "order");
                    IReadOnlyList<string> got = SplitMix64.ShuffleOrder(seed, ids);
                    return Agree(got.SequenceEqual(want, StringComparer.Ordinal), "shuffle order mismatch");
                }

            case "sub_seed":
                {
                    ulong seed = RequireUInt64(record, "seed");
                    string testId = RequireText(record, "test_id");
                    ulong want = RequireUInt64(record, "sub_seed");
                    ulong got = SplitMix64.SubSeed(seed, testId);
                    return Agree(got == want, $"sub_seed {got} != {want}");
                }

            case "tfv_reject":
                {
                    string text = RequireText(record, "text");
                    try
                    {
                        TfvCodec.ParseFile(text);
                        return Verdict.Fail(L0FailureIds.CorpusMismatch, "the parser accepted a text it must reject");
                    }
                    catch (InvalidTfvException)
                    {
                        return Verdict.Pass;
                    }
                }

            default:
                throw new CorpusMalformedException($"unknown op {Suite.YamlQuote(op)}");
        }
    }

    private static Verdict ExpectVerdict(TfvRecord record, Verdict got)
    {
        string want = RequireText(record, "verdict");
        bool matches;
        if (want == "pass")
        {
            matches = got.IsPass;
        }
        else if (want == "fail")
        {
            string wantId = RequireText(record, "failure_id");
            matches = got.IsFail && string.Equals(got.FailureId, wantId, StringComparison.Ordinal);
        }
        else
        {
            throw new CorpusMalformedException($"verdict must be pass or fail, got {Suite.YamlQuote(want)}");
        }

        string said = got.IsPass ? "pass" : $"fail ({got.FailureId})";
        return Agree(matches, $"corpus expects {want}, the core said {said}");
    }

    private static Verdict Agree(bool ok, string detail) =>
        ok ? Verdict.Pass : Verdict.Fail(L0FailureIds.CorpusMismatch, "disagrees with the corpus: " + detail);

    private static TfvValue RequireField(TfvRecord record, string name) =>
        record.Field(name) ?? throw new CorpusMalformedException($"missing field \"{name}\"");

    private static string RequireText(TfvRecord record, string name) =>
        RequireField(record, name).AsText() ?? throw new CorpusMalformedException($"{name} must be text");

    private static ulong RequireUInt64(TfvRecord record, string name) =>
        RequireField(record, name).AsUInt64() ?? throw new CorpusMalformedException($"{name} must be a u64");

    private static IReadOnlyList<TfvValue> RequireList(TfvRecord record, string name) =>
        RequireField(record, name).AsList() ?? throw new CorpusMalformedException($"{name} must be a list");

    private static IReadOnlyList<ulong> RequireUInt64List(TfvRecord record, string name)
    {
        IReadOnlyList<TfvValue> items = RequireList(record, name);
        List<ulong> result = new(items.Count);
        foreach (TfvValue item in items)
        {
            ulong? v = item.AsUInt64();
            if (!v.HasValue)
            {
                throw new CorpusMalformedException($"{name} must contain u64 items");
            }

            result.Add(v.Value);
        }

        return result;
    }

    private static IReadOnlyList<string> RequireTextList(TfvRecord record, string name)
    {
        IReadOnlyList<TfvValue> items = RequireList(record, name);
        List<string> result = new(items.Count);
        foreach (TfvValue item in items)
        {
            string? s = item.AsText();
            if (s == null)
            {
                throw new CorpusMalformedException($"{name} must contain text items");
            }

            result.Add(s);
        }

        return result;
    }

    private sealed class CorpusMalformedException : Exception
    {
        internal CorpusMalformedException(string message)
            : base(message)
        {
        }
    }
}
