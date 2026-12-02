using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.IrcFraming.Tests;

public static class IrcFramingTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        suite.Add("VersionIsExposed", _ => { VersionIsExposed(); return Verdict.Pass; });
        suite.Add("ExtractsSingleCrlfFrame", _ => { ExtractsSingleCrlfFrame(); return Verdict.Pass; });
        suite.Add("AcceptsLfOnlyFrames", _ => { AcceptsLfOnlyFrames(); return Verdict.Pass; });
        suite.Add("ExtractsMultipleFramesAndLeavesPartialTail", _ => { ExtractsMultipleFramesAndLeavesPartialTail(); return Verdict.Pass; });
        suite.Add("BuffersMessagesSplitAcrossFeeds", _ => { BuffersMessagesSplitAcrossFeeds(); return Verdict.Pass; });
        suite.Add("HandlesCrlfSplitAcrossFeeds", _ => { HandlesCrlfSplitAcrossFeeds(); return Verdict.Pass; });
        suite.Add("EmptyFeedIsNoopAndEmptyLineYieldsEmptyFrame", _ => { EmptyFeedIsNoopAndEmptyLineYieldsEmptyFrame(); return Verdict.Pass; });
        suite.Add("RejectsNullFeed", _ => { RejectsNullFeed(); return Verdict.Pass; });
        suite.Add("AcceptsExactMaximumAndDiscardsOverlongLines", _ => { AcceptsExactMaximumAndDiscardsOverlongLines(); return Verdict.Pass; });
        suite.Add("OverlongLineDoesNotBlockFollowingValidFrames", _ => { OverlongLineDoesNotBlockFollowingValidFrames(); return Verdict.Pass; });
        suite.Add("ResetClearsBufferedData", _ => { ResetClearsBufferedData(); return Verdict.Pass; });
        suite.Add("NoLfInChunksIsBounded", _ => { NoLfInChunksIsBounded(); return Verdict.Pass; });
        suite.Add("NoLfInOneFeedIsBounded", _ => { NoLfInOneFeedIsBounded(); return Verdict.Pass; });
        suite.Add("FramerRecoversAfterFlood", _ => { FramerRecoversAfterFlood(); return Verdict.Pass; });
        suite.Add("PendingLineAtLimitIsKept", _ => { PendingLineAtLimitIsKept(); return Verdict.Pass; });
        suite.Add("PendingLineOverLimitIsDropped", _ => { PendingLineOverLimitIsDropped(); return Verdict.Pass; });
        suite.Add("CompleteLinesBeforeFloodSurvive", _ => { CompleteLinesBeforeFloodSurvive(); return Verdict.Pass; });
        suite.Add("ResetClearsDiscardState", _ => { ResetClearsDiscardState(); return Verdict.Pass; });
        return RunMain.Run(suite, args);
    }

    private static void VersionIsExposed()
    {
        Expect(IrcFraming.Version).ToBe("0.1.0");
        Expect(Framer.MaxContentBytes).ToBe(510);
    }

    private static void ExtractsSingleCrlfFrame()
    {
        var framer = new Framer();
        framer.Feed(Bytes("NICK alice\r\n"));

        var frames = framer.Frames();

        Expect(frames).ToHaveLength(1);
        Expect(frames[0]).ToEqual(Bytes("NICK alice"));
        Expect(framer.BufferSize).ToBe(0);
    }

    private static void AcceptsLfOnlyFrames()
    {
        var framer = new Framer();
        framer.Feed(Bytes("NICK alice\nUSER bob\n"));

        var frames = framer.Frames();

        Expect(frames).ToHaveLength(2);
        Expect(frames[0]).ToEqual(Bytes("NICK alice"));
        Expect(frames[1]).ToEqual(Bytes("USER bob"));
    }

    private static void ExtractsMultipleFramesAndLeavesPartialTail()
    {
        var framer = new Framer();
        framer.Feed(Bytes("A\r\nB\r\nC"));

        var frames = framer.Frames();

        Expect(frames).ToHaveLength(2);
        Expect(frames[0]).ToEqual(Bytes("A"));
        Expect(frames[1]).ToEqual(Bytes("B"));
        Expect(framer.BufferSize).ToBe(1);

        framer.Feed(Bytes("\r\n"));
        Expect(framer.Frames()[0]).ToEqual(Bytes("C"));
    }

    private static void BuffersMessagesSplitAcrossFeeds()
    {
        var framer = new Framer();
        framer.Feed(Bytes("NICK al"));

        Expect(framer.Frames()).ToHaveLength(0);
        Expect(framer.BufferSize).ToBe(7);

        framer.Feed(Bytes("ice\r\n"));

        Expect(framer.Frames()[0]).ToEqual(Bytes("NICK alice"));
        Expect(framer.BufferSize).ToBe(0);
    }

    private static void HandlesCrlfSplitAcrossFeeds()
    {
        var framer = new Framer();
        framer.Feed(Bytes("NICK alice\r"));
        Expect(framer.Frames()).ToHaveLength(0);

        framer.Feed(Bytes("\n"));

        Expect(framer.Frames()[0]).ToEqual(Bytes("NICK alice"));
    }

    private static void EmptyFeedIsNoopAndEmptyLineYieldsEmptyFrame()
    {
        var framer = new Framer();
        framer.Feed([]);
        Expect(framer.BufferSize).ToBe(0);
        Expect(framer.Frames()).ToHaveLength(0);

        framer.Feed(Bytes("\r\n"));
        var frames = framer.Frames();
        Expect(frames).ToHaveLength(1);
        Expect(frames[0]).ToHaveLength(0);
    }

    private static void RejectsNullFeed()
    {
        var framer = new Framer();
        Expect(() => framer.Feed((byte[]?)null!)).ToThrow<ArgumentNullException>();
    }

    private static void AcceptsExactMaximumAndDiscardsOverlongLines()
    {
        var exact = Enumerable.Repeat((byte)'A', 510).ToArray();
        var overlong = Enumerable.Repeat((byte)'X', 511).ToArray();
        var framer = new Framer();

        framer.Feed(exact);
        framer.Feed(Bytes("\r\n"));
        Expect(framer.Frames()[0].Length).ToBe(510);

        framer.Feed(overlong);
        framer.Feed(Bytes("\r\n"));
        Expect(framer.Frames()).ToHaveLength(0);
    }

    private static void OverlongLineDoesNotBlockFollowingValidFrames()
    {
        var framer = new Framer();
        framer.Feed(Enumerable.Repeat((byte)'X', 511).ToArray());
        framer.Feed(Bytes("\r\nNICK alice\r\nUSER bob\r\n"));

        var frames = framer.Frames();

        Expect(frames).ToHaveLength(2);
        Expect(frames[0]).ToEqual(Bytes("NICK alice"));
        Expect(frames[1]).ToEqual(Bytes("USER bob"));
    }

    private static void ResetClearsBufferedData()
    {
        var framer = new Framer();
        framer.Feed(Bytes("partial"));
        Expect(framer.BufferSize).ToBe(7);

        framer.Reset();

        Expect(framer.BufferSize).ToBe(0);
        framer.Feed(Bytes("PING :x\r\n"));
        Expect(framer.Frames()[0]).ToEqual(Bytes("PING :x"));
    }

    // -----------------------------------------------------------------
    // SEC-011: a peer that never sends LF must not grow the buffer.
    //
    // The cap on an unterminated line is 511 bytes: 510 content bytes plus
    // a CR whose LF has not arrived yet (RFC 1459 / RFC 2812 section 2.3:
    // 512 bytes including CRLF).  These tests mirror the Rust crate's.
    // -----------------------------------------------------------------

    private const int SixteenMiB = 16 * 1024 * 1024;

    private static byte[] Filled(int count, char c) => Enumerable.Repeat((byte)c, count).ToArray();

    private static void NoLfInChunksIsBounded()
    {
        var framer = new Framer();
        var chunk = Filled(4096, 'A');
        var worst = 0;
        for (var i = 0; i < SixteenMiB / chunk.Length; i++)
        {
            framer.Feed(chunk);
            worst = Math.Max(worst, framer.BufferSize);
        }

        Expect(worst).ToBeLessThanOrEqual(512);
        Expect(framer.Frames()).ToHaveLength(0);
    }

    private static void NoLfInOneFeedIsBounded()
    {
        var framer = new Framer();
        framer.Feed(Filled(SixteenMiB, 'A'));

        Expect(framer.BufferSize).ToBeLessThanOrEqual(512);
        Expect(framer.Frames()).ToHaveLength(0);
    }

    private static void FramerRecoversAfterFlood()
    {
        var framer = new Framer();
        framer.Feed(Filled(4096, 'A'));
        framer.Feed(Filled(4096, 'B'));
        framer.Feed(Bytes("tail\r\nNICK alice\r\n"));

        var frames = framer.Frames();

        Expect(frames).ToHaveLength(1);
        Expect(frames[0]).ToEqual(Bytes("NICK alice"));
        Expect(framer.BufferSize).ToBe(0);
    }

    private static void PendingLineAtLimitIsKept()
    {
        // 510 content bytes plus a CR is a legal line still waiting for its LF.
        var framer = new Framer();
        framer.Feed(Filled(510, 'A').Append((byte)'\r').ToArray());
        Expect(framer.BufferSize).ToBe(511);

        framer.Feed(Bytes("\n"));
        var frames = framer.Frames();

        Expect(frames).ToHaveLength(1);
        Expect(frames[0].Length).ToBe(510);
    }

    private static void PendingLineOverLimitIsDropped()
    {
        var framer = new Framer();
        framer.Feed(Filled(512, 'A'));
        Expect(framer.BufferSize).ToBe(0);

        framer.Feed(Bytes("\r\nPING x\r\n"));
        var frames = framer.Frames();

        Expect(frames).ToHaveLength(1);
        Expect(frames[0]).ToEqual(Bytes("PING x"));
    }

    private static void CompleteLinesBeforeFloodSurvive()
    {
        var framer = new Framer();
        framer.Feed(Bytes("NICK a\r\n").Concat(Filled(2000, 'A')).ToArray());

        var frames = framer.Frames();

        Expect(frames).ToHaveLength(1);
        Expect(frames[0]).ToEqual(Bytes("NICK a"));
        Expect(framer.BufferSize).ToBe(0);
    }

    private static void ResetClearsDiscardState()
    {
        // Reset must end the skip-to-LF state, or the next line is swallowed.
        var framer = new Framer();
        framer.Feed(Filled(600, 'A'));
        framer.Reset();
        framer.Feed(Bytes("NICK a\r\n"));

        var frames = framer.Frames();

        Expect(frames).ToHaveLength(1);
        Expect(frames[0]).ToEqual(Bytes("NICK a"));
    }

    private static byte[] Bytes(string text) => Encoding.ASCII.GetBytes(text);
}
