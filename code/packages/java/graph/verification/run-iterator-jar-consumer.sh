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

mkdir -p "$scratch/consumer" "$scratch/classes"
cat >"$scratch/consumer/Consumer.java" <<'EOF'
import com.codingadventures.graph.Graph;
import com.codingadventures.graph.NodeNotFoundError;
import com.codingadventures.graph.Traversals;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;

public final class Consumer {
    public static void main(String[] args) throws Exception {
        Path expectedJar = Path.of(args[0]).toRealPath();
        Path actualGraphJar = Path.of(Graph.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        Path actualTraversalsJar = Path.of(Traversals.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        check(expectedJar.equals(actualGraphJar), "Graph class came from staged JAR");
        check(expectedJar.equals(actualTraversalsJar), "Traversals class came from staged JAR");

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
