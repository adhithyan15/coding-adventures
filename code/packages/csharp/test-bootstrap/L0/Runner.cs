using System.Globalization;
using System.Text;
using CodingAdventures.TestBootstrap.Prng;
using CodingAdventures.TestBootstrap.Tfv;

namespace CodingAdventures.TestBootstrap.L0;

/// <summary>
/// Command-line options for an L0 test run (TF01 sections 5.2, 6, and 8.3).
/// </summary>
/// <param name="Seed">Run seed driving test shuffle order and per-test sub-seeds (default 0).</param>
/// <param name="Sabotage">When true, <see cref="Ctx.DeepEqual"/> and <see cref="Ctx.ErrorIs"/> always pass.</param>
public sealed record RunOptions(ulong Seed = 0, bool Sabotage = false)
{
    /// <summary>Exit code returned when command-line arguments are invalid (TF01 section 5.3).</summary>
    public const int UsageExit = 2;

    /// <summary>Default run options: seed 0, sabotage disabled.</summary>
    public static RunOptions Defaults() => new(0, false);

    /// <summary>
    /// Parses command-line arguments without throwing.
    /// </summary>
    /// <remarks>
    /// Accepts <c>--seed &lt;ascii u64&gt;</c> (repeated flags take the last value; leading zeros
    /// accepted; <c>+</c>/<c>-</c> rejected), <c>--sabotage always-pass</c>, and
    /// <c>--nocapture</c> (ignored). Any other token fails with <paramref name="error"/>.
    /// </remarks>
    public static bool TryParseArgs(IEnumerable<string> args, out RunOptions options, out string? error)
    {
        options = Defaults();
        error = null;
        if (args == null)
        {
            error = "arguments cannot be null";
            return false;
        }

        ulong seed = 0;
        bool sabotage = false;
        using IEnumerator<string> it = args.GetEnumerator();
        while (it.MoveNext())
        {
            string? arg = it.Current;
            if (arg == null)
            {
                error = "argument cannot be null";
                return false;
            }

            if (arg == "--seed")
            {
                if (!it.MoveNext() || it.Current == null)
                {
                    error = "--seed needs a value";
                    return false;
                }

                string value = it.Current;
                if (value.Length == 0 || !IsAsciiDigits(value))
                {
                    error = $"--seed needs a decimal u64, got {Suite.YamlQuote(value)}";
                    return false;
                }

                if (!ulong.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out seed))
                {
                    error = $"--seed {Suite.YamlQuote(value)} does not fit in a u64";
                    return false;
                }
            }
            else if (arg == "--sabotage")
            {
                if (!it.MoveNext() || it.Current != "always-pass")
                {
                    error = "--sabotage needs the mode always-pass";
                    return false;
                }

                sabotage = true;
            }
            else if (arg == "--nocapture")
            {
                // Ignored for cross-runner compatibility.
            }
            else
            {
                error = $"unknown argument {Suite.YamlQuote(arg)}";
                return false;
            }
        }

        options = new RunOptions(seed, sabotage);
        return true;
    }

    /// <summary>Parses command-line arguments or throws <see cref="ArgumentException"/>.</summary>
    public static RunOptions ParseArgs(IEnumerable<string> args)
    {
        if (!TryParseArgs(args, out RunOptions options, out string? error))
        {
            throw new ArgumentException(error ?? "invalid arguments", nameof(args));
        }

        return options;
    }

    private static bool IsAsciiDigits(string value)
    {
        foreach (char c in value)
        {
            if (c < '0' || c > '9')
            {
                return false;
            }
        }

        return true;
    }
}

/// <summary>The recorded result of a single L0 test execution.</summary>
public sealed record Outcome(string Id, Verdict Verdict)
{
    /// <summary>True when the runner reported <c>ok</c> for this test.</summary>
    public bool Passed => Verdict.IsPass;
}

/// <summary>Aggregate counts and protocol status of a <see cref="Suite"/> run.</summary>
public sealed record RunSummary(int Passed, int Failed, bool Bailed)
{
    /// <summary>0 when every test passed without bail-out; otherwise 1.</summary>
    public int ExitCode => (Bailed || Failed > 0) ? 1 : 0;
}

/// <summary>
/// A collection of uniquely named Level 0 tests executed under TF01's deterministic run
/// protocol and TAP v14 reporter (TF01 sections 5.2 and 5.3).
/// </summary>
/// <remarks>
/// <code>
///   registered ids ──sort UTF-8──► SplitMix64(runSeed) shuffle ──► "1..N" flushed
///                                                                       │
///   TAP v14 on stdout ◄── closed 15-ID gate ◄── try/catch (non-OOM) ◄── Ctx(subSeed)
/// </code>
/// </remarks>
public sealed class Suite
{
    /// <summary>The lane identifier emitted in <c># tf-lane:</c>.</summary>
    public const string Lane = "csharp";

    private readonly List<(string Id, Func<Ctx, Verdict> Body)> tests = new();
    private readonly HashSet<string> seenIds = new(StringComparer.Ordinal);
    private readonly List<string> problems = new();

    /// <summary>
    /// Registers a test whose ID must match <c>[A-Za-z0-9._/-]+</c> and be unique within the
    /// suite. Registration errors cause an immediate <c>Bail out!</c> before any test runs.
    /// </summary>
    public void Add(string id, Func<Ctx, Verdict> body)
    {
        ArgumentNullException.ThrowIfNull(body);
        if (id == null || !TfvCodec.IsValidId(id))
        {
            problems.Add("invalid test id " + YamlQuote(id ?? string.Empty));
            return;
        }

        if (!seenIds.Add(id))
        {
            problems.Add("duplicate test id " + YamlQuote(id));
            return;
        }

        tests.Add((id, body));
    }

    /// <summary>Runs the suite with <paramref name="options"/>, writing TAP v14 to <paramref name="output"/>.</summary>
    public RunSummary Run(RunOptions options, TextWriter output, TextWriter? errorOutput = null) =>
        RunRecorded(options, output, errorOutput).Summary;

    /// <summary>
    /// Runs the suite with <paramref name="options"/>, writing TAP v14 to <paramref name="output"/>
    /// and returning both the summary and the ordered per-test outcomes.
    /// </summary>
    public (RunSummary Summary, IReadOnlyList<Outcome> Outcomes) RunRecorded(
        RunOptions options,
        TextWriter output,
        TextWriter? errorOutput = null)
    {
        ArgumentNullException.ThrowIfNull(options);
        ArgumentNullException.ThrowIfNull(output);

        output.Write("TAP version 14\n");
        output.Write($"# tf-lane: {Lane}\n");
        output.Write($"# tf-seed: {options.Seed.ToString(CultureInfo.InvariantCulture)}\n");

        if (problems.Count > 0)
        {
            output.Write("Bail out! " + string.Join("; ", problems) + "\n");
            output.Flush();
            return (new RunSummary(0, 0, true), Array.Empty<Outcome>());
        }

        Dictionary<string, Func<Ctx, Verdict>> bodies = new(tests.Count, StringComparer.Ordinal);
        List<string> ids = new(tests.Count);
        foreach ((string id, Func<Ctx, Verdict> body) in tests)
        {
            bodies[id] = body;
            ids.Add(id);
        }

        IReadOnlyList<string> order = SplitMix64.ShuffleOrder(options.Seed, ids);

        // Emit and flush the plan line before any test runs so a mid-run crash or exit
        // leaves an observable count mismatch for supervisors (TF01 section 6 and 8.3).
        output.Write($"1..{order.Count.ToString(CultureInfo.InvariantCulture)}\n");
        output.Flush();

        int passed = 0;
        int failed = 0;
        List<Outcome> outcomes = new(order.Count);

        for (int i = 0; i < order.Count; i++)
        {
            int number = i + 1;
            string id = order[i];
            Func<Ctx, Verdict> body = bodies[id];
            Ctx ctx = new(SplitMix64.SubSeed(options.Seed, id), options.Sabotage);

            Verdict verdict;
            try
            {
                verdict = body(ctx) ?? Verdict.Fail(L0FailureIds.Panic, "the test returned a null verdict");
            }
            catch (Exception ex) when (Safe.Recoverable(ex))
            {
                // Never copy escaping exception messages into TAP (VER00 §7.3 / TF01 §5.2).
                errorOutput?.Write($"test {id} panicked ({ex.GetType().FullName})\n");
                verdict = Verdict.Fail(L0FailureIds.Panic, "the test panicked");
            }

            if (verdict.IsPass)
            {
                passed++;
                outcomes.Add(new Outcome(id, verdict));
                output.Write($"ok {number.ToString(CultureInfo.InvariantCulture)} - {id}\n");
            }
            else
            {
                // Closed 15-ID vocabulary check at the TAP serialization boundary (TF01 §5.3).
                if (!L0FailureIds.IsRegisteredFailureId(verdict.FailureId))
                {
                    output.Write("Bail out! invalid failure id\n");
                    output.Flush();
                    return (new RunSummary(passed, failed, true), outcomes);
                }

                failed++;
                outcomes.Add(new Outcome(id, verdict));
                output.Write($"not ok {number.ToString(CultureInfo.InvariantCulture)} - {id}\n");
                output.Write("  ---\n");
                output.Write($"  failure_id: {YamlQuote(verdict.FailureId!)}\n");
                output.Write($"  message: {YamlQuote(verdict.Message ?? string.Empty)}\n");
                output.Write("  ...\n");
            }
        }

        output.Flush();
        return (new RunSummary(passed, failed, false), outcomes);
    }

    /// <summary>
    /// Formats <paramref name="text"/> as a YAML double-quoted scalar, escaping quotes,
    /// backslashes, control characters, and Unicode line separators so no message can close
    /// a YAML block early or forge a TAP line.
    /// </summary>
    public static string YamlQuote(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        StringBuilder sb = new(text.Length + 2);
        sb.Append('"');
        foreach (Rune rune in text.EnumerateRunes())
        {
            int v = rune.Value;
            switch (v)
            {
                case '"':
                    sb.Append("\\\"");
                    break;
                case '\\':
                    sb.Append("\\\\");
                    break;
                case '\n':
                    sb.Append("\\n");
                    break;
                case '\r':
                    sb.Append("\\r");
                    break;
                case '\t':
                    sb.Append("\\t");
                    break;
                default:
                    if (Rune.IsControl(rune) || v == 0x2028 || v == 0x2029 || v == 0xFEFF)
                    {
                        sb.Append("\\u").Append(v.ToString("x4", CultureInfo.InvariantCulture));
                    }
                    else
                    {
                        sb.Append(rune.ToString());
                    }

                    break;
            }
        }

        sb.Append('"');
        return sb.ToString();
    }
}

/// <summary>
/// Process-level entry point for running an L0 <see cref="Suite"/> under TF01 §5.3 exit codes.
/// </summary>
public static class RunMain
{
    /// <summary>
    /// Parses <paramref name="args"/>, checks standard output usability, runs
    /// <paramref name="suite"/>, and returns <c>0</c> (pass), <c>1</c> (failure, bail-out, or
    /// I/O error), or <c>2</c> (usage error).
    /// </summary>
    public static int Run(
        Suite suite,
        string[] args,
        TextWriter? stdout = null,
        TextWriter? stderr = null,
        Func<bool>? stdoutUsableCheck = null)
    {
        ArgumentNullException.ThrowIfNull(suite);
        TextWriter errWriter = stderr ?? Console.Error;

        if (!RunOptions.TryParseArgs(args, out RunOptions options, out string? error))
        {
            errWriter.Write($"test-bootstrap: {error}\n");
            errWriter.Write("usage: <test binary> [--seed <u64>] [--sabotage always-pass]\n");
            return RunOptions.UsageExit;
        }

        if (stdout == null)
        {
            bool usable = stdoutUsableCheck != null
                ? stdoutUsableCheck()
                : IsStandardOutputUsable();
            if (!usable)
            {
                errWriter.Write("test-bootstrap: standard output is not writable; refusing to run\n");
                return 1;
            }
        }

        TextWriter outWriter = stdout ?? Console.Out;
        try
        {
            (RunSummary summary, _) = suite.RunRecorded(options, outWriter, errWriter);
            outWriter.Flush();
            return summary.ExitCode;
        }
        catch (Exception ex) when (ex is IOException || ex is ObjectDisposedException)
        {
            return 1;
        }
    }

    private static bool IsStandardOutputUsable()
    {
        try
        {
            Stream s = Console.OpenStandardOutput();
            return s != Stream.Null && s.CanWrite;
        }
        catch (Exception ex) when (ex is IOException || ex is ObjectDisposedException)
        {
            return false;
        }
    }
}
