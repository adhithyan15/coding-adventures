using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.TestBootstrap.Tfv;

namespace CodingAdventures.TestBootstrap.Tests;

public sealed class L0SelfCorpusTests
{
    private static string SelfCorpusPath()
    {
        DirectoryInfo? dir = new(AppContext.BaseDirectory);
        while (dir != null)
        {
            string candidate = Path.Combine(dir.FullName, "code", "specs", "fixtures", "test-bootstrap-v1", "cases.tfv");
            if (File.Exists(candidate))
            {
                return candidate;
            }

            dir = dir.Parent;
        }

        throw new InvalidOperationException("could not find code/specs/fixtures/test-bootstrap-v1/cases.tfv");
    }

    private static string LoadSelfCorpusText() => File.ReadAllText(SelfCorpusPath());

    [Fact]
    public void SelfCorpusReplaysAllEightyFiveCasesAndPasses()
    {
        string text = LoadSelfCorpusText();
        IReadOnlyList<TfvRecord> records = TfvCodec.ParseFile(text);
        Assert.Equal(SelfCorpus.ExpectedCaseCount, records.Count);
        Assert.Equal(85, records.Count);

        HashSet<string> ops = records.Select(r => r.Field("op")!.AsText()!).ToHashSet(StringComparer.Ordinal);
        Assert.Equal(8, ops.Count);

        Suite suite = SelfCorpus.BuildSuite(text);
        StringWriter stdout = new();
        (RunSummary summary, IReadOnlyList<Outcome> outcomes) = suite.RunRecorded(RunOptions.Defaults(), stdout);

        Assert.False(summary.Bailed);
        Assert.Equal(85, summary.Passed);
        Assert.Equal(0, summary.Failed);
        Assert.Equal(0, summary.ExitCode);
        Assert.Equal(85, outcomes.Count);
        Assert.Contains("1..85\n", stdout.ToString());
    }

    [Fact]
    public void SabotageModeFailsExactlyExpectedFailDeepEqualAndErrorIsCases()
    {
        string text = LoadSelfCorpusText();
        IReadOnlyList<TfvRecord> records = TfvCodec.ParseFile(text);
        HashSet<string> expectedFailIds = records
            .Where(r =>
            {
                string op = r.Field("op")!.AsText()!;
                return (op == "deep_equal" || op == "error_is")
                    && r.Field("verdict")!.AsText() == "fail";
            })
            .Select(r => r.Id)
            .ToHashSet(StringComparer.Ordinal);

        Assert.NotEmpty(expectedFailIds);

        Suite suite = SelfCorpus.BuildSuite(text);
        StringWriter stdout = new();
        (RunSummary summary, IReadOnlyList<Outcome> outcomes) = suite.RunRecorded(
            new RunOptions(Seed: 7, Sabotage: true),
            stdout);

        Assert.False(summary.Bailed);
        Assert.Equal(1, summary.ExitCode);
        Assert.Equal(expectedFailIds.Count, summary.Failed);
        Assert.Equal(85 - expectedFailIds.Count, summary.Passed);

        HashSet<string> actualFailIds = outcomes
            .Where(o => !o.Passed)
            .Select(o =>
            {
                Assert.Equal(L0FailureIds.CorpusMismatch, o.Verdict.FailureId);
                return o.Id;
            })
            .ToHashSet(StringComparer.Ordinal);

        Assert.Equal(expectedFailIds, actualFailIds);
    }

    [Fact]
    public void MalformedAndMismatchedCorpusRecordsReportExactFailureIds()
    {
        Ctx ctx = new(seed: 0, sabotage: false);

        // Missing op / unknown op / missing or mis-typed fields -> corpus-malformed.
        TfvRecord[] malformed =
        {
            new("m1", Array.Empty<KeyValuePair<string, TfvValue>>()),
            new("m2", new[] { new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("unknown_op")) }),
            new("m3", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("error_is")),
                new KeyValuePair<string, TfvValue>("raised", TfvValue.FromInt64(1)),
                new KeyValuePair<string, TfvValue>("expected", TfvValue.FromText("E")),
                new KeyValuePair<string, TfvValue>("verdict", TfvValue.FromText("pass")),
            }),
            new("m4", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("failure_id_valid")),
                new KeyValuePair<string, TfvValue>("input", TfvValue.FromText("panic")),
                new KeyValuePair<string, TfvValue>("valid", TfvValue.FromInt64(1)),
            }),
            new("m5", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("fnv1a64")),
                new KeyValuePair<string, TfvValue>("input", TfvValue.FromText("not-bytes")),
                new KeyValuePair<string, TfvValue>("hash", TfvValue.FromUInt64(0)),
            }),
            new("m6", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("splitmix64")),
                new KeyValuePair<string, TfvValue>("seed", TfvValue.FromInt64(-1)),
                new KeyValuePair<string, TfvValue>("outputs", TfvValue.FromList(Array.Empty<TfvValue>())),
            }),
            new("m7", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("splitmix64")),
                new KeyValuePair<string, TfvValue>("seed", TfvValue.FromUInt64(0)),
                new KeyValuePair<string, TfvValue>("outputs", TfvValue.FromList(new[] { TfvValue.Null })),
            }),
            new("m8", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("shuffle")),
                new KeyValuePair<string, TfvValue>("seed", TfvValue.FromUInt64(0)),
                new KeyValuePair<string, TfvValue>("ids", TfvValue.FromList(new[] { TfvValue.FromInt64(1) })),
                new KeyValuePair<string, TfvValue>("order", TfvValue.FromList(Array.Empty<TfvValue>())),
            }),
            new("m9", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("deep_equal")),
                new KeyValuePair<string, TfvValue>("actual", TfvValue.Null),
                new KeyValuePair<string, TfvValue>("expected", TfvValue.Null),
                new KeyValuePair<string, TfvValue>("verdict", TfvValue.FromText("maybe")),
            }),
            new("m10", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("splitmix64")),
                new KeyValuePair<string, TfvValue>("seed", TfvValue.FromUInt64(0)),
                new KeyValuePair<string, TfvValue>("outputs", TfvValue.Null),
            }),
        };

        foreach (TfvRecord rec in malformed)
        {
            Verdict v = SelfCorpus.EvaluateRecord(ctx, rec);
            Assert.Equal(L0FailureIds.CorpusMalformed, v.FailureId);
        }

        // Validly shaped records with wrong expected outputs -> corpus-mismatch.
        TfvRecord[] mismatched =
        {
            new("x1", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("failure_id_valid")),
                new KeyValuePair<string, TfvValue>("input", TfvValue.FromText("panic")),
                new KeyValuePair<string, TfvValue>("valid", TfvValue.False),
            }),
            new("x2", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("splitmix64")),
                new KeyValuePair<string, TfvValue>("seed", TfvValue.FromUInt64(0)),
                new KeyValuePair<string, TfvValue>("outputs", TfvValue.FromList(new[] { TfvValue.FromUInt64(1) })),
            }),
            new("x3", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("fnv1a64")),
                new KeyValuePair<string, TfvValue>("input", TfvValue.FromBytes(Array.Empty<byte>())),
                new KeyValuePair<string, TfvValue>("hash", TfvValue.FromUInt64(0)),
            }),
            new("x4", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("shuffle")),
                new KeyValuePair<string, TfvValue>("seed", TfvValue.FromUInt64(0)),
                new KeyValuePair<string, TfvValue>("ids", TfvValue.FromList(new[] { TfvValue.FromText("a"), TfvValue.FromText("b") })),
                new KeyValuePair<string, TfvValue>("order", TfvValue.FromList(new[] { TfvValue.FromText("b") })),
            }),
            new("x5", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("sub_seed")),
                new KeyValuePair<string, TfvValue>("seed", TfvValue.FromUInt64(0)),
                new KeyValuePair<string, TfvValue>("test_id", TfvValue.FromText("a")),
                new KeyValuePair<string, TfvValue>("sub_seed", TfvValue.FromUInt64(0)),
            }),
            new("x6", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("tfv_reject")),
                new KeyValuePair<string, TfvValue>("text", TfvValue.FromText("tfv 1\n")),
            }),
        };

        foreach (TfvRecord rec in mismatched)
        {
            Verdict v = SelfCorpus.EvaluateRecord(ctx, rec);
            Assert.Equal(L0FailureIds.CorpusMismatch, v.FailureId);
        }
    }
}
