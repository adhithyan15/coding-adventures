#!/usr/bin/env bash
set -euo pipefail

package_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
repo_root="$(git -C "$package_dir" rev-parse --show-toplevel)"
repo_real="$(realpath "$repo_root")"
scratch="$(mktemp -d "${TMPDIR:-/tmp}/java-graph-concurrent-consumer.XXXXXX")"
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
for class_file in \
  com/codingadventures/graph/Graph.class \
  com/codingadventures/graph/ConcurrentGraph.class \
  com/codingadventures/graph/Traversals.class \
  com/codingadventures/graph/ShortestPaths.class \
  com/codingadventures/graph/MinimumSpanningForest.class; do
  jar tf "$staged_jar" | grep -Fxq "$class_file"
done

mkdir -p "$scratch/consumer" "$scratch/classes"
cat >"$scratch/consumer/Consumer.java" <<'EOF'
import com.codingadventures.graph.ConcurrentGraph;
import com.codingadventures.graph.Graph;
import com.codingadventures.graph.MinimumSpanningForestResult;
import com.codingadventures.graph.MinimumSpanningForest;
import com.codingadventures.graph.ShortestPathResult;
import com.codingadventures.graph.ShortestPaths;
import com.codingadventures.graph.Traversals;

import java.nio.file.Path;
import java.util.List;
import java.util.Map;

public final class Consumer {
    public static void main(String[] args) throws Exception {
        Path expected = Path.of(args[0]).toRealPath();
        provenance(expected, ConcurrentGraph.class);
        provenance(expected, Graph.class);
        provenance(expected, ShortestPaths.class);
        provenance(expected, ShortestPathResult.class);
        provenance(expected, MinimumSpanningForest.class);
        provenance(expected, MinimumSpanningForestResult.class);
        provenance(expected, Traversals.class);

        ConcurrentGraph owner = new ConcurrentGraph();
        owner.addEdge("a", "b", 0.0, Map.of("kind", "zero"));
        owner.addEdge("b", "c", Double.MAX_VALUE, Map.of("kind", "maximum"));
        owner.addEdge("c", "c", 1.0, Map.of("kind", "loop"));
        Graph copy = owner.snapshot();
        check(copy.edgeWeight("a", "b") == 0.0, "zero edge in detached snapshot");
        check(copy.edgeWeight("b", "c") == Double.MAX_VALUE, "maximum edge in detached snapshot");
        check("loop".equals(copy.edgeProperties("c", "c").get("kind")), "self-loop metadata copied");

        owner.removeEdge("a", "b");
        check(copy.hasEdge("a", "b"), "snapshot isolated from later removal");
        check(!owner.hasEdge("a", "b"), "owner mutation applied");
        check(owner.breadthFirst("a").equals(List.of("a")), "owner BFS uses detached graph view");
        ShortestPathResult path = owner.shortestPath("b", "c");
        check(path.status() == ShortestPathResult.Status.FINITE, "finite shortest path result");
        check(path.distance().orElseThrow() == Double.MAX_VALUE, "maximum finite shortest distance");
        MinimumSpanningForestResult forest = owner.minimumSpanningForest();
        check(forest.edges().size() == 1, "self-loop omitted from forest");
        check(forest.totalWeight().orElseThrow() == Double.MAX_VALUE, "maximum finite forest sum");

        System.out.println("PASS concurrent owner staged JAR " + expected);
    }

    private static void provenance(Path expected, Class<?> type) throws Exception {
        Path actual = Path.of(type.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        check(expected.equals(actual), type.getSimpleName() + " came from staged JAR");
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
