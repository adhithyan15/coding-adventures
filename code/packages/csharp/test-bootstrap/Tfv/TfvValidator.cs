namespace CodingAdventures.TestBootstrap.Tfv;

/// <summary>Every TFV rejection.</summary>
public sealed class InvalidTfvException : Exception
{
    /// <summary>Creates the exception; the message is prefixed with "invalid TFV: ".</summary>
    public InvalidTfvException(string message)
        : base("invalid TFV: " + message)
    {
    }

    internal string Detail => Message.Substring("invalid TFV: ".Length);
}

/// <summary>
/// Validates TFV v1 text, the line format that carries test corpora between languages
/// (TF01 section 2).
/// </summary>
/// <remarks>
/// Preserves the bounded-size (<see cref="MaxInput"/>) validation contract used by the
/// <c>pbt-v1</c> <c>corpus_reject</c> suite and delegates strict parsing to
/// <see cref="TfvCodec.ParseFile"/>.
/// </remarks>
public static class TfvValidator
{
    /// <summary>The exact first line of every TFV file.</summary>
    public const string Header = "tfv 1";

    /// <summary>Deepest container nesting accepted (outermost is 1).</summary>
    public const int MaxDepth = 64;

    /// <summary>Digits of an integer token (sign excluded).</summary>
    public const int MaxIntDigits = 1000;

    /// <summary>Chars of a document accepted by <see cref="Validate"/>.</summary>
    public const int MaxInput = 1 << 20;

    /// <summary>True when <paramref name="text"/> is a well-formed TFV v1 document. Never throws.</summary>
    public static bool IsValid(string text)
    {
        try
        {
            Validate(text);
            return true;
        }
        catch (InvalidTfvException)
        {
            return false;
        }
    }

    /// <summary>
    /// Returns normally when <paramref name="text"/> is a well-formed TFV v1 document within
    /// <see cref="MaxInput"/> characters and throws <see cref="InvalidTfvException"/> otherwise.
    /// Reserves no memory from a count in the input.
    /// </summary>
    public static void Validate(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        if (text.Length > MaxInput)
        {
            throw new InvalidTfvException("input of " + text.Length + " chars exceeds " + MaxInput);
        }

        TfvCodec.ParseFile(text);
    }
}
