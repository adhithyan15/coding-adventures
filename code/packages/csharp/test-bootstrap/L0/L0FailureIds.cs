using System.Collections.Frozen;

namespace CodingAdventures.TestBootstrap.L0;

/// <summary>
/// The closed 15-ID failure vocabulary across TF01 (L0), VER05 (PBT), and VER06 (Fuzz)
/// (TF01 section 5.3).
/// </summary>
/// <remarks>
/// <para>
/// Only these 15 exact ASCII strings may appear in TAP v14 <c>failure_id:</c> blocks.
/// The runner checks membership at the TAP serialization boundary so no callback can smuggle
/// an unregistered ID, uppercase variant, trailing space, or forged TAP lines.
/// </para>
/// </remarks>
public static class L0FailureIds
{
    /// <summary><c>not-deep-equal</c> — values differ under TF01 §3.1 deep equality.</summary>
    public const string NotDeepEqual = "not-deep-equal";

    /// <summary><c>no-error</c> — expected an error ID, none was raised.</summary>
    public const string NoError = "no-error";

    /// <summary><c>wrong-error</c> — raised error ID differs from expected.</summary>
    public const string WrongError = "wrong-error";

    /// <summary><c>panic</c> — an unrecoverable-by-test exception escaped the test body.</summary>
    public const string Panic = "panic";

    /// <summary><c>corpus-mismatch</c> — self-corpus evaluation disagreed with expected answer.</summary>
    public const string CorpusMismatch = "corpus-mismatch";

    /// <summary><c>corpus-malformed</c> — self-corpus record lacked fields required by its op.</summary>
    public const string CorpusMalformed = "corpus-malformed";

    /// <summary><c>property-counterexample</c> — VER05 falsified property with witness.</summary>
    public const string PropertyCounterexample = "property-counterexample";

    /// <summary><c>property-exhausted</c> — VER05 generator/budget exhausted.</summary>
    public const string PropertyExhausted = "property-exhausted";

    /// <summary><c>property-timeout</c> — VER05 property timeout.</summary>
    public const string PropertyTimeout = "property-timeout";

    /// <summary><c>property-panic</c> — VER05 property threw an exception.</summary>
    public const string PropertyPanic = "property-panic";

    /// <summary><c>fuzz-crash</c> — VER06 target crashed.</summary>
    public const string FuzzCrash = "fuzz-crash";

    /// <summary><c>fuzz-timeout</c> — VER06 target exceeded step budget.</summary>
    public const string FuzzTimeout = "fuzz-timeout";

    /// <summary><c>fuzz-oom</c> — VER06 target exceeded memory budget or raised OOM.</summary>
    public const string FuzzOom = "fuzz-oom";

    /// <summary><c>fuzz-leak</c> — VER06 memory leak detected.</summary>
    public const string FuzzLeak = "fuzz-leak";

    /// <summary><c>fuzz-panic</c> — VER06 target/engine panic.</summary>
    public const string FuzzPanic = "fuzz-panic";

    private static readonly string[] Ordered =
    {
        NotDeepEqual,
        NoError,
        WrongError,
        Panic,
        CorpusMismatch,
        CorpusMalformed,
        PropertyCounterexample,
        PropertyExhausted,
        PropertyTimeout,
        PropertyPanic,
        FuzzCrash,
        FuzzTimeout,
        FuzzOom,
        FuzzLeak,
        FuzzPanic,
    };

    private static readonly FrozenSet<string> Lookup = Ordered.ToFrozenSet(StringComparer.Ordinal);

    /// <summary>The closed 15-ID failure vocabulary in canonical registration order.</summary>
    public static IReadOnlyList<string> RegisteredFailureIds { get; } = Array.AsReadOnly(Ordered);

    /// <summary>
    /// Returns <c>true</c> iff <paramref name="candidate"/> is an exact ordinal match for one
    /// of the 15 registered TF01/VER05/VER06 failure IDs. Never throws.
    /// </summary>
    public static bool IsRegisteredFailureId(string? candidate) =>
        candidate != null && Lookup.Contains(candidate);
}
