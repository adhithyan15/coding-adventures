package com.codingadventures.eventloop;

import com.codingadventures.testbootstrap.corpusjson.StrictJson;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.testbootstrap.prng.SplitMix64;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicInteger;

/** Executes all 26 event-loop-v1 vectors, security showcase, PBT, and fuzz tests. */
public final class EventLoopTest {
    private static final Path CORPUS_PATH =
            Path.of("../../../specs/fixtures/event-loop-v1/cases.json");
    private static final int PBT_CASES = 200;
    private static final int FUZZ_ITERS = 10_000;

    private EventLoopTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        suite.add("corpus/event-loop-v1", ctx -> runCorpus());
        suite.add("security/null-and-callback-guards", ctx -> runNullTests());
        suite.add("security/resource-and-budget-limits", ctx -> runLimitTests());
        suite.add("security/snapshot-and-reset", ctx -> runSnapshotAndResetTests());
        suite.add("security/error-messages-blind", ctx -> runErrorMessageTests());
        suite.add("pbt/splitmix64-200", ctx -> runPropertyTests());
        suite.add("fuzz/splitmix64-10000", ctx -> runFuzzLoop());
        System.exit(L0Runner.runMain(suite, args));
    }

    private static int nextBound(SplitMix64 rng, int n) {
        return (int) rng.bounded(n);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> asMap(Object obj) {
        return (Map<String, Object>) obj;
    }

    @SuppressWarnings("unchecked")
    private static List<Object> asList(Object obj) {
        return (List<Object>) obj;
    }

    private static int asInt(Object obj) {
        return Integer.parseInt(((StrictJson.JsonNumber) obj).text());
    }

    private static String asString(Object obj) {
        return (String) obj;
    }

    private static Verdict runCorpus() {
        byte[] bytes;
        try {
            bytes = Files.readAllBytes(CORPUS_PATH);
        } catch (IOException ex) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "failed to read corpus");
        }
        Map<String, Object> doc = asMap(StrictJson.parse(bytes));
        List<Object> cases = asList(doc.get("cases"));
        if (cases.size() != 26) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "expected 26 corpus vectors");
        }
        for (Object rawCase : cases) {
            Verdict v = runOneCase(asMap(rawCase));
            if (!v.isPass()) {
                return v;
            }
        }
        return Verdict.pass();
    }

    private static Verdict runOneCase(Map<String, Object> c) {
        String id = asString(c.get("id"));
        String outcome = asString(c.get("outcome"));
        boolean emitIdle = Boolean.TRUE.equals(c.get("emit_idle"));
        int maxIterations = asInt(c.get("max_iterations"));
        int runs = c.get("runs") == null ? 1 : asInt(c.get("runs"));
        boolean stopBeforeRun = Boolean.TRUE.equals(c.get("stop_before_run"));
        String stopPollSource = c.get("stop_on_poll_source") == null ? null : asString(c.get("stop_on_poll_source"));
        Integer stopPollIndex = c.get("stop_on_poll_index") == null ? null : asInt(c.get("stop_on_poll_index"));

        List<String> trace = new ArrayList<>();
        EventLoop<String> loop = emitIdle ? new EventLoop<>(() -> trace.add("idle")) : new EventLoop<>();
        EventLoop.StopHandle handle = loop.stopHandle();

        for (Object rawSrc : asList(c.get("sources"))) {
            Map<String, Object> sm = asMap(rawSrc);
            String name = asString(sm.get("name"));
            List<List<String>> polls = new ArrayList<>();
            for (Object rawPoll : asList(sm.get("polls"))) {
                List<String> evs = new ArrayList<>();
                for (Object ev : asList(rawPoll)) {
                    evs.add(asString(ev));
                }
                polls.add(evs);
            }
            AtomicInteger idx = new AtomicInteger(0);
            loop.addSource(() -> {
                int i = idx.getAndIncrement();
                trace.add("poll:" + name);
                if (name.equals(stopPollSource) && stopPollIndex != null && i == stopPollIndex) {
                    loop.stop();
                }
                return i < polls.size() ? polls.get(i) : List.of();
            });
        }

        for (Object rawHdl : asList(c.get("handlers"))) {
            Map<String, Object> hm = asMap(rawHdl);
            String name = asString(hm.get("name"));
            List<Map<String, Object>> rules = new ArrayList<>();
            for (Object r : asList(hm.get("rules"))) {
                rules.add(asMap(r));
            }
            loop.onEvent(event -> {
                trace.add("dispatch:" + name + ":" + event);
                for (Map<String, Object> rule : rules) {
                    if (event.equals(asString(rule.get("on_event")))) {
                        String action = asString(rule.get("action"));
                        if ("exit".equals(action)) {
                            return EventLoop.ControlFlow.EXIT;
                        }
                        if ("stop_handle".equals(action)) {
                            handle.stop();
                        }
                        if ("stop_self".equals(action)) {
                            loop.stop();
                        }
                    }
                }
                return EventLoop.ControlFlow.CONTINUE;
            });
        }

        if (stopBeforeRun) {
            loop.stop();
        }

        try {
            for (int r = 0; r < runs; r++) {
                loop.runBounded(maxIterations);
                if (runs > 1) {
                    trace.add("run_end");
                }
            }
            if ("error".equals(outcome)) {
                return Verdict.fail(FailureIds.NO_ERROR, id + " expected error");
            }
            List<String> expectedTrace = new ArrayList<>();
            for (Object item : asList(c.get("expected_trace"))) {
                expectedTrace.add(asString(item));
            }
            return expectedTrace.equals(trace)
                    ? Verdict.pass()
                    : Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " trace mismatch");
        } catch (EventLoopException ex) {
            if (!"error".equals(outcome)) {
                return Verdict.fail(FailureIds.WRONG_ERROR, id + " unexpected error");
            }
            return asString(c.get("error_kind")).equals(ex.kind().wireName())
                    ? Verdict.pass()
                    : Verdict.fail(FailureIds.WRONG_ERROR, id + " wrong error kind");
        }
    }

    private static Verdict assertThrowsKind(String label, ErrorKind expected, Runnable action) {
        try {
            action.run();
        } catch (EventLoopException ex) {
            return ex.kind() == expected
                    ? Verdict.pass()
                    : Verdict.fail(FailureIds.WRONG_ERROR, label + " wrong error kind");
        }
        return Verdict.fail(FailureIds.NO_ERROR, label + " did not throw");
    }

    private static Verdict runNullTests() {
        EventLoop<String> loop = new EventLoop<>();
        List<Verdict> checks = List.of(
                assertThrowsKind("null idle", ErrorKind.INVALID_INPUT, () -> new EventLoop<>(null)),
                assertThrowsKind("null source", ErrorKind.INVALID_INPUT, () -> loop.addSource(null)),
                assertThrowsKind("null handler", ErrorKind.INVALID_INPUT, () -> loop.onEvent(null)),
                assertThrowsKind("null polled list", ErrorKind.INVALID_INPUT, () -> {
                    EventLoop<String> l = new EventLoop<>();
                    l.addSource(() -> null);
                    l.runBounded(1);
                }),
                assertThrowsKind("null control flow", ErrorKind.INVALID_INPUT, () -> {
                    EventLoop<String> l = new EventLoop<>();
                    l.addSource(() -> List.of("e"));
                    l.onEvent(e -> null);
                    l.runBounded(1);
                }));
        for (Verdict v : checks) {
            if (!v.isPass()) {
                return v;
            }
        }
        return Verdict.pass();
    }

    private static Verdict runLimitTests() {
        EventLoop<Integer> sLoop = new EventLoop<>();
        for (int i = 0; i < Constants.MAX_SOURCES; i++) {
            sLoop.addSource(List::of);
        }
        Verdict v1 = assertThrowsKind("max sources", ErrorKind.MAX_SOURCES_EXCEEDED, () -> sLoop.addSource(List::of));
        if (!v1.isPass()) {
            return v1;
        }
        EventLoop<Integer> hLoop = new EventLoop<>();
        for (int i = 0; i < Constants.MAX_HANDLERS; i++) {
            hLoop.onEvent(e -> EventLoop.ControlFlow.CONTINUE);
        }
        Verdict v2 = assertThrowsKind("max handlers", ErrorKind.MAX_HANDLERS_EXCEEDED,
                () -> hLoop.onEvent(e -> EventLoop.ControlFlow.CONTINUE));
        if (!v2.isPass()) {
            return v2;
        }
        EventLoop<Integer> qLoop = new EventLoop<>();
        List<Integer> big = Collections.nCopies(Constants.MAX_QUEUE_EVENTS + 1, 1);
        qLoop.addSource(() -> big);
        Verdict v3 = assertThrowsKind("max queue", ErrorKind.MAX_QUEUE_EXCEEDED, () -> qLoop.runBounded(1));
        if (!v3.isPass()) {
            return v3;
        }
        Verdict v4 = assertThrowsKind("budget too large", ErrorKind.INVALID_BUDGET,
                () -> qLoop.runBounded(Constants.MAX_ITERATIONS_LIMIT + 1));
        if (!v4.isPass()) {
            return v4;
        }
        return Verdict.pass();
    }

    private static Verdict runSnapshotAndResetTests() {
        EventLoop<String> loop = new EventLoop<>();
        List<String> seen = new ArrayList<>();
        loop.addSource(() -> List.of("a"));
        loop.onEvent(e -> {
            seen.add(e);
            loop.onEvent(x -> {
                seen.add("late:" + x);
                return EventLoop.ControlFlow.CONTINUE;
            });
            return EventLoop.ControlFlow.EXIT;
        });
        loop.run();
        return seen.equals(List.of("a"))
                ? Verdict.pass()
                : Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "snapshot isolation failed");
    }

    private static Verdict runErrorMessageTests() {
        String secret = "SECRET_EVENT_999";
        List<EventLoopException> all = List.of(
                new EventLoopException.InvalidBudgetException(),
                new EventLoopException.MaxSourcesExceededException(),
                new EventLoopException.MaxHandlersExceededException(),
                new EventLoopException.MaxQueueExceededException(),
                new EventLoopException.IterationBudgetExceededException(),
                new EventLoopException.InvalidInputException());
        for (EventLoopException ex : all) {
            if (ex.getMessage() == null || ex.getMessage().isEmpty() || ex.getMessage().contains(secret)) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "bad error message");
            }
        }
        return Verdict.pass();
    }

    private static Verdict runPropertyTests() {
        SplitMix64 rng = new SplitMix64(0xE100_0001_2027L);
        for (int i = 0; i < PBT_CASES; i++) {
            int nSrc = 1 + nextBound(rng, 4);
            int nHdl = 1 + nextBound(rng, 3);
            List<String> expected = new ArrayList<>();
            List<String> actual = new ArrayList<>();
            EventLoop<String> loop = new EventLoop<>();
            List<List<String>> payloads = new ArrayList<>();
            for (int s = 0; s < nSrc; s++) {
                int cnt = nextBound(rng, 4);
                List<String> evs = new ArrayList<>();
                for (int k = 0; k < cnt; k++) {
                    evs.add("S" + s + "_" + k);
                }
                payloads.add(evs);
                expected.add("poll:" + s);
            }
            for (int s = 0; s < nSrc; s++) {
                for (String ev : payloads.get(s)) {
                    for (int h = 0; h < nHdl; h++) {
                        expected.add("h" + h + ":" + ev);
                    }
                }
            }
            for (int s = 0; s < nSrc; s++) {
                final int sf = s;
                loop.addSource(() -> {
                    actual.add("poll:" + sf);
                    loop.stop();
                    return payloads.get(sf);
                });
            }
            for (int h = 0; h < nHdl; h++) {
                final int hf = h;
                loop.onEvent(e -> {
                    actual.add("h" + hf + ":" + e);
                    return EventLoop.ControlFlow.CONTINUE;
                });
            }
            loop.runBounded(5);
            if (!expected.equals(actual)) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "pbt barrier order mismatch");
            }
        }
        return Verdict.pass();
    }

    private static Verdict runFuzzLoop() {
        SplitMix64 rng = new SplitMix64(0xF022_E100_0001L);
        for (int i = 0; i < FUZZ_ITERS; i++) {
            try {
                EventLoop<Integer> loop = new EventLoop<>();
                int budget = nextBound(rng, 6) - 2;
                int mode = nextBound(rng, 3);
                if (mode == 0) {
                    loop.addSource(List::of);
                    loop.runBounded(budget);
                } else if (mode == 1) {
                    boolean exitNow = (i % 2 == 0);
                    loop.addSource(() -> List.of(1, 2));
                    loop.onEvent(e -> exitNow ? EventLoop.ControlFlow.EXIT : EventLoop.ControlFlow.CONTINUE);
                    loop.runBounded(budget);
                } else {
                    loop.stop();
                    loop.runBounded(budget);
                }
            } catch (EventLoopException expected) {
                // Only typed EventLoopException is allowed.
            }
        }
        return Verdict.pass();
    }
}
