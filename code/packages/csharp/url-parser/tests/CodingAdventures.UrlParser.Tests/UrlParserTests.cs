using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.UrlParser;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.UrlParser.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="Url"/> and <see cref="UrlParser"/>.
/// Exercises RFC-style URL parsing, relative resolution, percent encoding, and error kinds
/// without external test framework dependencies.
/// </summary>
public static class UrlParserTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain reports unusable standard output cleanly.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();

        suite.Add("url-parser/version-is-exposed", _ =>
        {
            Expect(UrlParser.Version).ToBe("0.1.0");
            return Verdict.Pass;
        });

        suite.Add("url-parser/parses-all-hierarchical-components", _ =>
        {
            var url = Url.Parse("http://user:pass@Example.COM:8080/path/to/page?q=1#frag");

            Expect(url.Scheme).ToBe("http");
            Expect(url.Userinfo).ToBe("user:pass");
            Expect(url.Host).ToBe("example.com");
            Expect(url.Port).ToBe((ushort?)8080);
            Expect(url.Path).ToBe("/path/to/page");
            Expect(url.Query).ToBe("q=1");
            Expect(url.Fragment).ToBe("frag");
            Expect(url.Authority()).ToBe("user:pass@example.com:8080");
            Expect(url.EffectivePort()).ToBe((ushort?)8080);
            return Verdict.Pass;
        });

        suite.Add("url-parser/parses-opaque-urls-and-default-ports", _ =>
        {
            var mailto = Url.Parse("mailto:alice@example.com?subject=Hi#top");
            Expect(mailto.Scheme).ToBe("mailto");
            Expect(mailto.Host).ToBeNull();
            Expect(mailto.Path).ToBe("alice@example.com");
            Expect(mailto.Query).ToBe("subject=Hi");
            Expect(mailto.Fragment).ToBe("top");
            Expect(mailto.EffectivePort()).ToBeNull();

            Expect(Url.Parse("HTTP://EXAMPLE.COM/Path").EffectivePort()).ToBe((ushort?)80);
            Expect(Url.Parse("https://example.com").EffectivePort()).ToBe((ushort?)443);
            Expect(Url.Parse("ftp://example.com").EffectivePort()).ToBe((ushort?)21);
            return Verdict.Pass;
        });

        suite.Add("url-parser/parses-ipv6-and-edge-case-authority-forms", _ =>
        {
            var ipv6 = Url.Parse("http://[::1]:8080/path");
            Expect(ipv6.Host).ToBe("[::1]");
            Expect(ipv6.Port).ToBe((ushort?)8080);
            Expect(ipv6.Path).ToBe("/path");

            var queryOnly = Url.Parse("http://example.com?query=1");
            Expect(queryOnly.Path).ToBe("/");
            Expect(queryOnly.Query).ToBe("query=1");

            var fragmentOnly = Url.Parse("http://example.com#section");
            Expect(fragmentOnly.Path).ToBe("/");
            Expect(fragmentOnly.Fragment).ToBe("section");
            return Verdict.Pass;
        });

        suite.Add("url-parser/reports-expected-error-kinds", _ =>
        {
            AssertError(UrlErrorKind.MissingScheme, () => Url.Parse("example.com/path"));
            AssertError(UrlErrorKind.InvalidScheme, () => Url.Parse("1http://example.com"));
            AssertError(UrlErrorKind.InvalidPort, () => Url.Parse("http://example.com:99999"));
            AssertError(UrlErrorKind.InvalidPercentEncoding, () => UrlParser.PercentDecode("%GG"));
            AssertError(UrlErrorKind.InvalidPercentEncoding, () => UrlParser.PercentDecode("%2"));
            AssertError(UrlErrorKind.InvalidPercentEncoding, () => UrlParser.PercentDecode("%FF"));
            return Verdict.Pass;
        });

        suite.Add("url-parser/percent-encoding-uses-utf8-bytes", _ =>
        {
            Expect(UrlParser.PercentEncode("hello world/a~b")).ToBe("hello%20world/a~b");
            Expect(UrlParser.PercentEncode("日")).ToBe("%E6%97%A5");
            Expect(UrlParser.PercentDecode("hello%20world/%E6%97%A5")).ToBe("hello world/日");
            Expect(UrlParser.PercentDecode("cafe")).ToBe("cafe");
            return Verdict.Pass;
        });

        (string Name, string Relative, string ExpectedPath, string? ExpectedQuery, string? ExpectedFragment)[] relativeCases =
        [
            ("sibling", "d", "/a/b/d", null, null),
            ("parent", "../d", "/a/d", null, null),
            ("grandparent", "../../d", "/d", null, null),
            ("dot-sibling", "./d", "/a/b/d", null, null),
            ("with-query", "d?key=val", "/a/b/d", "key=val", null),
            ("fragment-only", "#frag", "/a/b/c", "x=1", "frag"),
            ("empty", "", "/a/b/c", "x=1", null),
        ];
        foreach (var (name, relative, expectedPath, expectedQuery, expectedFragment) in relativeCases)
        {
            suite.Add($"url-parser/resolves-relative/{name}", _ =>
            {
                var baseUrl = Url.Parse("http://example.com/a/b/c?x=1#old");
                var resolved = baseUrl.Resolve(relative);

                Expect(resolved.Scheme).ToBe("http");
                Expect(resolved.Host).ToBe("example.com");
                Expect(resolved.Path).ToBe(expectedPath);
                Expect(resolved.Query).ToBe(expectedQuery);
                Expect(resolved.Fragment).ToBe(expectedFragment);
                return Verdict.Pass;
            });
        }

        suite.Add("url-parser/resolves-absolute-and-scheme-relative", _ =>
        {
            var baseUrl = Url.Parse("http://example.com/a/b/c");

            Expect(baseUrl.Resolve("/root/./x/../d").Path).ToBe("/root/d");

            var schemeRelative = baseUrl.Resolve("//other.example/d");
            Expect(schemeRelative.Scheme).ToBe("http");
            Expect(schemeRelative.Host).ToBe("other.example");
            Expect(schemeRelative.Path).ToBe("/d");

            var absolute = baseUrl.Resolve("https://new.example/page");
            Expect(absolute.Scheme).ToBe("https");
            Expect(absolute.Host).ToBe("new.example");
            Expect(absolute.Path).ToBe("/page");
            return Verdict.Pass;
        });

        suite.Add("url-parser/serializes-urls", _ =>
        {
            var full = Url.Parse("http://user:pass@example.com:8080/path?query=1#frag");
            Expect(full.ToUrlString()).ToBe("http://user:pass@example.com:8080/path?query=1#frag");
            Expect(full.ToString()).ToBe(full.ToUrlString());

            var opaque = Url.Parse("mailto:alice@example.com");
            Expect(opaque.ToUrlString()).ToBe("mailto:alice@example.com");
            return Verdict.Pass;
        });

        return suite;
    }

    private static void AssertError(UrlErrorKind kind, Action action)
    {
        try
        {
            action();
        }
        catch (UrlParseException ex)
        {
            Expect(ex.Kind).ToBe(kind);
            return;
        }

        throw new AssertionFailedException($"expected {nameof(UrlParseException)}({kind}), none thrown", null, kind, L0FailureIds.NoError);
    }
}
