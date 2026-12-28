package com.codingadventures.graph;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.ArrayList;
import java.util.AbstractMap;
import java.util.HashSet;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

/** Behavioral and bounded-history checks for the synchronized graph owner. */
public final class ConcurrentGraphTest {
    private ConcurrentGraphTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "snapshotAndAlgorithmsAreDetached", ConcurrentGraphTest::snapshotAndAlgorithmsAreDetached);
        test(suite, "snapshotIteratorsDoNotObserveLaterChanges", ConcurrentGraphTest::snapshotIteratorsDoNotObserveLaterChanges);
        test(suite, "callerMapsAreCopiedAndInvalidAddsAreAtomic", ConcurrentGraphTest::callerMapsAreCopiedAndInvalidAddsAreAtomic);
        test(suite, "callerMapAndNumberCallbacksRunOutsideOwnerMonitor", ConcurrentGraphTest::callerMapAndNumberCallbacksRunOutsideOwnerMonitor);
        test(suite, "boundedConcurrentHistoriesAreLinearizable", ConcurrentGraphTest::boundedConcurrentHistoriesAreLinearizable);
        test(suite, "historyCheckerRejectsImpossibleRealTimeOrder", ConcurrentGraphTest::historyCheckerRejectsImpossibleRealTimeOrder);
        test(suite, "seededByteActionsMatchIndependentModel", ConcurrentGraphTest::seededByteActionsMatchIndependentModel);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try { body.run(); return Verdict.PASS; }
            catch (BootstrapAssertionError e) { return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage()); }
            catch (RuntimeException | Error e) { throw e; }
            catch (Throwable t) { throw new AssertionError(t); }
        });
    }

    private static void snapshotAndAlgorithmsAreDetached() {
        ConcurrentGraph owner = new ConcurrentGraph();
        owner.setGraphProperty("name", "original");
        owner.addEdge("a", "b", 0.0, Map.of("label", "zero"));
        owner.addEdge("b", "b", Double.MAX_VALUE, Map.of("label", "loop"));
        owner.addNode("isolated", Map.of("kind", "single"));

        Graph snapshot = owner.snapshot();
        expect(snapshot.edges().equals(owner.edges())).toBeTrue();
        expect(snapshot.edgeProperties("a", "b").get("label")).toBe("zero");
        expect(snapshot.edgeProperties("b", "b").get("weight")).toBe(Double.MAX_VALUE);
        expect(snapshot.nodeProperties("isolated").get("kind")).toBe("single");
        expect(snapshot.graphProperties().get("name")).toBe("original");

        owner.setGraphProperty("name", "changed");
        owner.removeEdge("a", "b");
        owner.removeNode("isolated");
        owner.addEdge("a", "c", 3.0);
        expect(snapshot.hasEdge("a", "b")).toBeTrue();
        expect(snapshot.hasNode("isolated")).toBeTrue();
        expect(snapshot.hasEdge("a", "c")).toBeFalse();
        expect(snapshot.graphProperties().get("name")).toBe("original");
        expect(owner.breadthFirst("a")).toEqual(List.of("a", "c"));
        expect(owner.depthFirst("a")).toEqual(List.of("a", "c"));
        expect(owner.shortestPath("a", "c").distance().orElseThrow()).toBe(3.0);
        expect(owner.minimumSpanningForest().edges().equals(List.of(new Graph.WeightedEdge("a", "c", 3.0)))).toBeTrue();
    }

    private static void snapshotIteratorsDoNotObserveLaterChanges() {
        ConcurrentGraph owner = new ConcurrentGraph();
        owner.addEdge("a", "b");
        List<String> nodeSnapshot = owner.nodes();
        Iterator<String> nodeIterator = owner.nodeIterator();
        Iterator<String> neighbors = owner.neighborIterator("a");
        Iterator<Graph.WeightedEdge> edges = owner.edgeIterator();
        owner.addEdge("a", "c");
        owner.removeNode("b");
        expect(nodeSnapshot).toEqual(List.of("a", "b"));
        expect(drain(nodeIterator)).toEqual(List.of("a", "b"));
        expect(drain(neighbors)).toEqual(List.of("b"));
        expect(drainEdges(edges).equals(List.of(new Graph.WeightedEdge("a", "b", 1.0)))).toBeTrue();
    }

    private static void callerMapsAreCopiedAndInvalidAddsAreAtomic() {
        ConcurrentGraph owner = new ConcurrentGraph();
        Map<String, Object> properties = new java.util.LinkedHashMap<>();
        properties.put("source", "before");
        owner.addNode("n", properties);
        owner.addEdge("n", "m", 4.0, properties);
        properties.put("source", "after");
        expect(owner.nodeProperties("n").get("source")).toBe("before");
        expect(owner.edgeProperties("n", "m").get("source")).toBe("before");

        expectThrown(() -> owner.addEdge("left", "right", Double.NaN)).toThrow(IllegalArgumentException.class);
        expect(owner.hasNode("left")).toBeFalse();
        expect(owner.hasNode("right")).toBeFalse();
        expectThrown(() -> owner.addNode(null)).toThrow(NullPointerException.class);
        expectThrown(() -> owner.edgeProperties("missing", "also-missing")).toThrow(EdgeNotFoundError.class);
        expectThrown(() -> owner.setEdgeProperty("missing", "also-missing", "weight", "not-a-number"))
                .toThrow(EdgeNotFoundError.class);
    }

    private static void callerMapAndNumberCallbacksRunOutsideOwnerMonitor() throws Exception {
        ConcurrentGraph owner = new ConcurrentGraph();
        CountDownLatch mapEntered = new CountDownLatch(1);
        CountDownLatch mapRelease = new CountDownLatch(1);
        Map<String, Object> blockingMap = new AbstractMap<>() {
            @Override public Set<Entry<String, Object>> entrySet() {
                mapEntered.countDown();
                await(mapRelease);
                return Map.<String, Object>of("copied", true).entrySet();
            }
        };
        AtomicReference<Throwable> failure = new AtomicReference<>();
        Thread mapWriter = new Thread(() -> {
            try { owner.addNode("map-node", blockingMap); }
            catch (Throwable thrown) { failure.set(thrown); }
        }, "graph-map-callback");
        mapWriter.start();
        require(mapEntered.await(2, TimeUnit.SECONDS), "map-copy callback reached");
        AtomicInteger sizeResult = new AtomicInteger(-1);
        CountDownLatch readDone = new CountDownLatch(1);
        Thread reader = new Thread(() -> { sizeResult.set(owner.size()); readDone.countDown(); }, "graph-map-reader");
        reader.start();
        require(readDone.await(2, TimeUnit.SECONDS), "reader is not blocked by caller map callback");
        expect(sizeResult.get()).toBe(0);
        mapRelease.countDown();
        mapWriter.join(2_000);
        reader.join(2_000);
        require(!mapWriter.isAlive() && !reader.isAlive(), "map callback threads completed");
        if (failure.get() != null) throw new AssertionError(failure.get());
        expect(owner.nodeProperties("map-node").get("copied")).toBe(true);

        owner.addEdge("a", "b", 1.0);
        CountDownLatch numberEntered = new CountDownLatch(1);
        CountDownLatch numberRelease = new CountDownLatch(1);
        Number blockingNumber = new Number() {
            @java.io.Serial private static final long serialVersionUID = 1L;
            @Override public int intValue() { return 2; }
            @Override public long longValue() { return 2L; }
            @Override public float floatValue() { return 2.0f; }
            @Override public double doubleValue() { numberEntered.countDown(); await(numberRelease); return 2.0; }
        };
        Thread weightWriter = new Thread(() -> owner.setEdgeProperty("a", "b", "weight", blockingNumber), "graph-number-callback");
        weightWriter.start();
        require(numberEntered.await(2, TimeUnit.SECONDS), "number conversion callback reached");
        CountDownLatch weightReadDone = new CountDownLatch(1);
        AtomicReference<Double> observedWeight = new AtomicReference<>();
        Thread weightReader = new Thread(() -> { observedWeight.set(owner.edgeWeight("a", "b")); weightReadDone.countDown(); }, "graph-weight-reader");
        weightReader.start();
        require(weightReadDone.await(2, TimeUnit.SECONDS), "reader is not blocked by number callback");
        expect(observedWeight.get()).toBe(1.0);
        numberRelease.countDown();
        weightWriter.join(2_000);
        weightReader.join(2_000);
        require(!weightWriter.isAlive() && !weightReader.isAlive(), "number callback threads completed");
        expect(owner.edgeWeight("a", "b")).toBe(2.0);
    }

    private static void boundedConcurrentHistoriesAreLinearizable() throws Exception {
        // The barrier starts four real callers together; the checker accepts only
        // sequential model orders consistent with completed-before-invoked edges.
        for (int repetition = 0; repetition < 40; repetition++) {
            ConcurrentGraph owner = new ConcurrentGraph();
            List<HistoryOp> operations = List.of(
                    new HistoryOp(Kind.ADD, "add"),
                    new HistoryOp(Kind.READ, "read-before-or-after-add"),
                    new HistoryOp(Kind.REMOVE, "remove"),
                    new HistoryOp(Kind.READ, "read-after-or-before-remove"));
            CountDownLatch ready = new CountDownLatch(operations.size());
            CountDownLatch start = new CountDownLatch(1);
            AtomicInteger clock = new AtomicInteger();
            List<Thread> threads = new ArrayList<>();
            for (HistoryOp operation : operations) {
                Thread thread = new Thread(() -> {
                    ready.countDown();
                    await(start);
                    operation.invoke = clock.incrementAndGet();
                    try {
                        switch (operation.kind) {
                            case ADD -> { owner.addNode("x"); operation.result = "ok"; }
                            case READ -> operation.result = owner.hasNode("x");
                            case REMOVE -> {
                                try { owner.removeNode("x"); operation.result = "ok"; }
                                catch (NodeNotFoundError missing) { operation.result = "missing"; }
                            }
                        }
                    } catch (Throwable failure) {
                        operation.result = failure.getClass().getName();
                    } finally {
                        operation.response = clock.incrementAndGet();
                    }
                }, "graph-history-" + repetition + "-" + operation.label);
                thread.start();
                threads.add(thread);
            }
            require(ready.await(2, TimeUnit.SECONDS), "callers reached start barrier");
            start.countDown();
            for (Thread thread : threads) {
                thread.join(2_000);
                require(!thread.isAlive(), "history caller completed within bound");
            }
            require(isLinearizable(operations), "owner history has a sequential explanation: " + operations);
        }
    }

    private static boolean isLinearizable(List<HistoryOp> history) {
        return search(history, new boolean[history.size()], false, new ArrayList<>());
    }

    private static boolean search(List<HistoryOp> history, boolean[] used, boolean present, List<Integer> order) {
        if (order.size() == history.size()) return true;
        for (int candidate = 0; candidate < history.size(); candidate++) {
            if (used[candidate]) continue;
            HistoryOp next = history.get(candidate);
            boolean predecessorsDone = true;
            for (int other = 0; other < history.size(); other++) {
                if (!used[other] && other != candidate && history.get(other).response < next.invoke) {
                    predecessorsDone = false;
                    break;
                }
            }
            if (!predecessorsDone || !matches(next, present)) continue;
            boolean after = next.kind == Kind.ADD ? true : next.kind == Kind.REMOVE ? false : present;
            used[candidate] = true;
            order.add(candidate);
            if (search(history, used, after, order)) return true;
            order.remove(order.size() - 1);
            used[candidate] = false;
        }
        return false;
    }

    private static boolean matches(HistoryOp operation, boolean present) {
        return switch (operation.kind) {
            case ADD -> "ok".equals(operation.result);
            case REMOVE -> (present && "ok".equals(operation.result)) || (!present && "missing".equals(operation.result));
            case READ -> operation.result instanceof Boolean observed && observed == present;
        };
    }

    private static void historyCheckerRejectsImpossibleRealTimeOrder() {
        HistoryOp add = new HistoryOp(Kind.ADD, "add");
        add.invoke = 1; add.response = 2; add.result = "ok";
        HistoryOp remove = new HistoryOp(Kind.REMOVE, "remove");
        remove.invoke = 3; remove.response = 4; remove.result = "ok";
        HistoryOp impossibleRead = new HistoryOp(Kind.READ, "impossible-read");
        impossibleRead.invoke = 5; impossibleRead.response = 6; impossibleRead.result = true;
        expect(isLinearizable(List.of(add, remove, impossibleRead))).toBeFalse();
        impossibleRead.result = false;
        expect(isLinearizable(List.of(add, remove, impossibleRead))).toBeTrue();
    }

    private static void seededByteActionsMatchIndependentModel() {
        long seed = 0xC0FFEE;
        Random random = new Random(seed);
        byte[] actions = new byte[600 * 4];
        random.nextBytes(actions);
        ConcurrentGraph owner = new ConcurrentGraph();
        Model model = new Model();
        for (int step = 0; step < 600; step++) {
            int offset = step * 4;
            int actionByte = Byte.toUnsignedInt(actions[offset]);
            int leftByte = Byte.toUnsignedInt(actions[offset + 1]);
            int rightByte = Byte.toUnsignedInt(actions[offset + 2]);
            int weightByte = Byte.toUnsignedInt(actions[offset + 3]);
            String left = "n" + leftByte % 4;
            String right = "n" + rightByte % 4;
            double weight = switch (weightByte % 3) { case 0 -> 0.0; case 1 -> 1.0; default -> Double.MAX_VALUE; };
            try {
                switch (actionByte % 6) {
                    case 0 -> { owner.addNode(left); model.addNode(left); }
                    case 1 -> {
                        owner.addEdge(left, right, weight);
                        model.addEdge(left, right, weight);
                    }
                    case 2 -> {
                        if (model.hasEdge(left, right)) { owner.removeEdge(left, right); model.removeEdge(left, right); }
                        else expectThrown(() -> owner.removeEdge(left, right)).toThrow(EdgeNotFoundError.class);
                    }
                    case 3 -> {
                        owner.setGraphProperty("step", step);
                        expect(owner.graphProperties().get("step")).toBe(step);
                    }
                    case 4 -> {
                        int propertyStep = step;
                        if (model.nodes.contains(left)) {
                            owner.setNodeProperty(left, "tag", step);
                            model.nodeProperties.computeIfAbsent(left, ignored -> new java.util.LinkedHashMap<>()).put("tag", step);
                        } else {
                            expectThrown(() -> owner.setNodeProperty(left, "tag", propertyStep)).toThrow(NodeNotFoundError.class);
                        }
                    }
                    default -> expect(owner.hasEdge(left, right)).toBe(model.hasEdge(left, right));
                }
                expect(new HashSet<>(owner.nodes()).equals(new HashSet<>(model.nodes))).toBeTrue();
                expect(new HashSet<>(owner.edges()).equals(new HashSet<>(model.edges))).toBeTrue();
            } catch (BootstrapAssertionError mismatch) {
                throw new BootstrapAssertionError("seed=0x" + Long.toHexString(seed) + " step=" + step
                        + " action-byte=0x" + Integer.toHexString(actionByte) + ": " + mismatch.getMessage());
            }
        }
    }

    private static List<String> drain(Iterator<String> iterator) {
        List<String> values = new ArrayList<>();
        iterator.forEachRemaining(values::add);
        return values;
    }

    private static List<Graph.WeightedEdge> drainEdges(Iterator<Graph.WeightedEdge> iterator) {
        List<Graph.WeightedEdge> values = new ArrayList<>();
        iterator.forEachRemaining(values::add);
        return values;
    }

    private static void await(CountDownLatch latch) {
        try {
            if (!latch.await(2, TimeUnit.SECONDS)) throw new AssertionError("bounded latch wait expired");
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            throw new AssertionError(interrupted);
        }
    }

    private static void require(boolean condition, String message) {
        if (!condition) throw new AssertionError(message);
    }

    private enum Kind { ADD, REMOVE, READ }

    private static class HistoryOp {
        private final Kind kind;
        private final String label;
        private int invoke;
        private int response;
        private Object result;

        private HistoryOp(Kind kind, String label) { this.kind = kind; this.label = label; }

        @Override public String toString() { return label + "[" + invoke + "," + response + "]=" + result; }
    }

    /** Independent node/edge model; it deliberately does not call Graph methods. */
    private static final class Model {
        private final List<String> nodes = new ArrayList<>();
        private final List<Graph.WeightedEdge> edges = new ArrayList<>();
        private final Map<String, Map<String, Object>> nodeProperties = new java.util.LinkedHashMap<>();

        private void ensureNode(String node) { if (!nodes.contains(node)) nodes.add(node); }
        private void addNode(String node) { ensureNode(node); }
        private void addEdge(String left, String right, double weight) {
            ensureNode(left); ensureNode(right);
            removeEdgeIfPresent(left, right);
            String first = left.compareTo(right) <= 0 ? left : right;
            String second = left.compareTo(right) <= 0 ? right : left;
            edges.add(new Graph.WeightedEdge(first, second, weight));
        }
        private boolean hasEdge(String left, String right) {
            return edges.stream().anyMatch(edge -> (edge.leftNode().equals(left) && edge.rightNode().equals(right))
                    || (edge.leftNode().equals(right) && edge.rightNode().equals(left)));
        }
        private void removeEdge(String left, String right) { removeEdgeIfPresent(left, right); }
        private void removeEdgeIfPresent(String left, String right) {
            edges.removeIf(edge -> (edge.leftNode().equals(left) && edge.rightNode().equals(right))
                    || (edge.leftNode().equals(right) && edge.rightNode().equals(left)));
        }
    }
}
