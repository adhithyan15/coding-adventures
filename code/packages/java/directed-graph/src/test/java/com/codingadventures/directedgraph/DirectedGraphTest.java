package com.codingadventures.directedgraph;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Set;

public final class DirectedGraphTest {

    private DirectedGraphTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "topologicalSortOrdersDag", DirectedGraphTest::topologicalSortOrdersDag);
        add(suite, "detectsCycles", DirectedGraphTest::detectsCycles);
        add(suite, "computesTransitiveClosure", DirectedGraphTest::computesTransitiveClosure);
        add(suite, "labeledGraphFiltersByLabel", DirectedGraphTest::labeledGraphFiltersByLabel);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Body body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Exception e) {
                return Verdict.fail(FailureIds.PANIC, e.toString());
            }
        });
    }

    static void topologicalSortOrdersDag() throws Exception {
        Graph graph = new Graph();
        graph.addEdge("compile", "link");
        graph.addEdge("link", "package");

        expect(graph.topologicalSort()).toBe(List.of("compile", "link", "package"));
    }

    static void detectsCycles() throws Exception {
        Graph graph = new Graph();
        graph.addEdge("A", "B");
        graph.addEdge("B", "C");
        graph.addEdge("C", "A");

        expectThrown(graph::topologicalSort).toThrow(CycleError.class);
    }

    static void computesTransitiveClosure() throws Exception {
        Graph graph = new Graph();
        graph.addEdge("A", "B");
        graph.addEdge("B", "C");
        graph.addEdge("A", "D");

        expect(graph.transitiveClosure("A")).toBe(Set.of("B", "C", "D"));
    }

    static void labeledGraphFiltersByLabel() throws Exception {
        LabeledDirectedGraph graph = new LabeledDirectedGraph();
        graph.addEdge("locked", "unlocked", "coin");
        graph.addEdge("locked", "locked", "push");

        expect(graph.hasEdge("locked", "unlocked", "coin")).toBeTrue();
        expect(graph.successors("locked", "coin")).toBe(List.of("unlocked"));
        expect(graph.labels("locked", "locked")).toBe(Set.of("push"));
    }
}
