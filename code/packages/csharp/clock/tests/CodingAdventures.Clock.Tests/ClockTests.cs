using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Clock.Tests;

public static class ClockTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain handles stdout usability checks.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();
        suite.Add("clock/clock-starts-in-known-state", _ => { ClockStartsInKnownState(); return Verdict.Pass; });
        suite.Add("clock/tick-alternates-edges-and-cycles", _ => { TickAlternatesEdgesAndCycles(); return Verdict.Pass; });
        suite.Add("clock/full-cycle-returns-rising-then-falling", _ => { FullCycleReturnsRisingThenFalling(); return Verdict.Pass; });
        suite.Add("clock/run-produces-two-edges-per-cycle", _ => { RunProducesTwoEdgesPerCycle(); return Verdict.Pass; });
        suite.Add("clock/listeners-receive-edges-and-can-be-removed", _ => { ListenersReceiveEdgesAndCanBeRemoved(); return Verdict.Pass; });
        suite.Add("clock/reset-preserves-listeners-and-frequency", _ => { ResetPreservesListenersAndFrequency(); return Verdict.Pass; });
        suite.Add("clock/period-uses-frequency/1mhz", _ => { PeriodUsesFrequency(1_000_000, 1000.0); return Verdict.Pass; });
        suite.Add("clock/period-uses-frequency/1ghz", _ => { PeriodUsesFrequency(1_000_000_000, 1.0); return Verdict.Pass; });
        suite.Add("clock/clock-rejects-invalid-frequency", _ => { ClockRejectsInvalidFrequency(); return Verdict.Pass; });
        suite.Add("clock/divider-produces-output-cycles-from-rising-edges", _ => { DividerProducesOutputCyclesFromRisingEdges(); return Verdict.Pass; });
        suite.Add("clock/divider-rejects-invalid-divisor/0", _ => { DividerRejectsInvalidDivisor(0); return Verdict.Pass; });
        suite.Add("clock/divider-rejects-invalid-divisor/1", _ => { DividerRejectsInvalidDivisor(1); return Verdict.Pass; });
        suite.Add("clock/divider-rejects-invalid-divisor/minus-1", _ => { DividerRejectsInvalidDivisor(-1); return Verdict.Pass; });
        suite.Add("clock/multi-phase-clock-rotates-one-active-phase", _ => { MultiPhaseClockRotatesOneActivePhase(); return Verdict.Pass; });
        suite.Add("clock/multi-phase-clock-rejects-invalid-phase-counts", _ => { MultiPhaseClockRejectsInvalidPhaseCounts(); return Verdict.Pass; });
        return suite;
    }

    private static void ClockStartsInKnownState()
    {
        var clock = new Clock();

        Expect(clock.FrequencyHz).ToBe(1_000_000L);
        Expect(clock.Cycle).ToBe(0L);
        Expect(clock.Value).ToBe(0);
        Expect(clock.TotalTicks).ToBe(0L);
    }

    private static void TickAlternatesEdgesAndCycles()
    {
        var clock = new Clock();

        var first = clock.Tick();
        var second = clock.Tick();
        var third = clock.Tick();

        Expect(first).ToBe(new ClockEdge(1, 1, true, false));
        Expect(second).ToBe(new ClockEdge(1, 0, false, true));
        Expect(third).ToBe(new ClockEdge(2, 1, true, false));
        Expect(clock.TotalTicks).ToBe(3L);
    }

    private static void FullCycleReturnsRisingThenFalling()
    {
        var clock = new Clock();

        var (rising, falling) = clock.FullCycle();

        Expect(rising.IsRising).ToBeTrue();
        Expect(falling.IsFalling).ToBeTrue();
        Expect(clock.Value).ToBe(0);
        Expect(clock.Cycle).ToBe(1L);
        Expect(clock.TotalTicks).ToBe(2L);
    }

    private static void RunProducesTwoEdgesPerCycle()
    {
        var clock = new Clock();

        var edges = clock.Run(5);

        Expect(edges.Count).ToBe(10);
        Expect(clock.Cycle).ToBe(5L);
        Expect(clock.Run(0)).ToHaveLength(0);
    }

    private static void ListenersReceiveEdgesAndCanBeRemoved()
    {
        var clock = new Clock();
        var received = new List<ClockEdge>();
        void Listener(ClockEdge edge) => received.Add(edge);

        clock.RegisterListener(Listener);
        clock.Run(2);
        clock.UnregisterListener(Listener);
        clock.Tick();

        Expect(received.Count).ToBe(4);
        Expect(() => clock.UnregisterListener(Listener)).ToThrow<ArgumentException>();
    }

    private static void ResetPreservesListenersAndFrequency()
    {
        var clock = new Clock(5_000_000);
        var received = new List<ClockEdge>();
        clock.RegisterListener(received.Add);

        clock.Run(3);
        clock.Reset();
        clock.Tick();

        Expect(clock.FrequencyHz).ToBe(5_000_000L);
        Expect(received.Last().Cycle).ToBe(1L);
        Expect(clock.Cycle).ToBe(1L);
        Expect(clock.TotalTicks).ToBe(1L);
    }

    private static void PeriodUsesFrequency(long frequency, double expectedPeriodNs)
    {
        var clock = new Clock(frequency);

        Expect(clock.PeriodNs).ToBeCloseTo(expectedPeriodNs, precision: 10);
    }

    private static void ClockRejectsInvalidFrequency()
    {
        Expect(() => new Clock(0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new Clock(-1)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void DividerProducesOutputCyclesFromRisingEdges()
    {
        var master = new Clock(1_000_000_000);
        var divider = new ClockDivider(master, 4);

        master.Run(8);

        Expect(divider.Output.FrequencyHz).ToBe(250_000_000L);
        Expect(divider.Output.Cycle).ToBe(2L);
        Expect(divider.Output.Value).ToBe(0);
    }

    private static void DividerRejectsInvalidDivisor(long divisor)
    {
        var master = new Clock();

        Expect(() => new ClockDivider(master, divisor)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void MultiPhaseClockRotatesOneActivePhase()
    {
        var master = new Clock();
        var phases = new MultiPhaseClock(master, 4);

        for (var expected = 0; expected < 4; expected++)
        {
            master.Tick();

            for (var phase = 0; phase < 4; phase++)
            {
                Expect(phases.GetPhase(phase)).ToBe(phase == expected ? 1 : 0);
            }

            master.Tick();
        }

        master.Tick();
        Expect(phases.GetPhase(0)).ToBe(1);
    }

    private static void MultiPhaseClockRejectsInvalidPhaseCounts()
    {
        var master = new Clock();

        Expect(() => new MultiPhaseClock(master, 1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new MultiPhaseClock(master, 0)).ToThrow<ArgumentOutOfRangeException>();
    }
}
