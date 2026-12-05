// ============================================================================
// ConformanceTests.cs -- bit-exact conformance against the TRIG-REF-1 vectors
// ============================================================================
//
// code/specs/fixtures/trig-reference-v1 holds every vector as one row
//
//     op <TAB> x <TAB> y <TAB> cr <TAB> flags
//
// where x and y are IEEE binary64 *bit patterns* (16 lowercase hex digits),
// never decimals.  This test decodes x with BitConverter.Int64BitsToDouble,
// calls the PUBLIC function, encodes the result with
// BitConverter.DoubleToInt64Bits and compares the two 64-bit integers
// (PHY00a 6.5).  Printed doubles are never compared: they hide the last
// digits.  The only relaxation is NaN, which matches any NaN (VER04p "same":
// the sign and payload of a NaN are not portable).
//
// Three kinds of check live here:
//
//   1. fixture integrity -- the files on disk are the ones the manifest hashes;
//   2. bit-for-bit match -- every row, per group, with failing rows counted
//                           per op so a failure says WHICH operation drifted;
//   3. accuracy vs `cr`  -- every row that carries a correctly rounded value
//                           is within the stated number of representable steps.
//                           An op that has a `cr` value but no stated limit
//                           FAILS (fail closed); `tan` is the one op that is
//                           named as having no accuracy claim (PHY00a 3.8).

using System.Security.Cryptography;
using System.Text.Json;
using System.Text.RegularExpressions;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Trig.Tests;

public static class ConformanceTests
{
    private static readonly string[] Groups = ["edge", "sweep-binade", "sweep-cw", "sweep-prng"];
    private const ulong QuietNaNBits = 0x7FF8000000000000UL;

    /// <summary>One parsed fixture row.</summary>
    internal sealed record Row(string Op, string X, string Y, string Cr, string Flags);

    // ------------------------------------------------------------------
    // Helpers: locating the fixture, bit casts, parsing, dispatch
    // ------------------------------------------------------------------

    /// <summary>Walk up from the test binary until the repository's code/specs is found.</summary>
    private static string FixtureDir()
    {
        var dir = new DirectoryInfo(AppContext.BaseDirectory);
        while (dir != null && !Directory.Exists(Path.Combine(dir.FullName, "code", "specs")))
        {
            dir = dir.Parent;
        }

        Expect(dir).ToNotBeNull();
        return Path.Combine(dir!.FullName, "code", "specs", "fixtures", "trig-reference-v1");
    }

    private static ulong Parse(string hex) => Convert.ToUInt64(hex, 16);

    private static double FromHex(string hex) => BitConverter.UInt64BitsToDouble(Parse(hex));

    private static ulong BitsOf(double v) => BitConverter.DoubleToUInt64Bits(v);

    private static IEnumerable<string> ReadLines(string file)
    {
        var text = File.ReadAllText(Path.Combine(FixtureDir(), file));
        Expect(text.EndsWith('\n')).ToBeTrue();
        return text.Split('\n').Where(l => l.Length > 0);
    }

    internal static List<Row> Load(string group)
    {
        var rows = new List<Row>();
        foreach (var line in ReadLines(group + ".tsv"))
        {
            var f = line.Split('\t');
            Expect(f.Length).ToBe(5);
            rows.Add(new Row(f[0], f[1], f[2], f[3], f[4]));
        }

        return rows;
    }

    /// <summary>Call the public function named by <paramref name="op"/>; an unknown op fails.</summary>
    internal static double Call(string op, string x)
    {
        if (op == "atan2")
        {
            var comma = x.IndexOf(',');
            return Trig.Atan2(FromHex(x[..comma]), FromHex(x[(comma + 1)..]));
        }

        var v = FromHex(x);
        switch (op)
        {
            case "sin": return Trig.Sin(v);
            case "cos": return Trig.Cos(v);
            case "tan": return Trig.Tan(v);
            case "radians": return Trig.Radians(v);
            case "degrees": return Trig.Degrees(v);
            case "sqrt": return Trig.Sqrt(v);
            case "atan": return Trig.Atan(v);
            default:
                throw new InvalidOperationException("unknown op in fixture: " + op);
        }
    }

    /// <summary>True when the row's result matches the reference under VER04p "same".</summary>
    private static bool Matches(Row r)
    {
        if (r.Y == "error")
        {
            // sqrt of a negative: this port's idiomatic error is ArgumentOutOfRangeException.
            try
            {
                Call(r.Op, r.X);
            }
            catch (ArgumentOutOfRangeException)
            {
                return true;
            }

            return false;
        }

        var got = Call(r.Op, r.X);
        var want = Parse(r.Y);
        return want == QuietNaNBits ? double.IsNaN(got) : BitsOf(got) == want;
    }

    internal static JsonDocument Manifest() =>
        JsonDocument.Parse(File.ReadAllText(Path.Combine(FixtureDir(), "manifest.json")));

    private static void CheckGroup(string group)
    {
        var failing = new SortedDictionary<string, int>();
        var first = new List<string>();
        var checkedRows = 0;
        foreach (var r in Load(group))
        {
            checkedRows++;
            if (!Matches(r))
            {
                failing[r.Op] = failing.GetValueOrDefault(r.Op) + 1;
                if (first.Count < 8)
                {
                    first.Add($"{r.Op} {r.X} want {r.Y}");
                }
            }
        }

        Expect(checkedRows).ToBeGreaterThan(0);
        if (failing.Count != 0)
        {
            throw new AssertionFailedException(
                $"{group}: failing rows per op {{{string.Join(", ", failing.Select(p => p.Key + "=" + p.Value))}}}; first {string.Join(" | ", first)}");
        }
    }

    /// <summary>Map a double's bits onto a monotone integer line so that steps can be counted.</summary>
    private static long Ordered(ulong bits)
    {
        var mag = (long)(bits & 0x7FFFFFFFFFFFFFFFUL);
        return (bits >> 63) != 0 ? -mag : mag;
    }

    /// <summary>The stated limits, in representable steps (PHY00a 4.1 gate).</summary>
    private static readonly Dictionary<string, long> Limits = new()
    {
        ["sin"] = 3,
        ["cos"] = 3,
        ["radians"] = 1,
        ["degrees"] = 1,
    };

    /// <summary>
    /// PHY00a 3.8: NO accuracy claim for tan (sin / cos plus a division and a
    /// pinned pole sentinel), although tan rows carry a cr.
    /// </summary>
    private const string NoClaim = "tan";

    /// <summary>
    /// Worst distance, in steps, per op, over <paramref name="rows"/>.  Fails closed:
    /// an op with a cr value but no limit (other than the named no-claim op) fails.
    /// </summary>
    internal static Dictionary<string, long> WorstSteps(IEnumerable<Row> rows, Func<Row, double> call)
    {
        var worst = new Dictionary<string, long>();
        foreach (var r in rows)
        {
            if (r.Cr == "-" || r.Op == NoClaim)
            {
                continue;
            }

            if (!Limits.ContainsKey(r.Op))
            {
                throw new AssertionFailedException($"op {r.Op} has a cr value but no accuracy limit");
            }

            var steps = Math.Abs(Ordered(BitsOf(call(r))) - Ordered(Parse(r.Cr)));
            worst[r.Op] = Math.Max(worst.GetValueOrDefault(r.Op), steps);
        }

        return worst;
    }

    internal static void Register(Suite suite)
    {
        // 1. Fixture integrity
        suite.Add("trig/conformance-manifest-hashes-and-counts", _ =>
        {
            using var m = Manifest();
            Expect(m.RootElement.GetProperty("algorithm").GetString()).ToBe("TRIG-REF-1");
            var seen = 0;
            foreach (var g in m.RootElement.GetProperty("groups").EnumerateArray())
            {
                var file = g.GetProperty("file").GetString()!;
                var data = File.ReadAllBytes(Path.Combine(FixtureDir(), file));
                Expect(Convert.ToHexString(SHA256.HashData(data)).ToLowerInvariant())
                    .ToBe(g.GetProperty("sha256").GetString()!);
                Expect(data.Count(b => b == (byte)'\n')).ToBe(g.GetProperty("rows").GetInt32());
                seen++;
            }

            Expect(seen).ToBe(Groups.Length);
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-row-syntax-is-closed", _ =>
        {
            var ops = new[] { "sin", "cos", "tan", "radians", "degrees", "sqrt", "atan", "atan2" };
            var hex = new Regex("^[0-9a-f]{16}$");
            foreach (var group in Groups)
            {
                foreach (var r in Load(group))
                {
                    Expect(ops.Contains(r.Op)).ToBeTrue();
                    var inputs = r.Op == "atan2" ? r.X.Split(',') : new[] { r.X };
                    Expect(inputs.Length).ToBe(r.Op == "atan2" ? 2 : 1);
                    foreach (var input in inputs)
                    {
                        Expect(hex.IsMatch(input)).ToBeTrue();
                    }

                    Expect(r.Y == "error" || hex.IsMatch(r.Y)).ToBeTrue();
                    Expect(r.Cr == "-" || hex.IsMatch(r.Cr)).ToBeTrue();
                }
            }

            return Verdict.Pass;
        });

        // 2. Bit-for-bit match, per group, failing rows counted per op
        suite.Add("trig/conformance-edge-vectors", _ => { CheckGroup("edge"); return Verdict.Pass; });
        suite.Add("trig/conformance-sweep-binade-vectors", _ => { CheckGroup("sweep-binade"); return Verdict.Pass; });
        suite.Add("trig/conformance-sweep-cw-vectors", _ => { CheckGroup("sweep-cw"); return Verdict.Pass; });
        suite.Add("trig/conformance-sweep-prng-vectors", _ => { CheckGroup("sweep-prng"); return Verdict.Pass; });

        // 3. Accuracy against the correctly rounded column
        suite.Add("trig/conformance-accuracy-vs-cr", _ =>
        {
            var worst = WorstSteps(Groups.SelectMany(Load), r => Call(r.Op, r.X));
            foreach (var (op, limit) in Limits)
            {
                var w = worst.GetValueOrDefault(op);
                if (w > limit)
                {
                    throw new AssertionFailedException($"{op}: worst {w} steps > {limit}");
                }
            }

            return Verdict.Pass;
        });

        suite.Add("trig/conformance-op-with-cr-and-no-limit-fails", _ =>
        {
            // sqrt rows carry no cr today; if one ever does, the gate must refuse it.
            var row = new Row("sqrt", "4000000000000000", "3ff6a09e667f3bcd", "3ff6a09e667f3bcd", "");
            Expect(() => WorstSteps([row], r => Call(r.Op, r.X))).ToThrow<AssertionFailedException>();
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-tan-has-no-accuracy-claim", _ =>
        {
            // A tan row with a deliberately wrong cr is skipped, not failed.
            var row = new Row("tan", "3ff0000000000000", "3ff8eb245cbee3a6", "0000000000000001", "");
            Expect(WorstSteps([row], r => Call(r.Op, r.X))).ToHaveLength(0);
            Expect(Limits.ContainsKey("tan")).ToBeFalse();
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-unknown-op-fails", _ =>
        {
            Expect(() => Call("sinh", "0000000000000000")).ToThrow<InvalidOperationException>();
            return Verdict.Pass;
        });

        // Contract points of PHY00a 3.3 asserted directly
        suite.Add("trig/conformance-sin-negative-zero", _ =>
        {
            Expect(BitsOf(Trig.Sin(-0.0))).ToBe(0x8000000000000000UL);
            Expect(BitsOf(Trig.Sin(0.0))).ToBe(0UL);
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-cos-zero-is-one", _ =>
        {
            Expect(Trig.Cos(0.0)).ToBe(1.0);
            Expect(Trig.Cos(-0.0)).ToBe(1.0);
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-tiny-arguments-unchanged", _ =>
        {
            var tiny = FromHex("3e3fffffffffffff");
            Expect(BitsOf(Trig.Sin(tiny))).ToBe(BitsOf(tiny));
            Expect(BitsOf(Trig.Sin(double.Epsilon))).ToBe(BitsOf(double.Epsilon));
            Expect(Trig.Cos(tiny)).ToBe(1.0);
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-outside-domain-is-nan", _ =>
        {
            double[] xs =
            [
                double.NaN, double.PositiveInfinity, double.NegativeInfinity, 1e20,
                BitConverter.UInt64BitsToDouble(0x41C0000000000001UL), double.MaxValue,
            ];
            foreach (var x in xs)
            {
                Expect(Trig.Sin(x)).ToBeNaN();
                Expect(Trig.Cos(x)).ToBeNaN();
                Expect(Trig.Tan(x)).ToBeNaN();
            }

            return Verdict.Pass;
        });

        suite.Add("trig/conformance-last-in-domain-is-finite", _ =>
        {
            Expect(BitsOf(Trig.Sin(536870912.0))).ToBe(0x3FD4E67C0E2622DFUL);
            Expect(BitsOf(Trig.Cos(536870912.0))).ToBe(0xBFEE3EDD2DFEEF90UL);
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-radians-and-degrees-single-multiplies", _ =>
        {
            Expect(Trig.Radians(180.0)).ToBe(Trig.PI);
            Expect(Trig.Degrees(Trig.PI)).ToBe(180.0);
            Expect(Trig.Degrees(1.7e308)).ToBe(double.PositiveInfinity);
            Expect(Trig.Radians(double.NaN)).ToBeNaN();
            Expect(BitsOf(Trig.Radians(-0.0))).ToBe(0x8000000000000000UL);
            Expect(BitsOf(Trig.Degrees(-0.0))).ToBe(0x8000000000000000UL);
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-tan-pole-sentinel", _ =>
        {
            Expect(Trig.Tan(Trig.PI / 2.0)).ToBe(1e308);
            Expect(Trig.Tan(-Trig.PI / 2.0)).ToBe(-1e308);
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-atan2-nan-is-nan", _ =>
        {
            var nan = double.NaN;
            Expect(Trig.Atan2(nan, 1.0)).ToBeNaN();
            Expect(Trig.Atan2(1.0, nan)).ToBeNaN();
            Expect(Trig.Atan2(-1.0, nan)).ToBeNaN();
            Expect(Trig.Atan2(nan, nan)).ToBeNaN();
            Expect(Trig.Atan2(nan, -1.0)).ToBeNaN();
            Expect(Trig.Atan2(nan, 0.0)).ToBeNaN();
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-atan2-pinned-conventions", _ =>
        {
            Expect(Trig.Atan2(-0.0, -1.0)).ToBe(Trig.PI);
            Expect(Trig.Atan2(0.0, 0.0)).ToBe(0.0);
            Expect(Trig.Atan2(double.PositiveInfinity, double.PositiveInfinity)).ToBeNaN();
            Expect(Trig.Atan2(1e300, 1e-300)).ToBe(Trig.PI / 2.0);
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-atan-keeps-sign-of-zero", _ =>
        {
            Expect(BitsOf(Trig.Atan(-0.0))).ToBe(0x8000000000000000UL);
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-negative-quadrant-arithmetic", _ =>
        {
            // k = -1 and k = -5 map to quadrant 3: "& 3" is the floor modulus.
            Expect(Trig.Sin(-Trig.PI / 2.0)).ToBe(-Trig.Sin(Trig.PI / 2.0));
            Expect(double.IsNaN(Trig.Sin(-5 * (Trig.PI / 2.0)))).ToBeFalse();
            Expect(Math.Abs(Trig.Cos(-5 * (Trig.PI / 2.0)))).ToBeLessThan(1e-15);
            return Verdict.Pass;
        });

        suite.Add("trig/conformance-sqrt-of-negative-errors", _ =>
        {
            Expect(() => Trig.Sqrt(-1.0)).ToThrow<ArgumentOutOfRangeException>();
            return Verdict.Pass;
        });
    }
}
