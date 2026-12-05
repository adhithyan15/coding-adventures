using CodingAdventures.TestBootstrap.Tfv;

namespace CodingAdventures.TestBootstrap.L0;

/// <summary>
/// Execution context handed to each L0 test body: carries the test's isolated sub-seed
/// and mediates access to the verdict core so sabotage mode can stand between them
/// (TF01 sections 5.2 and 6).
/// </summary>
public sealed class Ctx
{
    private readonly bool sabotage;

    internal Ctx(ulong seed, bool sabotage = false)
    {
        Seed = seed;
        this.sabotage = sabotage;
    }

    /// <summary>
    /// This test's isolated sub-seed: <c>SplitMix64.SubSeed(runSeed, testId)</c>.
    /// Unchanged by sabotage mode.
    /// </summary>
    public ulong Seed { get; }

    /// <summary>
    /// Evaluates <see cref="Verdict.DeepEqual"/>, or returns <see cref="Verdict.Pass"/> when
    /// running under <c>--sabotage always-pass</c>.
    /// </summary>
    public Verdict DeepEqual(TfvValue actual, TfvValue expected) =>
        sabotage ? Verdict.Pass : Verdict.DeepEqual(actual, expected);

    /// <summary>
    /// Evaluates <see cref="Verdict.ErrorIs"/>, or returns <see cref="Verdict.Pass"/> when
    /// running under <c>--sabotage always-pass</c>.
    /// </summary>
    public Verdict ErrorIs(string? raised, string expectedId) =>
        sabotage ? Verdict.Pass : Verdict.ErrorIs(raised, expectedId);
}
