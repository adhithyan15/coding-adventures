using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.IrcProto.Tests;

public static class IrcProtoTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        suite.Add("VersionIsStable", _ => { VersionIsStable(); return Verdict.Pass; });

        suite.Add("ParseHappyPaths/nick_alice", _ => { ParseHappyPaths("NICK alice", null, "NICK", ["alice"]); return Verdict.Pass; });
        suite.Add("ParseHappyPaths/join_general", _ => { ParseHappyPaths("join #general", null, "JOIN", ["#general"]); return Verdict.Pass; });
        suite.Add("ParseHappyPaths/welcome_001", _ => { ParseHappyPaths(":irc.local 001 alice :Welcome!", "irc.local", "001", ["alice", "Welcome!"]); return Verdict.Pass; });
        suite.Add("ParseHappyPaths/privmsg_prefix", _ => { ParseHappyPaths(":alice!alice@host PRIVMSG #general :hello world", "alice!alice@host", "PRIVMSG", ["#general", "hello world"]); return Verdict.Pass; });
        suite.Add("ParseHappyPaths/ping", _ => { ParseHappyPaths("PING", null, "PING", []); return Verdict.Pass; });

        suite.Add("ParsePreservesTrailingSpacesAndEmptyTrailing", _ => { ParsePreservesTrailingSpacesAndEmptyTrailing(); return Verdict.Pass; });
        suite.Add("ParseCapsParametersAtFifteen", _ => { ParseCapsParametersAtFifteen(); return Verdict.Pass; });

        suite.Add("ParseRejectsMalformedLines/empty", _ => { ParseRejectsMalformedLines(""); return Verdict.Pass; });
        suite.Add("ParseRejectsMalformedLines/single_space", _ => { ParseRejectsMalformedLines(" "); return Verdict.Pass; });
        suite.Add("ParseRejectsMalformedLines/spaces", _ => { ParseRejectsMalformedLines("   "); return Verdict.Pass; });
        suite.Add("ParseRejectsMalformedLines/prefix_only", _ => { ParseRejectsMalformedLines(":irc.local"); return Verdict.Pass; });
        suite.Add("ParseRejectsMalformedLines/prefix_space", _ => { ParseRejectsMalformedLines(":irc.local "); return Verdict.Pass; });

        suite.Add("SerializeWritesCrlfAndTrailingParams", _ => { SerializeWritesCrlfAndTrailingParams(); return Verdict.Pass; });
        suite.Add("SerializeHandlesPrefixesParamsAndEmptyLastParam", _ => { SerializeHandlesPrefixesParamsAndEmptyLastParam(); return Verdict.Pass; });
        suite.Add("SerializeUsesUtf8", _ => { SerializeUsesUtf8(); return Verdict.Pass; });

        suite.Add("RoundTripsCanonicalMessages/nick_alice", _ => { RoundTripsCanonicalMessages("NICK alice", null, "NICK", ["alice"]); return Verdict.Pass; });
        suite.Add("RoundTripsCanonicalMessages/privmsg_general", _ => { RoundTripsCanonicalMessages("PRIVMSG #general :Hello everyone!", null, "PRIVMSG", ["#general", "Hello everyone!"]); return Verdict.Pass; });
        suite.Add("RoundTripsCanonicalMessages/nick_in_use_433", _ => { RoundTripsCanonicalMessages(":srv 433 * nick :Nick in use", "srv", "433", ["*", "nick", "Nick in use"]); return Verdict.Pass; });

        return RunMain.Run(suite, args);
    }

    private static Message RoundTrip(string line)
    {
        var first = IrcProto.Parse(line);
        var wire = IrcProto.Serialize(first);
        return IrcProto.Parse(Encoding.UTF8.GetString(wire).TrimEnd('\r', '\n'));
    }

    private static void VersionIsStable()
    {
        Expect(IrcProto.Version).ToBe("0.1.0");
    }

    private static void ParseHappyPaths(string line, string? prefix, string command, string[] parameters)
    {
        var message = IrcProto.Parse(line);

        Expect(message.Prefix).ToBe(prefix);
        Expect(message.Command).ToBe(command);
        Expect(message.Params).ToEqual(parameters);
    }

    private static void ParsePreservesTrailingSpacesAndEmptyTrailing()
    {
        Expect(IrcProto.Parse("PRIVMSG #c :hello   world").Params).ToEqual(new[] { "#c", "hello   world" });
        Expect(IrcProto.Parse("PRIVMSG #c :").Params).ToEqual(new[] { "#c", "" });
    }

    private static void ParseCapsParametersAtFifteen()
    {
        var parameters = string.Join(" ", Enumerable.Range(0, 16));

        var message = IrcProto.Parse($"CMD {parameters}");

        Expect(message.Params.Count).ToBe(15);
        Expect(message.Params.Last()).ToBe("14");
    }

    private static void ParseRejectsMalformedLines(string line)
    {
        Expect(() => IrcProto.Parse(line)).ToThrow<ParseError>();
    }

    private static void SerializeWritesCrlfAndTrailingParams()
    {
        var message = new Message(null, "PRIVMSG", ["#chan", "hello world"]);

        var wire = IrcProto.Serialize(message);
        var text = Encoding.UTF8.GetString(wire);

        Expect(text).ToBe("PRIVMSG #chan :hello world\r\n");
        Expect(text.EndsWith("\r\n", StringComparison.Ordinal)).ToBeTrue();
    }

    private static void SerializeHandlesPrefixesParamsAndEmptyLastParam()
    {
        Expect(Encoding.UTF8.GetString(IrcProto.Serialize(new Message("irc.local", "001", ["alice", "Welcome!"]))))
            .ToBe(":irc.local 001 alice Welcome!\r\n");
        Expect(Encoding.UTF8.GetString(IrcProto.Serialize(new Message(null, "PRIVMSG", ["#c", ""]))))
            .ToBe("PRIVMSG #c \r\n");
    }

    private static void SerializeUsesUtf8()
    {
        var wire = IrcProto.Serialize(new Message(null, "PRIVMSG", ["#ch", "H\u00e9llo"]));

        Expect(wire).ToContain((byte)0xC3);
    }

    private static void RoundTripsCanonicalMessages(string line, string? prefix, string command, string[] parameters)
    {
        var message = RoundTrip(line);

        Expect(message.Prefix).ToBe(prefix);
        Expect(message.Command).ToBe(command);
        Expect(message.Params).ToEqual(parameters);
    }
}
