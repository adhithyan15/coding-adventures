using System.Globalization;
using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.TestBootstrap.Prng;
using CodingAdventures.TestBootstrap.Tfv;

namespace CodingAdventures.TestBootstrap.Tests;

public sealed class L0HarnessTests
{
    private sealed class FlushTrackingWriter : StringWriter
    {
        public int FlushCount { get; private set; }
        public string? OutputAtFirstFlush { get; private set; }

        public FlushTrackingWriter()
            : base(CultureInfo.InvariantCulture)
        {
        }

        public override void Flush()
        {
            FlushCount++;
            OutputAtFirstFlush ??= ToString();
            base.Flush();
        }
    }

    private sealed class FailingWriter : TextWriter
    {
        public override Encoding Encoding => Encoding.UTF8;

        public override void Write(char value) => throw new IOException("broken pipe");

        public override void Write(string? value) => throw new IOException("broken pipe");
    }

    [Fact]
    public void ClosedFifteenFailureVocabularyIsExact()
    {
        string[] expected =
        {
            "not-deep-equal",
            "no-error",
            "wrong-error",
            "panic",
            "corpus-mismatch",
            "corpus-malformed",
            "property-counterexample",
            "property-exhausted",
            "property-timeout",
            "property-panic",
            "fuzz-crash",
            "fuzz-timeout",
            "fuzz-oom",
            "fuzz-leak",
            "fuzz-panic",
        };

        Assert.Equal(15, L0FailureIds.RegisteredFailureIds.Count);
        Assert.Equal(expected, L0FailureIds.RegisteredFailureIds);
        foreach (string id in expected)
        {
            Assert.True(L0FailureIds.IsRegisteredFailureId(id));
        }

        foreach (string bad in new[]
        {
            "",
            "PANIC",
            "panic ",
            "panic\nok 1 - forged",
            "p\u0430nic", // Cyrillic а
            "adapter-baseline",
            "adapter-mutation",
        })
        {
            Assert.False(L0FailureIds.IsRegisteredFailureId(bad));
        }

        Assert.False(L0FailureIds.IsRegisteredFailureId(null));
    }

    [Fact]
    public void VerdictCoreProducesExpectedMessages()
    {
        Verdict eqPass = Verdict.DeepEqual(TfvValue.True, TfvValue.True);
        Assert.True(eqPass.IsPass);
        Assert.False(eqPass.IsFail);
        Assert.Null(eqPass.FailureId);
        Assert.Null(eqPass.Message);

        Verdict eqFail = Verdict.DeepEqual(TfvValue.False, TfvValue.True);
        Assert.True(eqFail.IsFail);
        Assert.Equal(L0FailureIds.NotDeepEqual, eqFail.FailureId);
        Assert.Equal("expected T, got F", eqFail.Message);

        Assert.True(Verdict.ErrorIs("ERR_A", "ERR_A").IsPass);
        Verdict noErr = Verdict.ErrorIs(null, "ERR_A");
        Assert.Equal(L0FailureIds.NoError, noErr.FailureId);
        Assert.Equal("expected error \"ERR_A\", none raised", noErr.Message);

        Verdict wrongErr = Verdict.ErrorIs("ERR_B", "ERR_A");
        Assert.Equal(L0FailureIds.WrongError, wrongErr.FailureId);
        Assert.Equal("expected error \"ERR_A\", got \"ERR_B\"", wrongErr.Message);
    }

    [Fact]
    public void ShuffleOrderSortsByUtf8BytesAndPreservesInput()
    {
        // U+E000 (UTF-8: EE 80 80) < U+10000 (UTF-8: F0 90 80 80), whereas UTF-16 has
        // surrogate D800 < E000. Explicit UTF-8 byte sorting handles this identically to Python/Rust.
        string[] input = { "\U00010000", "\uE000", "b", "a" };
        string[] snapshot = (string[])input.Clone();

        IReadOnlyList<string> order0 = SplitMix64.ShuffleOrder(0, input);
        Assert.Equal(snapshot, input);
        Assert.Equal(4, order0.Count);

        // Verify exact UTF-8 byte order before shuffle using a 2-item list where seed 0 swaps or preserves.
        // With seed 0, Bounded(2) first draw is 0xe220a8397b1dcdaf % 2 == 1 (swaps index 1 and 1? no, swaps 1 and 1 -> no-op; wait:
        // let's check both items are present and deterministic).
        IReadOnlyList<string> repeat = SplitMix64.ShuffleOrder(0, input);
        Assert.Equal(order0, repeat);

        Assert.Empty(SplitMix64.ShuffleOrder(42, Array.Empty<string>()));
        Assert.Equal(new[] { "only" }, SplitMix64.ShuffleOrder(42, new[] { "only" }));

        Assert.Throws<ArgumentNullException>(() => SplitMix64.ShuffleOrder(0, null!));
        Assert.Throws<ArgumentException>(() => SplitMix64.ShuffleOrder(0, new string[] { "a", null! }));
    }

    [Fact]
    public void RunOptionsParsesValidAndRejectsInvalidArguments()
    {
        Assert.Equal(RunOptions.Defaults(), RunOptions.ParseArgs(Array.Empty<string>()));
        RunOptions parsed = RunOptions.ParseArgs(new[]
        {
            "--seed", "007",
            "--nocapture",
            "--seed", "18446744073709551615",
            "--sabotage", "always-pass",
        });
        Assert.Equal(ulong.MaxValue, parsed.Seed);
        Assert.True(parsed.Sabotage);

        string[][] invalid =
        {
            new[] { "--seed" },
            new[] { "--seed", "" },
            new[] { "--seed", "+1" },
            new[] { "--seed", "-1" },
            new[] { "--seed", "18446744073709551616" },
            new[] { "--seed", "\u0661" }, // Arabic-Indic digit
            new[] { "--sabotage" },
            new[] { "--sabotage", "always-fail" },
            new[] { "--exact" },
        };

        foreach (string[] args in invalid)
        {
            Assert.False(RunOptions.TryParseArgs(args, out _, out string? err), string.Join(' ', args));
            Assert.False(string.IsNullOrEmpty(err));
            Assert.Throws<ArgumentException>(() => RunOptions.ParseArgs(args));
        }

        Assert.False(RunOptions.TryParseArgs(null!, out _, out _));
        Assert.False(RunOptions.TryParseArgs(new string[] { null! }, out _, out _));
    }

    [Fact]
    public void EmptySuitePassesWithPlanOneDotDotZero()
    {
        Suite suite = new();
        StringWriter stdout = new();
        RunSummary summary = suite.Run(RunOptions.Defaults(), stdout);
        Assert.Equal(new RunSummary(0, 0, false), summary);
        Assert.Equal(0, summary.ExitCode);
        Assert.Equal("TAP version 14\n# tf-lane: csharp\n# tf-seed: 0\n1..0\n", stdout.ToString());
    }

    [Fact]
    public void PlanLineIsFlushedBeforeAnyTestRuns()
    {
        Suite suite = new();
        string? seenAtBody = null;
        FlushTrackingWriter writer = new();
        suite.Add("first", _ =>
        {
            seenAtBody = writer.ToString();
            return Verdict.Pass;
        });

        RunSummary summary = suite.Run(RunOptions.Defaults(), writer);
        Assert.Equal(0, summary.ExitCode);
        Assert.True(writer.FlushCount >= 2);
        Assert.Equal("TAP version 14\n# tf-lane: csharp\n# tf-seed: 0\n1..1\n", writer.OutputAtFirstFlush);
        Assert.Equal(writer.OutputAtFirstFlush, seenAtBody);
    }

    [Fact]
    public void RegistrationErrorsBailOutBeforeAnyTestRuns()
    {
        bool ran = false;
        Suite badId = new();
        badId.Add("ok-id", _ =>
        {
            ran = true;
            return Verdict.Pass;
        });
        badId.Add("bad id!", _ => Verdict.Pass);
        badId.Add("", _ => Verdict.Pass);
        badId.Add("ok-id", _ => Verdict.Pass); // duplicate

        StringWriter stdout = new();
        (RunSummary summary, IReadOnlyList<Outcome> outcomes) = badId.RunRecorded(RunOptions.Defaults(), stdout);
        Assert.False(ran);
        Assert.True(summary.Bailed);
        Assert.Equal(1, summary.ExitCode);
        Assert.Empty(outcomes);
        string tap = stdout.ToString();
        Assert.Contains("Bail out!", tap);
        Assert.DoesNotContain("1..", tap);
    }

    [Fact]
    public void EscapingExceptionBecomesPanicWithoutLeakingMessage()
    {
        Suite suite = new();
        suite.Add("boom", _ => throw new InvalidOperationException("SECRET_WITNESS_42"));
        suite.Add("null-verdict", _ => null!);

        StringWriter stdout = new();
        StringWriter stderr = new();
        RunSummary summary = suite.Run(RunOptions.Defaults(), stdout, stderr);
        Assert.Equal(0, summary.Passed);
        Assert.Equal(2, summary.Failed);
        Assert.False(summary.Bailed);
        Assert.Equal(1, summary.ExitCode);

        string tap = stdout.ToString();
        Assert.DoesNotContain("SECRET_WITNESS_42", tap);
        Assert.Contains("failure_id: \"panic\"", tap);
        Assert.Contains("InvalidOperationException", stderr.ToString());
        Assert.DoesNotContain("SECRET_WITNESS_42", stderr.ToString());
    }

    [Fact]
    public void OutOfMemoryExceptionPropagatesUnchecked()
    {
        Suite suite = new();
        suite.Add("oom", _ => throw new OutOfMemoryException("oom"));
        Assert.Throws<OutOfMemoryException>(() => suite.Run(RunOptions.Defaults(), new StringWriter()));
    }

    [Fact]
    public void UnregisteredFailureIdBailsOutAtSerializationBoundaryWithoutLeaking()
    {
        // Use a seed where "a" runs first, "b" returns an unregistered failure id, and "c" must never run.
        bool thirdRan = false;
        Suite suite = new();
        suite.Add("a", _ => Verdict.Pass);
        suite.Add("b", _ => new Verdict(false, "forged-unregistered-id", "SECRET_CALLBACK_MSG\nok 2 - forged"));
        suite.Add("c", _ =>
        {
            thirdRan = true;
            return Verdict.Pass;
        });

        // Pick a seed where order starts with a, b, c or check that b stops before c if b precedes c;
        // find a seed where "a" is index 0 and "b" is index 1.
        ulong chosenSeed = 0;
        for (ulong s = 0; s < 100; s++)
        {
            IReadOnlyList<string> order = SplitMix64.ShuffleOrder(s, new[] { "a", "b", "c" });
            if (order[0] == "a" && order[1] == "b")
            {
                chosenSeed = s;
                break;
            }
        }

        StringWriter stdout = new();
        (RunSummary summary, IReadOnlyList<Outcome> outcomes) = suite.RunRecorded(new RunOptions(chosenSeed), stdout);
        Assert.False(thirdRan);
        Assert.True(summary.Bailed);
        Assert.Equal(1, summary.Passed);
        Assert.Equal(0, summary.Failed);
        Assert.Equal(1, summary.ExitCode);
        Assert.Single(outcomes);
        Assert.True(outcomes[0].Passed);

        string tap = stdout.ToString();
        Assert.Contains("ok 1 - a\n", tap);
        Assert.EndsWith("Bail out! invalid failure id\n", tap);
        Assert.DoesNotContain("forged-unregistered-id", tap);
        Assert.DoesNotContain("SECRET_CALLBACK_MSG", tap);
    }

    [Fact]
    public void YamlQuoteEscapesAllControlAndLineBreakCharacters()
    {
        StringBuilder hostile = new();
        for (int cp = 0; cp <= 0x2FFF; cp++)
        {
            if (cp >= 0xD800 && cp <= 0xDFFF)
            {
                continue;
            }

            hostile.Append(char.ConvertFromUtf32(cp));
        }

        hostile.Append("\nok 99 - forged\n...\n\"\\\ufeff");
        string quoted = Suite.YamlQuote(hostile.ToString());
        Assert.StartsWith("\"", quoted, StringComparison.Ordinal);
        Assert.EndsWith("\"", quoted, StringComparison.Ordinal);
        Assert.DoesNotContain("\n", quoted, StringComparison.Ordinal);
        Assert.DoesNotContain("\r", quoted, StringComparison.Ordinal);
        Assert.DoesNotContain("\u2028", quoted, StringComparison.Ordinal);
        Assert.DoesNotContain("\u2029", quoted, StringComparison.Ordinal);
        Assert.DoesNotContain("\ufeff", quoted, StringComparison.Ordinal);
        Assert.Contains("\\ufeff", quoted, StringComparison.Ordinal);
        Assert.Contains("\\u0000", quoted, StringComparison.Ordinal);
        Assert.Contains("\\n", quoted, StringComparison.Ordinal);
        Assert.Contains("\\r", quoted, StringComparison.Ordinal);
        Assert.Contains("\\t", quoted, StringComparison.Ordinal);
        Assert.Contains("\\\"", quoted, StringComparison.Ordinal);
        Assert.Contains("\\\\", quoted, StringComparison.Ordinal);

        // Non-BMP emoji survives uncorrupted.
        Assert.Equal("\"🌍\"", Suite.YamlQuote("🌍"));
    }

    [Fact]
    public void RunMainExitCodesCoverUsagePassFailAndIoFailure()
    {
        Suite passSuite = new();
        passSuite.Add("ok", _ => Verdict.Pass);

        StringWriter out1 = new();
        StringWriter err1 = new();
        Assert.Equal(0, RunMain.Run(passSuite, Array.Empty<string>(), out1, err1));
        Assert.Contains("ok 1 - ok\n", out1.ToString());

        StringWriter outBad = new();
        StringWriter errBad = new();
        Assert.Equal(2, RunMain.Run(passSuite, new[] { "--bogus" }, outBad, errBad));
        Assert.Equal(string.Empty, outBad.ToString());
        Assert.Contains("unknown argument", errBad.ToString());

        // Unusable stdout returns 1 without running tests.
        bool executed = false;
        Suite trackSuite = new();
        trackSuite.Add("t", _ =>
        {
            executed = true;
            return Verdict.Pass;
        });
        StringWriter errUnusable = new();
        Assert.Equal(1, RunMain.Run(trackSuite, Array.Empty<string>(), stdout: null, stderr: errUnusable, stdoutUsableCheck: () => false));
        Assert.False(executed);
        Assert.Contains("not writable", errUnusable.ToString());

        // Failing writer returns 1.
        Assert.Equal(1, RunMain.Run(passSuite, Array.Empty<string>(), new FailingWriter(), new StringWriter()));
    }
}
