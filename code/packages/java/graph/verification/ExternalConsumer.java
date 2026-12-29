import com.codingadventures.graph.ConcurrentGraph;
import com.codingadventures.graph.Graph;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
public final class ExternalConsumer {
  public static void main(String[] args) {
    ConcurrentGraph owner = new ConcurrentGraph();
    ConcurrentGraph copy = owner.copyHandle();
    ArrayList<Object> nested = new ArrayList<>(List.of("before"));
    owner.addEdge("a", "b\0c", 0.0, Map.of("nested", nested));
    owner.addEdge("a\0b", "c", 2.0);
    nested.add("after");
    Graph snapshot = owner.snapshot();
    if (snapshot.edges().size() != 2) throw new AssertionError("edge identity");
    if (!snapshot.edgeProperties("a", "b\0c").get("nested").equals(List.of("before")))
      throw new AssertionError("nested alias");
    copy.addNode("later");
    if (!owner.hasNode("later") || snapshot.hasNode("later")) throw new AssertionError("copy/snapshot");
    if (!owner.breadthFirst("a").equals(List.of("a", "b\0c"))) throw new AssertionError("traversal");
    owner.setEdgeProperty("a", "b\0c", "weight", 3);
    if (owner.edgeWeight("a", "b\0c") != 3.0) throw new AssertionError("weight");
    System.out.println("strict external copied-JAR ConcurrentGraph consumer PASS");
  }
}
