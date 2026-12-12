using System.Collections;
using System.Globalization;
using System.Numerics;
using CodingAdventures.TestBootstrap.Tfv;

namespace CodingAdventures.TestBootstrap.L0;

/// <summary>
/// Exception thrown by Level 1 <see cref="Assertions.Expect{T}(T)"/> matchers when an
/// expectation fails.
/// </summary>
public sealed class AssertionFailedException : Exception
{
    /// <summary>Creates an assertion failure exception.</summary>
    public AssertionFailedException(
        string message,
        object? actual = null,
        object? expected = null,
        string failureId = L0FailureIds.NotDeepEqual)
        : base(message)
    {
        FailureId = failureId;
        Actual = actual;
        Expected = expected;
    }

    /// <summary>Closed failure ID associated with the assertion failure.</summary>
    public string FailureId { get; }

    /// <summary>Observed value, if any.</summary>
    public object? Actual { get; }

    /// <summary>Expected value, if any.</summary>
    public object? Expected { get; }
}

/// <summary>
/// Level 1 assertion entry points built on TF01 deep equality (TF01h section 6).
/// </summary>
/// <remarks>
/// Use <c>using static CodingAdventures.TestBootstrap.L0.Assertions;</c> for direct
/// <c>Expect(value).ToEqual(expected)</c> syntax.
/// </remarks>
public static class Assertions
{
    /// <summary>Starts a fluent assertion chain on <paramref name="actual"/>.</summary>
    public static Expectation<T> Expect<T>(T actual) => new(actual, isNot: false);

    /// <summary>Starts a fluent assertion chain on an <see cref="Action"/> (e.g. for <c>ToThrow</c>).</summary>
    public static Expectation<Action> Expect(Action action) => new(action, isNot: false);

    /// <summary>Converts a CLR value into a <see cref="TfvValue"/> up to <see cref="TfvValidator.MaxDepth"/>.</summary>
    public static TfvValue ToTfvValue(object? value) => ToTfvValue(value, 0);

    private static TfvValue ToTfvValue(object? value, int depth)
    {
        switch (value)
        {
            case null:
                return TfvValue.Null;
            case TfvValue tfv:
                return tfv;
            case bool b:
                return TfvValue.FromBool(b);
            case sbyte i8:
                return TfvValue.FromInt64(i8);
            case byte u8:
                return TfvValue.FromUInt64(u8);
            case short i16:
                return TfvValue.FromInt64(i16);
            case ushort u16:
                return TfvValue.FromUInt64(u16);
            case int i32:
                return TfvValue.FromInt64(i32);
            case uint u32:
                return TfvValue.FromUInt64(u32);
            case long i64:
                return TfvValue.FromInt64(i64);
            case ulong u64:
                return TfvValue.FromUInt64(u64);
            case BigInteger big:
                return TfvValue.FromInt(big);
            case float f32:
                return TfvValue.FromDouble(f32);
            case double f64:
                return TfvValue.FromDouble(f64);
            case string s:
                return TfvValue.FromText(s);
            case byte[] bytes:
                return TfvValue.FromBytes(bytes);
            case ReadOnlyMemory<byte> mem:
                return TfvValue.FromBytes(mem.Span);
            case IDictionary dict:
                {
                    if (depth + 1 > TfvValidator.MaxDepth)
                    {
                        throw new ArgumentException($"nesting deeper than {TfvValidator.MaxDepth}");
                    }

                    List<KeyValuePair<TfvValue, TfvValue>> entries = new();
                    foreach (DictionaryEntry entry in dict)
                    {
                        entries.Add(new KeyValuePair<TfvValue, TfvValue>(
                            ToTfvValue(entry.Key, depth + 1),
                            ToTfvValue(entry.Value, depth + 1)));
                    }

                    return TfvValue.FromMap(entries);
                }

            case IEnumerable seq:
                {
                    if (depth + 1 > TfvValidator.MaxDepth)
                    {
                        throw new ArgumentException($"nesting deeper than {TfvValidator.MaxDepth}");
                    }

                    List<TfvValue> items = new();
                    foreach (object? item in seq)
                    {
                        items.Add(ToTfvValue(item, depth + 1));
                    }

                    return TfvValue.FromList(items);
                }

            default:
                throw new ArgumentException($"unsupported value type {value.GetType().FullName}", nameof(value));
        }
    }
}

/// <summary>
/// Fluent Level 1 matcher chain around a subject value of type <typeparamref name="T"/>.
/// </summary>
public sealed class Expectation<T>
{
    private readonly T actual;
    private readonly bool isNot;

    internal Expectation(T actual, bool isNot)
    {
        this.actual = actual;
        this.isNot = isNot;
    }

    /// <summary>Inverts the following matcher assertion.</summary>
    public Expectation<T> Not => new(actual, !isNot);

    private void Check(
        bool passed,
        string message,
        object? expected = null,
        string failureId = L0FailureIds.NotDeepEqual)
    {
        bool effective = isNot ? !passed : passed;
        if (!effective)
        {
            string finalMsg = isNot ? "not " + message : message;
            throw new AssertionFailedException(finalMsg, actual, expected, failureId);
        }
    }

    /// <summary>
    /// Exact identity: for <see cref="double"/> and <see cref="float"/> treats every NaN as
    /// equal to NaN and <c>-0.0</c> as distinct from <c>+0.0</c> (matching <c>Object.is</c>);
    /// otherwise uses <see cref="EqualityComparer{T}.Default"/>.
    /// </summary>
    public void ToBe(T expected)
    {
        bool pass = SameValue(actual, expected);
        Check(pass, $"expected {Safe.SafeString(actual)} to be {Safe.SafeString(expected)}", expected);
    }

    /// <summary>Deep equality using <see cref="TfvCodec.ValuesEqual"/>.</summary>
    public void ToEqual(object? expected)
    {
        TfvValue actualVal = Assertions.ToTfvValue(actual);
        TfvValue expectedVal = Assertions.ToTfvValue(expected);
        bool pass = TfvCodec.ValuesEqual(actualVal, expectedVal);
        Check(pass, $"expected {expectedVal.Encode()}, got {actualVal.Encode()}", expected);
    }

    /// <summary>Deep equality against an explicit <see cref="TfvValue"/>.</summary>
    public void ToDeepEqual(TfvValue expected)
    {
        ArgumentNullException.ThrowIfNull(expected);
        TfvValue actualVal = Assertions.ToTfvValue(actual);
        bool pass = TfvCodec.ValuesEqual(actualVal, expected);
        Check(pass, $"expected {expected.Encode()}, got {actualVal.Encode()}", expected);
    }

    /// <summary>Asserts that a boolean subject is <c>true</c>.</summary>
    public void ToBeTrue()
    {
        bool pass = actual is bool b && b;
        Check(pass, $"expected {Safe.SafeString(actual)} to be true", true);
    }

    /// <summary>Asserts that a boolean subject is <c>false</c>.</summary>
    public void ToBeFalse()
    {
        bool pass = actual is bool b && !b;
        Check(pass, $"expected {Safe.SafeString(actual)} to be false", false);
    }

    /// <summary>Asserts that the subject is <c>null</c>.</summary>
    public void ToBeNull()
    {
        bool pass = actual is null;
        Check(pass, $"expected {Safe.SafeString(actual)} to be null", null);
    }

    /// <summary>Asserts that the subject is not <c>null</c>.</summary>
    public void ToNotBeNull()
    {
        bool pass = actual is not null;
        Check(pass, "expected value to not be null");
    }

    /// <summary>Asserts that a floating-point subject is <c>NaN</c>.</summary>
    public void ToBeNaN()
    {
        bool pass = (actual is double d && double.IsNaN(d))
            || (actual is float f && float.IsNaN(f));
        Check(pass, $"expected {Safe.SafeString(actual)} to be NaN");
    }

    /// <summary>Asserts that the subject is an instance of <typeparamref name="TTarget"/>.</summary>
    public void ToBeInstanceOf<TTarget>()
    {
        bool pass = actual is TTarget;
        Check(pass, $"expected value to be instance of {typeof(TTarget).Name}");
    }

    /// <summary>Asserts <c>actual &gt; expected</c>.</summary>
    public void ToBeGreaterThan(T expected)
    {
        int cmp = CompareValues(actual, expected);
        Check(cmp > 0, $"expected {Safe.SafeString(actual)} > {Safe.SafeString(expected)}", expected);
    }

    /// <summary>Asserts <c>actual &gt;= expected</c>.</summary>
    public void ToBeGreaterThanOrEqual(T expected)
    {
        int cmp = CompareValues(actual, expected);
        Check(cmp >= 0, $"expected {Safe.SafeString(actual)} >= {Safe.SafeString(expected)}", expected);
    }

    /// <summary>Asserts <c>actual &lt; expected</c>.</summary>
    public void ToBeLessThan(T expected)
    {
        int cmp = CompareValues(actual, expected);
        Check(cmp < 0, $"expected {Safe.SafeString(actual)} < {Safe.SafeString(expected)}", expected);
    }

    /// <summary>Asserts <c>actual &lt;= expected</c>.</summary>
    public void ToBeLessThanOrEqual(T expected)
    {
        int cmp = CompareValues(actual, expected);
        Check(cmp <= 0, $"expected {Safe.SafeString(actual)} <= {Safe.SafeString(expected)}", expected);
    }

    /// <summary>Asserts a floating-point value is within <c>10^(-precision) / 2</c> of <paramref name="expected"/>.</summary>
    public void ToBeCloseTo(double expected, int precision = 2)
    {
        double value = actual switch
        {
            double d => d,
            float f => f,
            _ => throw new AssertionFailedException("ToBeCloseTo requires a float or double subject", actual, expected),
        };
        double tolerance = Math.Pow(10, -precision) / 2.0;
        bool pass = Math.Abs(value - expected) < tolerance;
        Check(
            pass,
            string.Create(CultureInfo.InvariantCulture, $"expected {value} to be close to {expected} within tolerance {tolerance}"),
            expected);
    }

    /// <summary>Asserts substring inclusion for strings, key inclusion for dictionaries, or element equality for sequences.</summary>
    public void ToContain(object? item)
    {
        bool pass = false;
        if (actual is string s && item is string sub)
        {
            pass = s.Contains(sub, StringComparison.Ordinal);
        }
        else if (actual is IDictionary dict)
        {
            TfvValue targetKey = Assertions.ToTfvValue(item);
            foreach (object key in dict.Keys)
            {
                if (TfvCodec.ValuesEqual(Assertions.ToTfvValue(key), targetKey))
                {
                    pass = true;
                    break;
                }
            }
        }
        else if (actual is IEnumerable seq && actual is not string)
        {
            TfvValue target = Assertions.ToTfvValue(item);
            foreach (object? elem in seq)
            {
                if (TfvCodec.ValuesEqual(Assertions.ToTfvValue(elem), target))
                {
                    pass = true;
                    break;
                }
            }
        }

        Check(pass, $"expected collection to contain {Safe.SafeString(item)}", item);
    }

    /// <summary>Asserts the length/count of a string, array, or collection.</summary>
    public void ToHaveLength(int expectedLength)
    {
        int? actualLength = actual switch
        {
            string s => s.Length,
            Array arr => arr.Length,
            ICollection col => col.Count,
            IEnumerable seq => CountEnumerable(seq),
            _ => null,
        };

        bool pass = actualLength.HasValue && actualLength.Value == expectedLength;
        Check(pass, $"expected length {expectedLength}, got {(actualLength.HasValue ? actualLength.Value.ToString(CultureInfo.InvariantCulture) : "null")}", expectedLength);
    }

    /// <summary>Asserts that invoking the delegate throws any recoverable exception.</summary>
    public void ToThrow()
    {
        Exception? caught = InvokeAndCapture();
        Check(
            caught != null,
            "expected delegate to throw an exception, but it returned normally",
            failureId: L0FailureIds.NoError);
    }

    /// <summary>Asserts that invoking the delegate throws an exception assignable to <typeparamref name="TException"/>.</summary>
    public void ToThrow<TException>()
        where TException : Exception
    {
        Exception? caught = InvokeAndCapture();
        if (caught == null)
        {
            Check(
                false,
                $"expected exception {typeof(TException).Name}, none thrown",
                typeof(TException),
                L0FailureIds.NoError);
            return;
        }

        bool pass = caught is TException;
        Check(
            pass,
            $"expected exception {typeof(TException).Name}, got {caught.GetType().Name}",
            typeof(TException),
            L0FailureIds.WrongError);
    }

    /// <summary>Asserts that invoking the delegate throws an exception whose message contains <paramref name="expectedSubstring"/>.</summary>
    public void ToThrow(string expectedSubstring)
    {
        ArgumentNullException.ThrowIfNull(expectedSubstring);
        Exception? caught = InvokeAndCapture();
        if (caught == null)
        {
            Check(
                false,
                $"expected exception containing {Suite.YamlQuote(expectedSubstring)}, none thrown",
                expectedSubstring,
                L0FailureIds.NoError);
            return;
        }

        bool pass = caught.Message.Contains(expectedSubstring, StringComparison.Ordinal);
        Check(
            pass,
            $"expected exception message containing {Suite.YamlQuote(expectedSubstring)}, got {Suite.YamlQuote(caught.Message)}",
            expectedSubstring,
            L0FailureIds.WrongError);
    }

    private Exception? InvokeAndCapture()
    {
        if (actual is not Action action)
        {
            throw new AssertionFailedException("ToThrow requires an Action subject", actual);
        }

        try
        {
            action();
            return null;
        }
        catch (Exception ex) when (Safe.Recoverable(ex))
        {
            return ex;
        }
    }

    private static int CountEnumerable(IEnumerable seq)
    {
        int count = 0;
        IEnumerator e = seq.GetEnumerator();
        using (e as IDisposable)
        {
            while (e.MoveNext())
            {
                count++;
            }
        }

        return count;
    }

    private static bool SameValue(T left, T right)
    {
        if (left is double dl && right is double dr)
        {
            if (double.IsNaN(dl) && double.IsNaN(dr))
            {
                return true;
            }

            return BitConverter.DoubleToInt64Bits(dl) == BitConverter.DoubleToInt64Bits(dr);
        }

        if (left is float fl && right is float fr)
        {
            if (float.IsNaN(fl) && float.IsNaN(fr))
            {
                return true;
            }

            return BitConverter.SingleToInt32Bits(fl) == BitConverter.SingleToInt32Bits(fr);
        }

        return EqualityComparer<T>.Default.Equals(left, right);
    }

    private static int CompareValues(T left, T right)
    {
        if (left is IComparable<T> typed)
        {
            return typed.CompareTo(right);
        }

        if (left is IComparable obj)
        {
            return obj.CompareTo(right);
        }

        throw new AssertionFailedException($"type {typeof(T).Name} is not comparable", left, right);
    }
}
