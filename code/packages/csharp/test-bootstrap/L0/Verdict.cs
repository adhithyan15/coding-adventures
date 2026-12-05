using CodingAdventures.TestBootstrap.Tfv;

namespace CodingAdventures.TestBootstrap.L0;

/// <summary>
/// The outcome of a Level 0 check or test body (TF01 section 3).
/// </summary>
/// <remarks>
/// <para>
/// <see cref="DeepEqual"/> and <see cref="ErrorIs"/> are pure functions: they never throw,
/// never print, and never read configuration. The runner validates <see cref="FailureId"/>
/// against <see cref="L0FailureIds.IsRegisteredFailureId"/> at the TAP serialization boundary
/// rather than here, so direct construction with an unregistered ID is caught and turned
/// into a protocol bail-out (TF01 section 5.3).
/// </para>
/// </remarks>
public sealed record Verdict
{
    /// <summary>Creates a verdict directly. Prefer <see cref="Pass"/> and <see cref="Fail"/>.</summary>
    public Verdict(bool isPass, string? failureId, string? message)
    {
        IsPass = isPass;
        FailureId = isPass ? null : failureId;
        Message = isPass ? null : (message ?? string.Empty);
    }

    /// <summary>True when the check passed.</summary>
    public bool IsPass { get; }

    /// <summary>True when the check failed.</summary>
    public bool IsFail => !IsPass;

    /// <summary>Closed failure ID when <see cref="IsFail"/>, otherwise <c>null</c>.</summary>
    public string? FailureId { get; }

    /// <summary>Human-readable failure detail when <see cref="IsFail"/>, otherwise <c>null</c>.</summary>
    public string? Message { get; }

    /// <summary>The passing verdict singleton.</summary>
    public static Verdict Pass { get; } = new(true, null, null);

    /// <summary>Constructs a failing verdict with <paramref name="failureId"/> and <paramref name="message"/>.</summary>
    public static Verdict Fail(string failureId, string message) =>
        new(false, failureId, message);

    /// <summary>
    /// Pure TF01 §3.1 deep equality: returns <see cref="Pass"/> when <paramref name="actual"/>
    /// and <paramref name="expected"/> are deep-equal, else <c>Fail("not-deep-equal", ...)</c>.
    /// </summary>
    public static Verdict DeepEqual(TfvValue actual, TfvValue expected)
    {
        if (TfvCodec.ValuesEqual(actual, expected))
        {
            return Pass;
        }

        return Fail(
            L0FailureIds.NotDeepEqual,
            $"expected {TfvCodec.Encode(expected)}, got {TfvCodec.Encode(actual)}");
    }

    /// <summary>
    /// Pure TF01 §3.2 error check: returns <c>Fail("no-error")</c> when <paramref name="raised"/>
    /// is <c>null</c>, <see cref="Pass"/> when it equals <paramref name="expectedId"/> (ordinal),
    /// and <c>Fail("wrong-error")</c> otherwise.
    /// </summary>
    public static Verdict ErrorIs(string? raised, string expectedId)
    {
        ArgumentNullException.ThrowIfNull(expectedId);
        if (raised == null)
        {
            return Fail(L0FailureIds.NoError, $"expected error \"{expectedId}\", none raised");
        }

        if (string.Equals(raised, expectedId, StringComparison.Ordinal))
        {
            return Pass;
        }

        return Fail(L0FailureIds.WrongError, $"expected error \"{expectedId}\", got \"{raised}\"");
    }
}
