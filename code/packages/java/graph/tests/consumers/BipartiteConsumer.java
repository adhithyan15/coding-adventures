import com.codingadventures.graph.Bipartite;
import com.codingadventures.graph.Graph;
import java.nio.file.Path;

public final class BipartiteConsumer {
    private BipartiteConsumer() {}

    private static void check(boolean condition, String label) {
        if (!condition) {
            throw new AssertionError(label);
        }
    }

    public static void main(String[] args) throws Exception {
        Path loaded = Path.of(Bipartite.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        check(loaded.equals(Path.of(args[0]).toRealPath()), "utility did not load from copied JAR");
        Graph graph = new Graph();
        check(Bipartite.isBipartite(graph), "empty graph");
        graph.addNode("isolated");
        graph.addEdge("", "é", 0.0);
        graph.addEdge("é", "A", 1.0);
        check(Bipartite.isBipartite(graph), "zero-weight path with isolate");
        graph.addEdge("A", "", 0.0);
        check(!Bipartite.isBipartite(graph), "odd triangle");
        graph.removeEdge("A", "");
        check(Bipartite.isBipartite(graph), "triangle edge removed");
        graph.addEdge("isolated", "isolated", 0.0);
        check(!Bipartite.isBipartite(graph), "self-loop");
        graph.removeEdge("isolated", "isolated");
        check(Bipartite.isBipartite(graph), "self-loop removed");
        System.out.println("copied Java graph JAR bipartite consumer PASS");
    }
}
