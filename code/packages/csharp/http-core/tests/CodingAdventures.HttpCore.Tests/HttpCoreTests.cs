using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.HttpCore.Tests;

public static class HttpCoreTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        Register(suite);
        return RunMain.Run(suite, args);
    }

    private static void Check(Suite suite, string id, Action body)
    {
        suite.Add(id, _ =>
        {
            try
            {
                body();
                return Verdict.Pass;
            }
            catch (AssertionFailedException ex)
            {
                return Verdict.Fail(ex.FailureId, ex.Message);
            }
        });
    }

    public static void Register(Suite suite)
    {
        Check(suite, "http-core/parses-http-versions", () =>
        {
            var version = HttpVersion.Parse("HTTP/1.1");
            Expect(version.Major).ToBe((ushort)1);
            Expect(version.Minor).ToBe((ushort)1);
            Expect(version.ToString()).ToBe("HTTP/1.1");

            Expect(() => HttpVersion.Parse("HTP/1.1")).ToThrow<FormatException>();
            Expect(() => HttpVersion.Parse("HTTP/one.1")).ToThrow<FormatException>();
        });

        Check(suite, "http-core/finds-headers-and-parses-content-helpers", () =>
        {
            var headers = new[]
            {
                new Header("Content-Length", "42"),
                new Header("Content-Type", "text/html; charset=\"utf-8\""),
            };

            Expect(HttpCore.FindHeader(headers, "content-length")).ToBe("42");
            Expect(HttpCore.ParseContentLength(headers)).ToBe(42);
            Expect(HttpCore.ParseContentType(headers)).ToBe(("text/html", "utf-8"));
            Expect(HttpCore.FindHeader(headers, "missing")).ToBeNull();
            Expect(HttpCore.ParseContentLength([new Header("Content-Length", "forty-two")])).ToBeNull();
            Expect(HttpCore.ParseContentType([new Header("Content-Type", "")])).ToBeNull();
        });

        Check(suite, "http-core/heads-delegate-to-helpers", () =>
        {
            var request = new RequestHead("POST", "/submit", new HttpVersion(1, 1), [new Header("Content-Length", "5")]);
            var response = new ResponseHead(new HttpVersion(1, 0), 200, "OK", [new Header("Content-Type", "application/json")]);

            Expect(request.Header("content-length")).ToBe("5");
            Expect(request.ContentLength()).ToBe(5);
            Expect(response.ContentType()).ToBe(("application/json", null));
            Expect(response.ContentLength()).ToBeNull();
        });

        Check(suite, "http-core/body-kind-constructors-match-semantic-modes", () =>
        {
            Expect(BodyKind.None()).ToBe(new BodyKind("none"));
            Expect(BodyKind.ContentLength(7)).ToBe(new BodyKind("content-length", 7));
            Expect(BodyKind.UntilEof()).ToBe(new BodyKind("until-eof"));
            Expect(BodyKind.Chunked()).ToBe(new BodyKind("chunked"));
        });

        Check(suite, "http-core/splits-paths-and-matches-route-patterns", () =>
        {
            Expect(HttpCore.SplitPathSegments("/")).ToHaveLength(0);
            Expect(HttpCore.SplitPathSegments("/hello/world/")).ToEqual(new[] { "hello", "world" });

            var pattern = RoutePattern.Parse("/hello/:name");
            var parameters = pattern.MatchPath("/hello/Adhithya");

            Expect(parameters).ToNotBeNull();
            Expect(parameters![0]).ToBe(("name", "Adhithya"));
            Expect(pattern.MatchPath("/hello")).ToBeNull();
            Expect(pattern.MatchPath("/goodbye/Adhithya")).ToBeNull();
        });

        Check(suite, "http-core/route-pattern-handles-root", () =>
        {
            var pattern = RoutePattern.Parse("/");
            Expect(pattern.Segments).ToHaveLength(0);
            Expect(pattern.MatchPath("/")!).ToHaveLength(0);
            Expect(pattern.MatchPath("/extra")).ToBeNull();
        });
    }
}
