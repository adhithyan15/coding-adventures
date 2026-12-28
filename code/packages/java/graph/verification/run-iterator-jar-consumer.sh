#!/usr/bin/env bash
set -euo pipefail

package_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
repo_root="$(git -C "$package_dir" rev-parse --show-toplevel)"
repo_real="$(realpath "$repo_root")"
scratch="$(mktemp -d "${TMPDIR:-/tmp}/java-graph-iterator-consumer.XXXXXX")"
scratch_real="$(realpath "$scratch")"
case "$scratch_real/" in
  "$repo_real/"*)
    echo "consumer scratch must be outside the checkout: $scratch_real" >&2
    rm -rf "$scratch"
    exit 1
    ;;
esac
trap 'rm -rf "$scratch"' EXIT

gradle_cmd="${GRADLE:-gradle}"
(
  cd "$package_dir"
  "$gradle_cmd" --no-daemon --no-build-cache jar
)

source_jar="$package_dir/gradle-build/libs/graph-0.1.0.jar"
staged_jar="$scratch/graph-0.1.0.jar"
test -f "$source_jar"
cp "$source_jar" "$staged_jar"
jar tf "$staged_jar" | grep -Fxq com/codingadventures/graph/Graph.class
jar tf "$staged_jar" | grep -Fxq com/codingadventures/graph/Traversals.class
jar tf "$staged_jar" | grep -Fxq com/codingadventures/graph/ShortestPaths.class
jar tf "$staged_jar" | grep -Fxq com/codingadventures/graph/ShortestPathResult.class
jar tf "$staged_jar" | grep -Fxq com/codingadventures/graph/MinimumSpanningForest.class
jar tf "$staged_jar" | grep -Fxq com/codingadventures/graph/MinimumSpanningForestResult.class

mkdir -p "$scratch/consumer" "$scratch/classes"
cat >"$scratch/consumer/Consumer.java" <<'EOF'
import com.codingadventures.graph.Graph;
import com.codingadventures.graph.NodeNotFoundError;
import com.codingadventures.graph.Traversals;
import com.codingadventures.graph.ShortestPaths;
import com.codingadventures.graph.ShortestPathResult;
import com.codingadventures.graph.MinimumSpanningForest;
import com.codingadventures.graph.MinimumSpanningForestResult;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;

public final class Consumer {
    public static void main(String[] args) throws Exception {
        Path expectedJar = Path.of(args[0]).toRealPath();
        Path actualGraphJar = Path.of(Graph.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        Path actualTraversalsJar = Path.of(Traversals.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        Path actualShortestPathsJar = Path.of(ShortestPaths.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        Path actualResultJar = Path.of(ShortestPathResult.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        Path actualForestJar = Path.of(MinimumSpanningForest.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        Path actualForestResultJar = Path.of(MinimumSpanningForestResult.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        check(expectedJar.equals(actualGraphJar), "Graph class came from staged JAR");
        check(expectedJar.equals(actualTraversalsJar), "Traversals class came from staged JAR");
        check(expectedJar.equals(actualShortestPathsJar), "ShortestPaths class came from staged JAR");
        check(expectedJar.equals(actualResultJar), "ShortestPathResult class came from staged JAR");
        check(expectedJar.equals(actualForestJar), "MinimumSpanningForest class came from staged JAR");
        check(expectedJar.equals(actualForestResultJar), "MinimumSpanningForestResult class came from staged JAR");

        Graph ingress = new Graph();
        ingress.addEdge("zero", "target", 0.0);
        ingress.addEdge("maximum", "target", Double.MAX_VALUE);
        check(ingress.edgeWeight("zero", "target") == 0.0, "zero weight accepted from staged JAR");
        check(ingress.edgeWeight("maximum", "target") == Double.MAX_VALUE, "maximum finite weight accepted from staged JAR");
        boolean invalidRejected = false;
        try {
            ingress.addEdge("unmutated-left", "unmutated-right", Double.NaN);
        } catch (IllegalArgumentException expected) {
            invalidRejected = true;
        }
        check(invalidRejected && !ingress.hasNode("unmutated-left"), "invalid weight rejected before node mutation");
        boolean updateRejected = false;
        try {
            ingress.setEdgeProperty("zero", "target", "weight", Double.POSITIVE_INFINITY);
        } catch (IllegalArgumentException expected) {
            updateRejected = true;
        }
        check(updateRejected && ingress.edgeWeight("zero", "target") == 0.0, "invalid property update leaves weight unchanged");

        Graph weighted = new Graph();
        weighted.addEdge("start", "middle", 1.0);
        weighted.addEdge("middle", "end", 1.0);
        weighted.addEdge("start", "end", Double.MAX_VALUE);
        ShortestPathResult route = ShortestPaths.shortestPath(weighted, "start", "end");
        check(route.status() == ShortestPathResult.Status.FINITE, "finite result status");
        check(route.path().equals(List.of("start", "middle", "end")), "minimum route from staged JAR");
        check(route.distance().orElseThrow() == 2.0, "finite route distance from staged JAR");

        Graph forestInput = new Graph();
        forestInput.addEdge("b", "c", 2.0);
        forestInput.addEdge("a", "b", 1.0);
        MinimumSpanningForestResult forest = MinimumSpanningForest.compute(forestInput);
        check(forest.edges().size() == 2 && forest.componentCount() == 1, "minimum spanning tree from staged JAR");
        check(forest.totalWeight().orElseThrow() == 3.0, "minimum spanning total from staged JAR");

        Graph graph = new Graph();
        graph.addEdge("A", "B");
        graph.addEdge("A", "A");
        graph.addEdge("B", "C");
        graph.addEdge("A", "C");
        check(Traversals.breadthFirst(graph, "A").equals(drain(Traversals.breadthFirstIterator(graph, "A"))), "BFS eager parity");
        check(Traversals.depthFirst(graph, "A").equals(drain(Traversals.depthFirstIterator(graph, "A"))), "DFS eager parity");

        Iterator<String> bfs = Traversals.breadthFirstIterator(graph, "A");
        check(bfs.next().equals("A"), "first BFS value");
        graph.addEdge("A", "D");
        check(bfs.hasNext(), "deferred BFS expansion");
        graph.addEdge("A", "E");
        check(bfs.next().equals("B"), "BFS insertion order");
        check(bfs.next().equals("C"), "remaining cycle node");
        check(bfs.next().equals("D"), "mutation before expansion observed");
        check(!bfs.hasNext(), "mutation after expansion is not retroactive");

        Graph remove = new Graph();
        remove.addEdge("A", "B");
        remove.addEdge("A", "C");
        Iterator<String> queued = Traversals.breadthFirstIterator(remove, "A");
        check(queued.next().equals("A"), "queued test start");
        check(queued.hasNext(), "cache first queued node");
        remove.removeNode("B");
        check(queued.next().equals("C"), "removed cached node skipped");

        Iterator<String> removedStart = Traversals.depthFirstIterator(remove, "A");
        remove.removeNode("A");
        check(!removedStart.hasNext(), "removed start skipped before first value");
        boolean missingThrows = false;
        try {
            Traversals.breadthFirstIterator(remove, "missing");
        } catch (NodeNotFoundError expected) {
            missingThrows = true;
        }
        check(missingThrows, "factory validates missing start immediately");

        System.out.println("PASS staged JAR consumer " + actualGraphJar);
    }

    private static List<String> drain(Iterator<String> iterator) {
        ArrayList<String> result = new ArrayList<>();
        iterator.forEachRemaining(result::add);
        return result;
    }

    private static void check(boolean condition, String label) {
        if (!condition) throw new AssertionError(label);
    }
}
EOF

(
  cd "$scratch/consumer"
  javac --release 21 -cp "$staged_jar" -d "$scratch/classes" Consumer.java
  java -cp "$staged_jar:$scratch/classes" Consumer "$staged_jar"
)
