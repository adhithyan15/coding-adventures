using System.Text;
using CodingAdventures.EventLoop;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.EventLoop.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="EventLoop{TEvent}"/>.
/// Exercises multi-source polling, control flow, stop handles, and thread synchronization
/// without external test framework dependencies.
/// </summary>
public static class EventLoopTests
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

        suite.Add("event-loop/version-exists", _ =>
        {
            Expect(EventLoopPackage.Version).ToBe("0.1.0");
            return Verdict.Pass;
        });

        suite.Add("event-loop/delivers-all-events", _ =>
        {
            var loop = new EventLoop<int>();
            loop.AddSource(new FixedSource<int>([1, 2, 3], [-1]));
            var received = new List<int>();

            loop.OnEvent(eventItem =>
            {
                if (eventItem == -1)
                {
                    return ControlFlow.Exit;
                }

                received.Add(eventItem);
                return ControlFlow.Continue;
            });

            loop.Run();

            Expect(received).ToEqual(new[] { 1, 2, 3 });
            return Verdict.Pass;
        });

        suite.Add("event-loop/exit-stops-loop-immediately", _ =>
        {
            var loop = new EventLoop<string>();
            loop.AddSource(new FixedSource<string>(["a", "b", "stop", "c", "d"]));
            var seen = new List<string>();

            loop.OnEvent(eventItem =>
            {
                seen.Add(eventItem);
                return eventItem == "stop" ? ControlFlow.Exit : ControlFlow.Continue;
            });

            loop.Run();

            Expect(seen).ToEqual(new[] { "a", "b", "stop" });
            return Verdict.Pass;
        });

        suite.Add("event-loop/stop-from-handler-terminates-loop", ctx =>
        {
            _ = ctx;
            var loop = new EventLoop<int>();
            loop.AddSource(new InfiniteSource());
            var count = 0;

            loop.OnEvent(_ =>
            {
                count++;
                if (count >= 5)
                {
                    loop.Stop();
                }

                return ControlFlow.Continue;
            });

            loop.Run();

            Expect(count).ToBe(5);
            return Verdict.Pass;
        });

        suite.Add("event-loop/multiple-handlers-all-see-event", _ =>
        {
            var loop = new EventLoop<int>();
            loop.AddSource(new FixedSource<int>([99], [-1]));
            int? first = null;
            int? second = null;

            loop.OnEvent(eventItem =>
            {
                if (eventItem == 99)
                {
                    first = eventItem;
                }

                return eventItem == -1 ? ControlFlow.Exit : ControlFlow.Continue;
            });
            loop.OnEvent(eventItem =>
            {
                if (eventItem == 99)
                {
                    second = eventItem;
                }

                return ControlFlow.Continue;
            });

            loop.Run();

            Expect(first).ToBe(99);
            Expect(second).ToBe(99);
            return Verdict.Pass;
        });

        suite.Add("event-loop/multiple-sources-are-merged", _ =>
        {
            var loop = new EventLoop<string>();
            loop.AddSource(new FixedSource<string>(["from-a"]));
            loop.AddSource(new FixedSource<string>(["from-b"]));
            loop.AddSource(new FixedSource<string>([], ["stop"]));
            var seen = new List<string>();

            loop.OnEvent(eventItem =>
            {
                if (eventItem == "stop")
                {
                    return ControlFlow.Exit;
                }

                seen.Add(eventItem);
                return ControlFlow.Continue;
            });

            loop.Run();

            Expect(seen.Count).ToBe(2);
            Expect(seen).ToContain("from-a");
            Expect(seen).ToContain("from-b");
            return Verdict.Pass;
        });

        suite.Add("event-loop/stop-while-idle-terminates-loop", ctx =>
        {
            _ = ctx;
            var loop = new EventLoop<int>();
            using var running = new ManualResetEventSlim(false);
            loop.AddSource(new RunningSignalSource(running));
            var called = false;
            loop.OnEvent(_ =>
            {
                called = true;
                return ControlFlow.Continue;
            });

            var stopTask = Task.Run(() =>
            {
                Expect(running.Wait(30_000)).ToBeTrue();
                loop.Stop();
            });

            loop.Run();
            stopTask.GetAwaiter().GetResult();

            Expect(called).ToBeFalse();
            return Verdict.Pass;
        });

        suite.Add("event-loop/stop-handle-terminates-idle-loop", _ =>
        {
            var loop = new EventLoop<int>();
            using var running = new ManualResetEventSlim(false);
            loop.AddSource(new RunningSignalSource(running));
            var handle = loop.GetStopHandle();
            var stopTask = Task.Run(() =>
            {
                Expect(running.Wait(30_000)).ToBeTrue();
                handle.Stop();
            });

            loop.Run();
            stopTask.GetAwaiter().GetResult();
            return Verdict.Pass;
        });

        suite.Add("event-loop/control-flow-values-are-distinct", _ =>
        {
            Expect(ControlFlow.Continue).Not.ToBe(ControlFlow.Exit);
            return Verdict.Pass;
        });

        suite.Add("event-loop/add-source-and-on-event-reject-null", _ =>
        {
            var loop = new EventLoop<int>();

            Expect(() => loop.AddSource(null!)).ToThrow<ArgumentNullException>();
            Expect(() => loop.OnEvent(null!)).ToThrow<ArgumentNullException>();
            return Verdict.Pass;
        });

        suite.Add("event-loop/no-events-means-handlers-are-not-called", ctx =>
        {
            _ = ctx;
            var loop = new EventLoop<int>();
            using var running = new ManualResetEventSlim(false);
            loop.AddSource(new FixedSource<int>());
            loop.AddSource(new RunningSignalSource(running));
            var count = 0;
            loop.OnEvent(_ =>
            {
                count++;
                return ControlFlow.Continue;
            });

            var stopTask = Task.Run(() =>
            {
                Expect(running.Wait(30_000)).ToBeTrue();
                loop.Stop();
            });

            loop.Run();
            stopTask.GetAwaiter().GetResult();

            Expect(count).ToBe(0);
            return Verdict.Pass;
        });

        suite.Add("event-loop/handler-sees-events-in-order", _ =>
        {
            var loop = new EventLoop<int>();
            loop.AddSource(new FixedSource<int>([3, 1, 4, 1, 5], [-1]));
            var received = new List<int>();

            loop.OnEvent(eventItem =>
            {
                if (eventItem == -1)
                {
                    return ControlFlow.Exit;
                }

                received.Add(eventItem);
                return ControlFlow.Continue;
            });

            loop.Run();

            Expect(received).ToEqual(new[] { 3, 1, 4, 1, 5 });
            return Verdict.Pass;
        });

        return suite;
    }

    private sealed class FixedSource<TEvent>(params IReadOnlyList<TEvent>[] batches) : IEventSource<TEvent>
    {
        private int _index;

        public IReadOnlyList<TEvent> Poll()
        {
            if (_index >= batches.Length)
            {
                return [];
            }

            return batches[_index++];
        }
    }

    // Signals that Run() has started polling. Run() clears any earlier stop request
    // when it begins, so a thread that wants to stop the loop must wait for this
    // first. Stopping after a fixed sleep instead races the loop thread on a busy
    // machine: a stop that arrives before Run() starts is erased and the loop spins
    // forever (the F# port of this test hung a CI shard for 150 minutes).
    private sealed class RunningSignalSource(ManualResetEventSlim running) : IEventSource<int>
    {
        public IReadOnlyList<int> Poll()
        {
            running.Set();
            return [];
        }
    }

    private sealed class InfiniteSource : IEventSource<int>
    {
        private int _next;

        public IReadOnlyList<int> Poll()
        {
            _next++;
            return [_next];
        }
    }
}
