package com.codingadventures.graph;

import com.codingadventures.testbootstrap.l0.Suite;
import java.math.BigDecimal;
import java.util.AbstractMap;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.SplittableRandom;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.CyclicBarrier;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;

/** Independent model and actual-thread checks for the opt-in graph owner. */
final class ConcurrentGraphTest {
    private static final String[] LABELS = {"", "a\0b", "b\0c", "c"};

    private ConcurrentGraphTest() {}

    static void register(Suite suite) {
        GraphTest.test(suite, "concurrentOwnerCopiesAndSnapshotsDetach", ConcurrentGraphTest::copiesAndSnapshotsDetach);
        GraphTest.test(suite, "concurrentOwnerErrorAndWeightContract", ConcurrentGraphTest::errorsAndWeights);
        GraphTest.test(suite, "concurrentOwnerRemovalsReturnOwnedResults", ConcurrentGraphTest::removalsReturnOwnedResults);
        GraphTest.test(suite, "concurrentOwnerFailedCandidateStaysPrivate", ConcurrentGraphTest::failedCandidateStaysPrivate);
        GraphTest.test(suite, "concurrentOwnerInputCallbacksPrecedeMonitor", ConcurrentGraphTest::inputCallbacksPrecedeMonitor);
        GraphTest.test(suite, "concurrentOwnerSeededModelHistories", ConcurrentGraphTest::seededModelHistories);
        GraphTest.test(suite, "concurrentOwnerByteCorpusReplay", ConcurrentGraphTest::byteCorpusReplay);
        GraphTest.test(suite, "concurrentOwnerThreadHistories", ConcurrentGraphTest::threadHistories);
        GraphTest.test(suite, "concurrentOwnerStaggeredPrecedenceAndImpossibleControl",
                ConcurrentGraphTest::staggeredPrecedenceAndImpossibleControl);
    }

    private static void check(boolean condition, String message) {
        if (!condition) {
            throw new AssertionError(message);
        }
    }

    private static void throwsType(Runnable action, Class<? extends Throwable> expected) {
        try {
            action.run();
        } catch (Throwable found) {
            if (expected.isInstance(found)) {
                return;
            }
            throw new AssertionError("expected " + expected.getSimpleName() + ", got " + found, found);
        }
        throw new AssertionError("expected " + expected.getSimpleName());
    }

    private static void copiesAndSnapshotsDetach() {
        ConcurrentGraph owner = new ConcurrentGraph();
        ConcurrentGraph other = owner.copyHandle();
        List<Object> mutable = new ArrayList<>(List.of("before"));
        owner.setGraphProperty("graph", Map.of("nested", mutable));
        owner.addNode("a", Map.of("node", mutable));
        owner.addEdge("a", "b", 0.0, Map.of("edge", mutable));
        mutable.add("after");
        Graph before = owner.snapshot();
        check(before.graphProperties().equals(Map.of("graph", Map.of("nested", List.of("before")))), "graph value alias");
        check(before.nodeProperties("a").get("node").equals(List.of("before")), "node value alias");
        check(before.edgeProperties("a", "b").get("edge").equals(List.of("before")), "edge value alias");
        throwsType(() -> ((List<Object>) before.nodeProperties("a").get("node")).add("bad"),
                UnsupportedOperationException.class);
        other.addEdge("a\0b", "c", 2.0);
        other.setGraphProperty("new", 1);
        check(owner.hasEdge("a\0b", "c") && owner.edges().size() == 2, "copied handle missed write");
        check(!before.hasEdge("a\0b", "c") && !before.graphProperties().containsKey("new"),
                "snapshot changed after owner write");
        before.addNode("detached");
        before.setGraphProperty("local", 9);
        check(!owner.hasNode("detached") && !owner.graphProperties().containsKey("local"),
                "snapshot write reached owner");
        check(owner.breadthFirst("a").equals(List.of("a", "b")), "BFS snapshot traversal");
        check(owner.depthFirst("a").equals(List.of("a", "b")), "DFS snapshot traversal");
        check(owner.connectedComponents().size() == 2 && !owner.isConnected(), "component snapshot traversal");
    }

    private static void errorsAndWeights() {
        ConcurrentGraph owner = new ConcurrentGraph();
        throwsType(() -> owner.addNode(null, Map.of("x", new StringBuilder("bad"))),
                IllegalArgumentException.class);
        throwsType(() -> owner.addEdge(null, "x", 1.0), IllegalArgumentException.class);
        throwsType(() -> owner.setNodeProperty("missing", "x", new StringBuilder("bad")),
                IllegalArgumentException.class);
        throwsType(() -> owner.setNodeProperty("missing", "x", List.of(1)), NodeNotFoundError.class);
        throwsType(() -> owner.setEdgeProperty("missing", "edge", "weight", null),
                IllegalArgumentException.class);
        throwsType(() -> owner.setEdgeProperty("missing", "edge", "x", "valid"),
                EdgeNotFoundError.class);
        List<Object> cycle = new ArrayList<>();
        cycle.add(cycle);
        throwsType(() -> owner.addEdge("implicit-a", "implicit-b", 1.0, Map.of("bad", cycle)),
                IllegalArgumentException.class);
        check(owner.size() == 0, "invalid ingress changed topology");
        owner.addNode("self", null);
        owner.addEdge("self", "self", Double.NaN, null);
        check(Double.isNaN(owner.edgeWeight("self", "self")), "NaN weight lost");
        owner.setEdgeProperty("self", "self", "weight", new BigDecimal("3.25"));
        check(owner.edgeWeight("self", "self") == 3.25, "BigDecimal weight conversion");
        owner.setEdgeProperty("self", "self", "weight", Double.POSITIVE_INFINITY);
        check(Double.isInfinite(owner.edgeWeight("self", "self")), "infinite weight lost");
        throwsType(() -> owner.setEdgeProperty("self", "self", "weight",
                new java.util.concurrent.atomic.AtomicInteger(1)), IllegalArgumentException.class);
        check(Double.isInfinite(owner.edgeWeight("self", "self")), "rejected weight changed graph");
        owner.removeEdgeProperty("self", "self", "weight");
        check(owner.edgeWeight("self", "self") == 1.0, "weight removal reset");
        throwsType(() -> owner.neighbors(null), IllegalArgumentException.class);
        throwsType(() -> owner.removeNode("absent"), NodeNotFoundError.class);
    }

    private static void removalsReturnOwnedResults() {
        ConcurrentGraph owner = new ConcurrentGraph();
        ConcurrentGraph copy = owner.copyHandle();
        owner.setGraphProperty("x", 1);
        owner.addNode("a", Map.of("x", 2));
        owner.addEdge("a", "b", 4.0, Map.of("x", 3));
        List<String> oldNeighbors = owner.neighbors("a");
        List<Graph.WeightedEdge> oldEdges = owner.edges();
        check(owner.hasEdge("a", "b") && owner.edgeWeight("a", "b") == 4.0, "edge read");
        copy.removeGraphProperty("x");
        copy.removeNodeProperty("a", "x");
        copy.removeEdgeProperty("a", "b", "x");
        check(owner.graphProperties().isEmpty(), "graph removal");
        check(owner.nodeProperties("a").isEmpty(), "node removal");
        check(!owner.edgeProperties("a", "b").containsKey("x"), "edge property removal");
        owner.removeEdge("a", "b");
        check(!copy.hasEdge("a", "b"), "edge removal not shared");
        check(oldNeighbors.equals(List.of("b")) && oldEdges.size() == 1, "owned result changed");
        owner.addEdge("a", "b", 5.0);
        owner.removeNode("a");
        check(!copy.hasNode("a") && !copy.hasEdge("a", "b") && copy.hasNode("b"),
                "node removal did not clean incident edge");
    }

    private static void failedCandidateStaysPrivate() {
        ConcurrentGraph owner = new ConcurrentGraph();
        owner.addNode("before");
        Graph earlier = owner.snapshot();
        throwsType(owner::failAfterCandidateMutationForTest, IllegalStateException.class);
        check(owner.nodes().equals(List.of("before")), "failed candidate changed nodes");
        check(owner.graphProperties().isEmpty(), "failed candidate published property");
        check(earlier.nodes().equals(List.of("before")), "failed candidate changed old snapshot");
    }

    private static void inputCallbacksPrecedeMonitor() throws Exception {
        ConcurrentGraph owner = new ConcurrentGraph();
        owner.addNode("ready");
        CountDownLatch ready = new CountDownLatch(1);
        CountDownLatch go = new CountDownLatch(1);
        CountDownLatch done = new CountDownLatch(1);
        Thread reader = new Thread(() -> {
            ready.countDown();
            try {
                if (!go.await(5, TimeUnit.SECONDS)) return;
                check(owner.hasNode("ready"), "reader saw missing node");
                done.countDown();
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        });
        reader.start();
        check(ready.await(2, TimeUnit.SECONDS), "reader did not reach ready gate");
        Map<String, Object> callbackMap = new AbstractMap<>() {
            @Override public Set<Entry<String, Object>> entrySet() {
                go.countDown();
                try {
                    check(done.await(2, TimeUnit.SECONDS), "input iterator ran under owner monitor");
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    throw new AssertionError(e);
                }
                return Set.of(Map.entry("x", List.of(1)));
            }
        };
        owner.addNode("callback", callbackMap);
        reader.join(2_000);
        check(!reader.isAlive() && owner.nodeProperties("callback").containsKey("x"), "callback read did not finish");

        // This independent lock-held harness proves the timeout control would
        // detect a worker blocked by a monitor. It does not touch owner state.
        Object gate = new Object();
        CountDownLatch blockedReady = new CountDownLatch(1);
        CountDownLatch blockedGo = new CountDownLatch(1);
        CountDownLatch aboutToLock = new CountDownLatch(1);
        CountDownLatch blockedDone = new CountDownLatch(1);
        Thread blocked = new Thread(() -> {
            blockedReady.countDown();
            try {
                if (!blockedGo.await(5, TimeUnit.SECONDS)) return;
                aboutToLock.countDown();
                synchronized (gate) {
                    blockedDone.countDown();
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        });
        blocked.start();
        check(blockedReady.await(2, TimeUnit.SECONDS), "negative worker not ready");
        synchronized (gate) {
            blockedGo.countDown();
            check(aboutToLock.await(2, TimeUnit.SECONDS), "negative worker did not approach lock");
            check(!blockedDone.await(100, TimeUnit.MILLISECONDS), "lock-held negative did not block");
        }
        blocked.join(2_000);
        check(!blocked.isAlive() && blockedDone.getCount() == 0, "negative worker did not recover");
    }

    private record Pair(String left, String right) {
        static Pair of(String a, String b) {
            return a.compareTo(b) <= 0 ? new Pair(a, b) : new Pair(b, a);
        }
    }

    private static final class Model {
        private final Set<String> nodes = new LinkedHashSet<>();
        private final Map<String, Map<String, Object>> nodeProperties = new LinkedHashMap<>();
        private final Map<String, Object> graphProperties = new LinkedHashMap<>();
        private final Map<Pair, Double> weights = new LinkedHashMap<>();
        private final Map<Pair, Map<String, Object>> edgeProperties = new LinkedHashMap<>();

        void addNode(String node, Map<String, Object> properties) {
            nodes.add(node);
            nodeProperties.computeIfAbsent(node, ignored -> new LinkedHashMap<>()).putAll(properties);
        }

        boolean removeNode(String node) {
            if (!nodes.remove(node)) return false;
            nodeProperties.remove(node);
            weights.keySet().removeIf(pair -> pair.left.equals(node) || pair.right.equals(node));
            edgeProperties.keySet().removeIf(pair -> pair.left.equals(node) || pair.right.equals(node));
            return true;
        }

        void addEdge(String left, String right, double weight, Map<String, Object> properties) {
            addNode(left, Map.of());
            addNode(right, Map.of());
            Pair pair = Pair.of(left, right);
            weights.put(pair, weight);
            edgeProperties.computeIfAbsent(pair, ignored -> new LinkedHashMap<>()).putAll(properties);
        }

        boolean removeEdge(String left, String right) {
            Pair pair = Pair.of(left, right);
            if (weights.remove(pair) == null) return false;
            edgeProperties.remove(pair);
            return true;
        }

        void checkAgainst(ConcurrentGraph owner) {
            Graph snapshot = owner.snapshot();
            check(snapshot.nodes().equals(List.copyOf(nodes)), "model node order");
            check(snapshot.graphProperties().equals(graphProperties), "model graph properties");
            for (String node : nodes) {
                check(snapshot.nodeProperties(node).equals(nodeProperties.get(node)), "model node properties " + node);
            }
            Map<Pair, Double> observed = new LinkedHashMap<>();
            for (Graph.WeightedEdge edge : snapshot.edges()) {
                observed.put(Pair.of(edge.leftNode(), edge.rightNode()), edge.weight());
            }
            check(observed.equals(weights), "model edge weights " + observed + " vs " + weights);
            for (Pair pair : weights.keySet()) {
                Map<String, Object> expected = new LinkedHashMap<>(edgeProperties.get(pair));
                expected.put("weight", weights.get(pair));
                check(snapshot.edgeProperties(pair.left, pair.right).equals(expected),
                        "model edge properties " + pair);
            }
        }
    }

    private static void seededModelHistories() {
        for (int seed = 0; seed < 128; seed++) {
            SplittableRandom random = new SplittableRandom(0x4454303047L + seed);
            byte[] actions = new byte[64];
            for (int i = 0; i < actions.length; i++) actions[i] = (byte) random.nextInt(256);
            replay(seed, actions);
        }
    }

    private static void byteCorpusReplay() {
        for (int seed = 0; seed < 256; seed++) {
            byte[] actions = new byte[64];
            for (int i = 0; i < actions.length; i++) {
                actions[i] = (byte) ((seed * 37 + i * 53 + (i * seed >>> 3)) & 0xff);
            }
            replay(10_000 + seed, actions);
        }
    }

    private static void replay(int seed, byte[] actions) {
        ConcurrentGraph owner = new ConcurrentGraph();
        Model model = new Model();
        try {
            for (int step = 0; step < actions.length; step++) {
                final int actionStep = step;
                int code = Byte.toUnsignedInt(actions[step]);
                String left = LABELS[(code >>> 3) & 3];
                String right = LABELS[(code >>> 5) & 3];
                switch (code & 7) {
                    case 0 -> {
                        Map<String, Object> property = Map.of("step", List.of(step));
                        owner.addNode(left, property);
                        model.addNode(left, property);
                    }
                    case 1 -> {
                        boolean present = model.removeNode(left);
                        if (present) owner.removeNode(left);
                        else throwsType(() -> owner.removeNode(left), NodeNotFoundError.class);
                    }
                    case 2 -> {
                        Map<String, Object> property = Map.of("step", step);
                        owner.addEdge(left, right, step % 7, property);
                        model.addEdge(left, right, step % 7, property);
                    }
                    case 3 -> {
                        boolean present = model.removeEdge(left, right);
                        if (present) owner.removeEdge(left, right);
                        else throwsType(() -> owner.removeEdge(left, right), EdgeNotFoundError.class);
                    }
                    case 4 -> {
                        owner.setGraphProperty("step", List.of(step));
                        model.graphProperties.put("step", List.of(step));
                    }
                    case 5 -> {
                        if (model.nodes.contains(left)) {
                            owner.setNodeProperty(left, "step", step);
                            model.nodeProperties.get(left).put("step", step);
                        } else throwsType(() -> owner.setNodeProperty(left, "step", actionStep), NodeNotFoundError.class);
                    }
                    case 6 -> {
                        Pair pair = Pair.of(left, right);
                        if (model.weights.containsKey(pair)) {
                            owner.setEdgeProperty(left, right, "step", step);
                            model.edgeProperties.get(pair).put("step", step);
                        } else throwsType(() -> owner.setEdgeProperty(left, right, "step", actionStep), EdgeNotFoundError.class);
                    }
                    default -> check(owner.hasNode(left) == model.nodes.contains(left), "model hasNode");
                }
                model.checkAgainst(owner);
            }
        } catch (AssertionError error) {
            throw new AssertionError("replay seed=" + seed + " actions=" + Arrays.toString(actions), error);
        }
    }

    private record TimedOp(int kind, long start, long end, String result) {}

    private static TimedOp performed(ConcurrentGraph owner, int kind, AtomicLong clock) {
        long start = clock.incrementAndGet();
        String result;
        try {
            switch (kind) {
                case 0 -> { owner.addNode("a"); result = "ok"; }
                case 1 -> { owner.removeNode("a"); result = "ok"; }
                case 2 -> result = Boolean.toString(owner.hasNode("a"));
                case 3 -> { owner.addNode("b"); result = "ok"; }
                default -> throw new AssertionError("unknown operation");
            }
        } catch (NodeNotFoundError missing) {
            result = "missing";
        }
        return new TimedOp(kind, start, clock.incrementAndGet(), result);
    }

    private static boolean accepts(List<TimedOp> history, Set<String> finalNodes) {
        return search(history, finalNodes, new boolean[history.size()], new HashSet<>(), 0);
    }

    private static boolean search(List<TimedOp> history, Set<String> finalNodes,
            boolean[] used, Set<String> state, int depth) {
        if (depth == history.size()) return state.equals(finalNodes);
        for (int i = 0; i < history.size(); i++) {
            if (used[i]) continue;
            TimedOp op = history.get(i);
            boolean blocked = false;
            for (int j = 0; j < history.size(); j++) {
                if (!used[j] && j != i && history.get(j).end < op.start) blocked = true;
            }
            if (blocked) continue;
            Set<String> next = new HashSet<>(state);
            String expected = switch (op.kind) {
                case 0 -> { next.add("a"); yield "ok"; }
                case 1 -> next.remove("a") ? "ok" : "missing";
                case 2 -> Boolean.toString(next.contains("a"));
                case 3 -> { next.add("b"); yield "ok"; }
                default -> throw new AssertionError("unknown operation");
            };
            if (!expected.equals(op.result)) continue;
            used[i] = true;
            if (search(history, finalNodes, used, next, depth + 1)) return true;
            used[i] = false;
        }
        return false;
    }

    private static void threadHistories() throws Exception {
        for (int seed = 0; seed < 128; seed++) {
            ConcurrentGraph owner = new ConcurrentGraph();
            ConcurrentGraph[] handles = {owner, owner.copyHandle(), owner.copyHandle(), owner.copyHandle()};
            AtomicLong clock = new AtomicLong();
            CyclicBarrier start = new CyclicBarrier(5);
            TimedOp[] observed = new TimedOp[4];
            Throwable[] failures = new Throwable[4];
            Thread[] workers = new Thread[4];
            for (int i = 0; i < workers.length; i++) {
                final int index = i;
                workers[i] = new Thread(() -> {
                    try {
                        start.await(2, TimeUnit.SECONDS);
                        observed[index] = performed(handles[index], index, clock);
                    } catch (Throwable failure) {
                        failures[index] = failure;
                    }
                });
                workers[i].start();
            }
            start.await(2, TimeUnit.SECONDS); // all four workers have reached this barrier
            for (Thread worker : workers) {
                worker.join(2_000);
                check(!worker.isAlive(), "thread history worker timed out seed=" + seed);
            }
            for (Throwable failure : failures) check(failure == null, "thread worker failed seed=" + seed + " " + failure);
            List<TimedOp> history = List.of(observed);
            check(accepts(history, Set.copyOf(owner.nodes())), "nonlinearizable seed=" + seed + " " + history);
        }
    }

    private static void staggeredPrecedenceAndImpossibleControl() throws Exception {
        ConcurrentGraph owner = new ConcurrentGraph();
        AtomicLong clock = new AtomicLong();
        TimedOp[] observed = new TimedOp[2];
        Thread first = new Thread(() -> observed[0] = performed(owner, 0, clock));
        first.start();
        first.join(2_000);
        check(!first.isAlive(), "staggered add timed out");
        Thread second = new Thread(() -> observed[1] = performed(owner.copyHandle(), 2, clock));
        second.start();
        second.join(2_000);
        check(!second.isAlive(), "staggered read timed out");
        check(observed[0].end < observed[1].start, "real-time precedence absent");
        check(accepts(List.of(observed), Set.of("a")), "staggered history rejected");
        TimedOp impossible = new TimedOp(2, observed[1].start, observed[1].end, "false");
        check(!accepts(List.of(observed[0], impossible), Set.of("a")), "impossible history accepted");
        Map<String, Object> independent = Map.of("nested", List.of("old"));
        List<Object> mutable = new ArrayList<>(List.of("old"));
        Map<String, Object> shallowMutant = new LinkedHashMap<>(Map.of("nested", mutable));
        mutable.add("changed");
        check(!shallowMutant.equals(independent), "shallow alias mutant escaped negative control");
        check(!accepts(List.of(new TimedOp(0, 1, 2, "ok")), Set.of()), "skipped-write mutant accepted");
    }
}
