import assert from "node:assert/strict";
import { describe, test as it } from "node:test";
import { isDeepStrictEqual } from "node:util";
import {
  bfs,
  connectedComponents,
  dfs,
  Graph,
  GraphRepr,
  hasCycle,
  isConnected,
  minimumSpanningTree,
  shortestPath,
} from "../src/index.js";

const representations = [
  GraphRepr.ADJACENCY_LIST,
  GraphRepr.ADJACENCY_MATRIX,
] as const;

function makeGraph(repr: GraphRepr): Graph<string> {
  const graph = new Graph<string>(repr);
  graph.addEdge("London", "Paris", 300);
  graph.addEdge("London", "Amsterdam", 520);
  graph.addEdge("Paris", "Berlin", 878);
  graph.addEdge("Amsterdam", "Berlin", 655);
  graph.addEdge("Amsterdam", "Brussels", 180);
  return graph;
}

function makeTriangle(repr: GraphRepr): Graph<string> {
  const graph = new Graph<string>(repr);
  graph.addEdge("A", "B");
  graph.addEdge("B", "C");
  graph.addEdge("C", "A");
  return graph;
}

function makePath(repr: GraphRepr): Graph<string> {
  const graph = new Graph<string>(repr);
  graph.addEdge("A", "B");
  graph.addEdge("B", "C");
  return graph;
}

type OracleEdge = readonly [number, number, number];

function isSpanningTree(vertices: readonly number[], edges: readonly OracleEdge[]): boolean {
  if (edges.length !== vertices.length - 1) return false;
  const parent = new Map(vertices.map((vertex) => [vertex, vertex]));
  const find = (vertex: number): number => {
    let root = vertex;
    while (parent.get(root) !== root) root = parent.get(root)!;
    while (parent.get(vertex) !== vertex) {
      const next = parent.get(vertex)!;
      parent.set(vertex, root);
      vertex = next;
    }
    return root;
  };

  for (const [left, right] of edges) {
    const leftRoot = find(left);
    const rightRoot = find(right);
    if (leftRoot === rightRoot) return false;
    parent.set(leftRoot, rightRoot);
  }
  return vertices.every((vertex) => find(vertex) === find(vertices[0]));
}

function minimumTreeWeightOracle(
  vertices: readonly number[],
  edges: readonly OracleEdge[]
): number {
  let minimum = Number.POSITIVE_INFINITY;
  for (let mask = 0; mask < 1 << edges.length; mask++) {
    let count = 0;
    for (let bits = mask; bits !== 0; bits &= bits - 1) count++;
    if (count !== vertices.length - 1) continue;
    const candidate = edges.filter((_, index) => (mask & (1 << index)) !== 0);
    if (isSpanningTree(vertices, candidate)) {
      const total = candidate.reduce((sum, [, , weight]) => sum + weight, 0);
      minimum = Math.min(minimum, total);
    }
  }
  return minimum;
}

function isMinimumTree(
  vertices: readonly number[],
  edges: readonly OracleEdge[],
  candidate: readonly OracleEdge[]
): boolean {
  return (
    isSpanningTree(vertices, candidate) &&
    candidate.reduce((sum, [, , weight]) => sum + weight, 0) ===
      minimumTreeWeightOracle(vertices, edges)
  );
}

describe("construction", () => {
  it("defaults to adjacency list", () => {
    assert.equal(new Graph<string>().repr, GraphRepr.ADJACENCY_LIST);
  });

  for (const repr of representations) {
    it(`tracks empty state for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      assert.equal(graph.size, 0);
      assert.deepEqual(graph.nodes(), new Set());
    });
  }
});

describe("node operations", () => {
  for (const repr of representations) {
    it(`adds and removes nodes for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addNode("A");
      graph.addNode("B");
      assert.equal(graph.hasNode("A"), true);
      assert.equal(graph.size, 2);

      graph.removeNode("A");
      assert.equal(graph.hasNode("A"), false);
      assert.equal(graph.hasNode("B"), true);
      assert.equal(graph.size, 1);
    });

    it(`removing a missing node throws for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      assert.throws(() => graph.removeNode("missing"), /Node not found/);
    });
  }
});

describe("edge operations", () => {
  for (const repr of representations) {
    it(`creates undirected edges for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B", 2.5);
      assert.equal(graph.hasEdge("A", "B"), true);
      assert.equal(graph.hasEdge("B", "A"), true);
      assert.equal(graph.edgeWeight("A", "B"), 2.5);
      assert.equal(graph.edgeWeight("B", "A"), 2.5);
    });

    it(`keeps a self-loop visible as a neighbor for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "A");
      assert.equal(graph.hasEdge("A", "A"), true);
      assert.deepEqual(graph.neighbors("A"), new Set(["A"]));
    });

    it(`removes edges without deleting nodes for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B");
      graph.removeEdge("A", "B");
      assert.equal(graph.hasNode("A"), true);
      assert.equal(graph.hasNode("B"), true);
      assert.equal(graph.hasEdge("A", "B"), false);
    });

    it(`deduplicates edges() for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B", 1);
      graph.addEdge("B", "C", 2);
      assert.equal(graph.edges().length, 2);
    });
  }
});

describe("object node identity", () => {
  type ObjectLabel = { readonly label: string };
  type ModelEdge = { readonly left: number; readonly right: number; readonly weight: number };

  const sameShapeNodes = (count: number): ObjectLabel[] =>
    Array.from({ length: count }, () => ({ label: "same-json-label" }));

  const modelOutput = (
    nodes: ObjectLabel[],
    edges: ModelEdge[],
    reverseNodeOrder: boolean
  ): Array<readonly [ObjectLabel, ObjectLabel, number]> => {
    const registrationOrder = reverseNodeOrder
      ? Array.from({ length: nodes.length }, (_, index) => nodes.length - index - 1)
      : Array.from({ length: nodes.length }, (_, index) => index);
    const rank = new Map(registrationOrder.map((nodeIndex, orderIndex) => [nodeIndex, orderIndex]));
    return edges
      .map(({ left, right, weight }) =>
        rank.get(left)! < rank.get(right)!
          ? [nodes[left], nodes[right], weight] as const
          : [nodes[right], nodes[left], weight] as const
      )
      .sort((left, right) => left[2] - right[2]);
  };

  const assertIdentityEdges = (
    actual: Array<readonly [ObjectLabel, ObjectLabel, number]>,
    expected: Array<readonly [ObjectLabel, ObjectLabel, number]>,
    context: string
  ): void => {
    assert.equal(actual.length, expected.length, `${context}: edge count`);
    for (let index = 0; index < expected.length; index++) {
      assert.strictEqual(actual[index][0], expected[index][0], `${context}: edge ${index} left identity`);
      assert.strictEqual(actual[index][1], expected[index][1], `${context}: edge ${index} right identity`);
      assert.equal(actual[index][2], expected[index][2], `${context}: edge ${index} weight`);
    }
  };

  const buildModelGraph = (
    repr: GraphRepr,
    nodes: ObjectLabel[],
    edges: ModelEdge[],
    reverseNodeOrder: boolean,
    reverseEdgeOrder: boolean
  ): Graph<ObjectLabel> => {
    const graph = new Graph<ObjectLabel>(repr);
    const orderedNodes = reverseNodeOrder ? [...nodes].reverse() : nodes;
    for (const node of orderedNodes) graph.addNode(node);
    const orderedEdges = reverseEdgeOrder ? [...edges].reverse() : edges;
    for (const edge of orderedEdges) {
      graph.addEdge(nodes[edge.left], nodes[edge.right], edge.weight);
    }
    return graph;
  };

  it("keeps equal-JSON object labels distinct in edge enumeration", () => {
    const first = { label: "same-json-label" };
    const root = { label: "same-json-label" };
    const second = { label: "same-json-label" };
    assert.notStrictEqual(first, second);
    assert.equal(JSON.stringify(first), JSON.stringify(second));

    const outputs: Array<ReturnType<Graph<ObjectLabel>["edges"]>> = [];
    for (const repr of representations) {
      const graph = new Graph<ObjectLabel>(repr);
      graph.addEdge(first, root, 3, { role: "first-branch" });
      graph.addEdge(second, root, 4, { role: "second-branch" });
      graph.addEdge(first, first, 5, { role: "first-loop" });
      graph.addEdge(second, second, 6, { role: "second-loop" });

      const expected = [
        [first, root, 3],
        [root, second, 4],
        [first, first, 5],
        [second, second, 6],
      ] as const;
      assertIdentityEdges(graph.edges(), [...expected], `representation=${repr}`);
      outputs.push(graph.edges());
    }

    assertIdentityEdges(outputs[0], outputs[1], "representation parity");
  });

  it("keeps equal-JSON object edge-property bags distinct", () => {
    const first = { label: "same-json-label" };
    const root = { label: "same-json-label" };
    const second = { label: "same-json-label" };

    for (const repr of representations) {
      const graph = new Graph<ObjectLabel>(repr);
      graph.addEdge(first, root, 3, { role: "first-branch" });
      graph.addEdge(second, root, 4, { role: "second-branch" });
      graph.addEdge(first, first, 5, { role: "first-loop" });
      graph.addEdge(second, second, 6, { role: "second-loop" });

      assert.deepEqual(graph.edgeProperties(first, root), {
        role: "first-branch",
        weight: 3,
      });
      assert.deepEqual(graph.edgeProperties(root, second), {
        role: "second-branch",
        weight: 4,
      });
      assert.deepEqual(graph.edgeProperties(first, first), {
        role: "first-loop",
        weight: 5,
      });
      assert.deepEqual(graph.edgeProperties(second, second), {
        role: "second-loop",
        weight: 6,
      });

      graph.setEdgeProperty(root, first, "role", "updated-first");
      assert.equal(graph.edgeProperties(first, root).role, "updated-first");
      assert.equal(graph.edgeProperties(second, root).role, "second-branch");
      graph.removeEdgeProperty(first, root, "role");
      assert.deepEqual(graph.edgeProperties(first, root), { weight: 3 });
      assert.equal(graph.edgeProperties(second, root).role, "second-branch");

      graph.removeEdge(first, root);
      assert.equal(graph.hasEdge(first, root), false);
      assert.equal(graph.hasEdge(second, root), true);
      assert.deepEqual(graph.edgeProperties(second, root), {
        role: "second-branch",
        weight: 4,
      });
      assert.deepEqual(graph.edgeProperties(second, second), {
        role: "second-loop",
        weight: 6,
      });
      graph.removeNode(first);
      assert.equal(graph.hasNode(first), false);
      assert.equal(graph.hasEdge(second, root), true);
      assert.deepEqual(graph.edgeProperties(second, root), {
        role: "second-branch",
        weight: 4,
      });
    }
  });

  it("matches an identity-aware model for every four-node simple graph", () => {
    const nodes = sameShapeNodes(4);
    const possibleEdges: ModelEdge[] = [];
    for (let left = 0; left < nodes.length; left++) {
      for (let right = left + 1; right < nodes.length; right++) {
        possibleEdges.push({
          left,
          right,
          weight: possibleEdges.length + 1,
        });
      }
    }

    for (let mask = 0; mask < 1 << possibleEdges.length; mask++) {
      const edges = possibleEdges.filter((_, index) => (mask & (1 << index)) !== 0);
      for (const reverseNodeOrder of [false, true]) {
        for (const reverseEdgeOrder of [false, true]) {
          const expected = modelOutput(nodes, edges, reverseNodeOrder);
          const outputs = representations.map((repr) =>
            buildModelGraph(repr, nodes, edges, reverseNodeOrder, reverseEdgeOrder).edges()
          );
          const context = `mask=${mask}, reverseNodes=${reverseNodeOrder}, reverseEdges=${reverseEdgeOrder}`;
          assertIdentityEdges(outputs[0], expected, context);
          assertIdentityEdges(outputs[1], expected, `matrix ${context}`);
        }
      }
    }
  });

  it("replays bounded byte histories with at most five object labels", () => {
    let state = 0x1d3a7;
    const nextByte = (): number => {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      return state >>> 24;
    };

    for (let sample = 0; sample < 256; sample++) {
      const nodeCount = 2 + (nextByte() % 4);
      const nodes = sameShapeNodes(nodeCount);
      const possibleEdges: ModelEdge[] = [];
      for (let left = 0; left < nodeCount; left++) {
        for (let right = left + 1; right < nodeCount; right++) {
          const present = (nextByte() & 1) !== 0;
          const weight = possibleEdges.length * 4 + 1 + (nextByte() % 3);
          if (present) possibleEdges.push({ left, right, weight });
        }
      }
      const reverseNodeOrder = (nextByte() & 1) !== 0;
      const reverseEdgeOrder = (nextByte() & 1) !== 0;
      const expected = modelOutput(nodes, possibleEdges, reverseNodeOrder);
      const outputs = representations.map((repr) =>
        buildModelGraph(repr, nodes, possibleEdges, reverseNodeOrder, reverseEdgeOrder).edges()
      );
      const context = `byte replay seed=0x1d3a7 sample=${sample}`;
      assertIdentityEdges(outputs[0], expected, context);
      assertIdentityEdges(outputs[1], expected, `matrix ${context}`);
    }
  });
});

describe("invalid edge-weight insertion atomicity", () => {
  for (const repr of representations) {
    const startingStates = [
      { name: "two missing endpoints", setup: (_graph: Graph<string>) => {} },
      {
        name: "one missing endpoint",
        setup: (graph: Graph<string>) => graph.addNode("left", { kind: "existing" }),
      },
      {
        name: "both existing endpoints",
        setup: (graph: Graph<string>) => {
          graph.addNode("left", { kind: "left" });
          graph.addNode("right", { kind: "right" });
        },
      },
      {
        name: "duplicate edge",
        setup: (graph: Graph<string>) => {
          graph.addEdge("left", "right", 3, { role: "existing" });
        },
      },
    ] as const;

    for (const { name, setup } of startingStates) {
      for (const invalidWeight of [Number.NaN, "not a number"] as const) {
        it(`preserves complete state for ${name}, ${String(invalidWeight)}, ${repr}`, () => {
          const graph = new Graph<string>(repr);
          graph.setGraphProperty("label", "before");
          setup(graph);

          const snapshot = () => ({
            size: graph.size,
            nodes: [...graph.nodes()],
            edges: graph.edges(),
            graphProperties: graph.graphProperties(),
            nodeProperties: [...graph.nodes()].map((node) => [node, graph.nodeProperties(node)]),
            edgeProperties: graph.edges().map(([left, right]) => [left, right, graph.edgeProperties(left, right)]),
          });
          const before = snapshot();

          assert.throws(
            () => graph.addEdge("left", "right", invalidWeight as number, { role: "incoming" }),
            { message: "Edge weight must be a number" }
          );
          assert.deepEqual(snapshot(), before);
        });
      }
    }
  }

  for (const repr of representations) {
    it(`validates weight before reading edge properties for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      let propertiesRead = false;
      const properties = new Proxy({}, {
        ownKeys() {
          propertiesRead = true;
          throw new Error("edge properties were read");
        },
      });

      assert.throws(
        () => graph.addEdge("left", "right", Number.NaN, properties),
        { message: "Edge weight must be a number" }
      );
      assert.equal(propertiesRead, false);
      assert.deepEqual(graph.nodes(), new Set());
    });
  }
});

describe("property bags", () => {
  for (const repr of representations) {
    it(`stores graph properties for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.setGraphProperty("name", "city-map");
      graph.setGraphProperty("version", 1);
      assert.deepEqual(graph.graphProperties(), {
        name: "city-map",
        version: 1,
      });

      graph.removeGraphProperty("version");
      assert.deepEqual(graph.graphProperties(), { name: "city-map" });
    });

    it(`stores and merges node properties for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addNode("A", { kind: "input" });
      graph.addNode("A", { trainable: false });
      graph.setNodeProperty("A", "slot", 0);
      assert.deepEqual(graph.nodeProperties("A"), {
        kind: "input",
        trainable: false,
        slot: 0,
      });

      const copy = graph.nodeProperties("A");
      copy.kind = "mutated";
      assert.equal(graph.nodeProperties("A").kind, "input");

      graph.removeNodeProperty("A", "slot");
      assert.deepEqual(graph.nodeProperties("A"), {
        kind: "input",
        trainable: false,
      });
    });

    it(`stores edge properties and treats weight as canonical for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B", 2.5, { role: "distance" });

      assert.deepEqual(graph.edgeProperties("A", "B"), {
        role: "distance",
        weight: 2.5,
      });
      assert.deepEqual(graph.edgeProperties("B", "A"), {
        role: "distance",
        weight: 2.5,
      });

      graph.setEdgeProperty("B", "A", "weight", 7);
      assert.equal(graph.edgeWeight("A", "B"), 7);
      assert.equal(graph.edgeProperties("A", "B").weight, 7);

      graph.setEdgeProperty("A", "B", "trainable", true);
      graph.removeEdgeProperty("A", "B", "role");
      assert.deepEqual(graph.edgeProperties("A", "B"), {
        trainable: true,
        weight: 7,
      });
    });

    it(`resets edge weight when removing the weight property for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B", 9, { label: "road" });

      graph.removeEdgeProperty("B", "A", "weight");

      assert.equal(graph.edgeWeight("A", "B"), 1);
      assert.deepEqual(graph.edgeProperties("A", "B"), { label: "road", weight: 1 });
    });

    it(`removes node and edge properties with their structure for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addNode("A", { kind: "input" });
      graph.addEdge("A", "B", 3, { role: "data" });

      graph.removeEdge("A", "B");
      assert.throws(() => graph.edgeProperties("A", "B"), /Edge not found/);

      graph.addEdge("A", "B", 3, { role: "data" });
      graph.removeNode("A");
      assert.throws(() => graph.nodeProperties("A"), /Node not found/);
      assert.throws(() => graph.edgeProperties("A", "B"), /Edge not found/);
    });
  }
});

describe("neighborhood queries", () => {
  for (const repr of representations) {
    it(`returns neighbors, weights, and degree for ${repr}`, () => {
      const graph = makeGraph(repr);
      assert.deepEqual(
        graph.neighbors("Amsterdam"),
        new Set(["London", "Berlin", "Brussels"])
      );
      assert.equal(graph.degree("Amsterdam"), 3);
      assert.equal(graph.neighborsWeighted("Amsterdam").get("London"), 520);
      assert.equal(graph.neighborsWeighted("Amsterdam").get("Brussels"), 180);
    });
  }
});

describe("traversals", () => {
  for (const repr of representations) {
    it(`runs BFS over reachable nodes for ${repr}`, () => {
      assert.deepEqual(bfs(makePath(repr), "A"), ["A", "B", "C"]);
    });

    it(`runs DFS over reachable nodes for ${repr}`, () => {
      assert.deepEqual(dfs(makePath(repr), "A"), ["A", "B", "C"]);
    });

    it(`limits traversal to reachable nodes for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B");
      graph.addNode("C");
      assert.deepEqual(new Set(bfs(graph, "A")), new Set(["A", "B"]));
      assert.deepEqual(new Set(dfs(graph, "A")), new Set(["A", "B"]));
    });

    it(`rejects a missing traversal start for ${repr}`, () => {
      const graph = makePath(repr);
      assert.throws(() => bfs(graph, "missing"), /Node not found: missing/);
      assert.throws(() => dfs(graph, "missing"), /Node not found: missing/);
    });
  }
});

describe("connectivity", () => {
  for (const repr of representations) {
    it(`defines empty graph connectivity and components for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      assert.equal(isConnected(graph), true);
      assert.deepEqual(connectedComponents(graph), []);
      assert.equal(hasCycle(graph), false);
    });

    it(`detects connected graphs for ${repr}`, () => {
      assert.equal(isConnected(makeGraph(repr)), true);
    });

    it(`detects disconnected graphs for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B");
      graph.addNode("C");
      assert.equal(isConnected(graph), false);
    });

    it(`finds connected components for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B");
      graph.addEdge("B", "C");
      graph.addEdge("D", "E");
      graph.addNode("F");
      const components = connectedComponents(graph);
      assert.equal(components.length, 3);
      assert.ok(components.some((value) => isDeepStrictEqual(value, new Set(["A", "B", "C"]))));
      assert.ok(components.some((value) => isDeepStrictEqual(value, new Set(["D", "E"]))));
      assert.ok(components.some((value) => isDeepStrictEqual(value, new Set(["F"]))));
    });
  }
});

describe("cycle detection", () => {
  for (const repr of representations) {
    it(`finds a cycle in a triangle for ${repr}`, () => {
      assert.equal(hasCycle(makeTriangle(repr)), true);
    });

    it(`reports no cycle in a path for ${repr}`, () => {
      assert.equal(hasCycle(makePath(repr)), false);
    });
  }
});

describe("shortest path", () => {
  for (const repr of representations) {
    it(`returns empty for a missing endpoint and itself for equal endpoints for ${repr}`, () => {
      const graph = makePath(repr);
      assert.deepEqual(shortestPath(graph, "missing", "A"), []);
      assert.deepEqual(shortestPath(graph, "A", "missing"), []);
      assert.deepEqual(shortestPath(graph, "B", "B"), ["B"]);
    });

    it(`finds unweighted shortest path for ${repr}`, () => {
      assert.deepEqual(shortestPath(makePath(repr), "A", "C"), ["A", "B", "C"]);
    });

    it(`prefers lower total weight for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B", 1);
      graph.addEdge("B", "D", 10);
      graph.addEdge("A", "C", 3);
      graph.addEdge("C", "D", 3);
      assert.deepEqual(shortestPath(graph, "A", "D"), ["A", "C", "D"]);
    });

    it(`returns empty when no path exists for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addNode("A");
      graph.addNode("B");
      assert.deepEqual(shortestPath(graph, "A", "B"), []);

      graph.addEdge("A", "B", 2);
      graph.addNode("C");
      assert.deepEqual(shortestPath(graph, "A", "C"), []);
    });

    it(`distinguishes overflow-only routes from disconnected routes for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("S", "A", Number.MAX_VALUE);
      graph.addEdge("A", "T", Number.MAX_VALUE);
      assert.throws(() => shortestPath(graph, "S", "T"), RangeError);
      assert.deepEqual(shortestPath(graph, "S", "S"), ["S"]);

      graph.addEdge("S", "T", 7);
      assert.deepEqual(shortestPath(graph, "S", "T"), ["S", "T"]);
    });

    it(`matches an exhaustive three-node route model across finite and overflowing sums for ${repr}`, () => {
      const nodes = ["A", "B", "C"];
      const pairs: Array<readonly [string, string]> = [["A", "B"], ["A", "C"], ["B", "C"]];
      const weights: Array<number | undefined> = [undefined, 1, Number.MAX_VALUE];
      for (let code = 0; code < 27; code += 1) {
        const graph = new Graph<string>(repr);
        const modelEdges = new Map<string, Map<string, number>>(
          nodes.map((node) => [node, new Map<string, number>()])
        );
        for (const node of nodes) graph.addNode(node);
        let assignment = code;
        for (const [left, right] of pairs) {
          const weight = weights[assignment % weights.length];
          assignment = Math.floor(assignment / weights.length);
          if (weight !== undefined) {
            graph.addEdge(left, right, weight);
            modelEdges.get(left)!.set(right, weight);
            modelEdges.get(right)!.set(left, weight);
          }
        }

        const allCosts: number[] = [];
        const visit = (node: string, seen: Set<string>, cost: number): void => {
          if (node === "C") { allCosts.push(cost); return; }
          for (const [neighbor, weight] of modelEdges.get(node)!) {
            if (!seen.has(neighbor)) {
              const next = cost + weight;
              const pathSeen = new Set(seen);
              pathSeen.add(neighbor);
              visit(neighbor, pathSeen, next);
            }
          }
        };
        visit("A", new Set(["A"]), 0);
        const finiteCosts = allCosts.filter(Number.isFinite);
        if (finiteCosts.length === 0 && allCosts.length > 0) {
          assert.throws(() => shortestPath(graph, "A", "C"), RangeError);
        } else {
          const path = shortestPath(graph, "A", "C");
          if (finiteCosts.length === 0) assert.deepEqual(path, []);
          else {
            assert.ok(path.length > 0);
            let cost = 0;
            for (let i = 1; i < path.length; i += 1) cost += modelEdges.get(path[i - 1])!.get(path[i])!;
            assert.equal(cost, Math.min(...finiteCosts));
          }
        }
      }
    });

    it(`handles the city example for ${repr}`, () => {
      assert.deepEqual(shortestPath(makeGraph(repr), "London", "Berlin"), [
        "London",
        "Amsterdam",
        "Berlin",
      ]);
    });

    it(`skips stale Dijkstra entries before reaching a later target for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("S", "A", 10);
      graph.addEdge("S", "B", 1);
      graph.addEdge("B", "A", 1);
      graph.addEdge("B", "T", 50);
      graph.addEdge("A", "T", 100);

      assert.deepEqual(shortestPath(graph, "S", "T"), ["S", "B", "T"]);
    });
  }
});

describe("minimum spanning tree", () => {
  for (const repr of representations) {
    it(`returns no edges for an empty or isolated-only graph for ${repr}`, () => {
      const empty = new Graph<string>(repr);
      assert.deepEqual(minimumSpanningTree(empty), new Set());

      const isolated = new Graph<string>(repr);
      isolated.addNode("only");
      assert.deepEqual(minimumSpanningTree(isolated), new Set());
    });

    it(`returns V-1 edges for ${repr}`, () => {
      const graph = makeGraph(repr);
      assert.equal(minimumSpanningTree(graph).size, graph.size - 1);
    });

    it(`picks the cheapest edges in a triangle for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B", 1);
      graph.addEdge("B", "C", 2);
      graph.addEdge("C", "A", 4);
      const total = Array.from(minimumSpanningTree(graph)).reduce(
        (sum, [, , weight]) => sum + weight,
        0
      );
      assert.equal(total, 3);
    });

    it(`throws on disconnected graphs for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B");
      graph.addNode("C");
      assert.throws(() => minimumSpanningTree(graph), /not connected/);
    });

    it(`preserves deterministic equal-weight edge order for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("D", "C", 1);
      graph.addEdge("C", "A", 1);
      graph.addEdge("D", "A", 1);
      graph.addEdge("B", "A", 1);

      const expected =
        repr === GraphRepr.ADJACENCY_LIST
          ? [["A", "B"], ["A", "C"], ["A", "D"]]
          : [["A", "B"], ["C", "A"], ["D", "A"]];
      assert.deepEqual(
        Array.from(minimumSpanningTree(graph), ([left, right]) => [left, right]),
        expected
      );
    });

    it(`joins NaN and undefined labels for ${repr}`, () => {
      const graph = new Graph<string | number | undefined>(repr);
      graph.addEdge(Number.NaN, undefined, 1);
      graph.addEdge(undefined, "x", 1);
      graph.addEdge(Number.NaN, "x", 2);

      const expected =
        repr === GraphRepr.ADJACENCY_LIST
          ? [[Number.NaN, undefined, 1], ["x", undefined, 1]]
          : [[Number.NaN, undefined, 1], [undefined, "x", 1]];
      assert.deepEqual(Array.from(minimumSpanningTree(graph)), expected);
    });

    it(`matches a seeded independent forest oracle for ${repr}`, () => {
      const vertices = [0, 1, 2, 3] as const;
      let state = 0x51a7;
      for (let sample = 0; sample < 96; sample++) {
        const graph = new Graph<number>(repr);
        for (const vertex of vertices) graph.addNode(vertex);
        const edges: OracleEdge[] = [];
        for (let left = 0; left < vertices.length; left++) {
          for (let right = left + 1; right < vertices.length; right++) {
            state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
            const edge: OracleEdge = [vertices[left], vertices[right], state % 17];
            edges.push(edge);
            graph.addEdge(...edge);
          }
        }

        const selected = Array.from(minimumSpanningTree(graph));
        assert.equal(isSpanningTree(vertices, selected), true);
        assert.equal(
          selected.reduce((sum, [, , weight]) => sum + weight, 0),
          minimumTreeWeightOracle(vertices, edges),
          `seeded sample ${sample}`
        );
      }
    });

    it(`oracle rejects a valid but heavier tree for ${repr}`, () => {
      const vertices = [0, 1, 2, 3] as const;
      const edges: OracleEdge[] = [
        [0, 1, 1],
        [1, 2, 2],
        [2, 3, 3],
        [0, 2, 9],
        [1, 3, 12],
        [0, 3, 20],
      ];
      const graph = new Graph<number>(repr);
      for (const vertex of vertices) graph.addNode(vertex);
      for (const edge of edges) graph.addEdge(...edge);
      const heavierTree: OracleEdge[] = [edges[0], edges[3], edges[5]];

      assert.equal(isSpanningTree(vertices, heavierTree), true);
      assert.equal(minimumTreeWeightOracle(vertices, edges), 6);
      assert.equal(isMinimumTree(vertices, edges, heavierTree), false);
      const selected = Array.from(minimumSpanningTree(graph));
      assert.equal(isMinimumTree(vertices, edges, selected), true);
    });
  }
});

describe("finite nonnegative weight domain", () => {
  // Independent contract model: a portable weight is a finite number >= 0.
  const modelAccepts = (value: unknown): boolean =>
    typeof value === "number" && Number.isFinite(value) && value >= 0;

  for (const repr of representations) {
    for (const invalid of [-1, Number.NEGATIVE_INFINITY, Number.POSITIVE_INFINITY, Number.NaN, "bad"] as const) {
      it(`rejects ${String(invalid)} atomically at insertion for ${repr}`, () => {
        const graph = new Graph<string>(repr);
        graph.addNode("kept", { role: "existing" });
        const before = {
          nodes: [...graph.nodes()], edges: graph.edges(),
          nodeProperties: graph.nodeProperties("kept"), graphProperties: graph.graphProperties(),
        };
        assert.equal(modelAccepts(invalid), false);
        assert.throws(() => graph.addEdge("new-left", "new-right", invalid as number));
        assert.deepEqual({
          nodes: [...graph.nodes()], edges: graph.edges(),
          nodeProperties: graph.nodeProperties("kept"), graphProperties: graph.graphProperties(),
        }, before);
      });

      it(`rejects ${String(invalid)} atomically at property update for ${repr}`, () => {
        const graph = new Graph<string>(repr);
        graph.addEdge("A", "B", 2, { color: "blue" });
        const snapshot = () => ({
          size: graph.size,
          nodes: [...graph.nodes()],
          edges: graph.edges(),
          graphProperties: graph.graphProperties(),
          nodeProperties: [...graph.nodes()].map((node) => [node, graph.nodeProperties(node)]),
          edgeProperties: graph.edges().map(([left, right]) => [left, right, graph.edgeProperties(left, right)]),
        });
        const before = snapshot();
        assert.equal(modelAccepts(invalid), false);
        assert.throws(() => graph.setEdgeProperty("A", "B", "weight", invalid as number));
        assert.deepEqual(snapshot(), before);
      });
    }

    it(`accepts zero and largest finite weight for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      assert.equal(modelAccepts(0), true);
      assert.equal(modelAccepts(Number.MAX_VALUE), true);
      graph.addEdge("A", "B", 0);
      assert.equal(graph.edgeWeight("A", "B"), 0);
      graph.setEdgeProperty("A", "B", "weight", Number.MAX_VALUE);
      assert.equal(graph.edgeWeight("A", "B"), Number.MAX_VALUE);
      assert.equal(graph.edgeProperties("B", "A").weight, Number.MAX_VALUE);
    });

    it(`accepts signed negative zero at insertion and update for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B", -0);
      assert.equal(Object.is(graph.edgeWeight("A", "B"), -0), true);
      graph.setEdgeProperty("A", "B", "weight", -0);
      assert.equal(Object.is(graph.edgeWeight("A", "B"), -0), true);
      assert.equal(Object.is(graph.edgeProperties("B", "A").weight, -0), true);
    });

    it(`checks missing edge before invalid weight type for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      assert.throws(() => graph.setEdgeProperty("A", "B", "weight", "bad"), /Edge not found/);
    });
  }
});

describe("edge cases", () => {
  for (const repr of representations) {
    it(`reports missing edge and node queries for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B", 4);
      graph.addNode("C");

      assert.throws(() => graph.removeEdge("A", "missing"), /Edge not found/);
      assert.throws(() => graph.removeEdge("A", "C"), /Edge not found/);
      assert.throws(() => graph.edgeWeight("A", "missing"), /Edge not found/);
      assert.throws(() => graph.edgeWeight("A", "C"), /Edge not found/);
      assert.throws(() => graph.neighbors("missing"), /Node not found/);
      assert.throws(() => graph.neighborsWeighted("missing"), /Node not found/);
      assert.match(graph.toString(), /Graph\(nodes=3, edges=1/);
    });

    it(`rejects invalid weights while preserving a valid edge for ${repr}`, () => {
      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B", 4);

      assert.throws(() => graph.addEdge("A", "C", Number.NaN), /weight must be a number/);
      assert.throws(() => graph.setEdgeProperty("A", "B", "weight", "heavy"), /must be a number/);
      assert.throws(() => graph.setEdgeProperty("A", "B", "weight", Number.NaN), /weight must be a number/);
      assert.equal(graph.edgeWeight("A", "B"), 4);
    });

    it(`supports numeric nodes for ${repr}`, () => {
      const graph = new Graph<number>(repr);
      graph.addEdge(1, 2);
      graph.addEdge(2, 3);
      assert.deepEqual(shortestPath(graph, 1, 3), [1, 2, 3]);
    });

    it(`supports tuple-like array nodes for ${repr}`, () => {
      const origin: readonly [number, number] = [0, 0];
      const north: readonly [number, number] = [0, 1];
      const east: readonly [number, number] = [1, 1];
      const graph = new Graph<readonly [number, number]>(repr);
      graph.addEdge(origin, north);
      graph.addEdge(north, east);
      assert.equal(isConnected(graph), true);
    });
  }

  it("handles a 1000-node sparse path graph quickly enough", () => {
    const graph = new Graph<number>(GraphRepr.ADJACENCY_LIST);
    for (let i = 0; i < 999; i++) {
      graph.addEdge(i, i + 1);
    }

    assert.equal(graph.size, 1000);
    assert.equal(isConnected(graph), true);
    assert.equal(hasCycle(graph), false);
  });

  it("sorts cyclic object labels through their stable string fallback", () => {
    const first: { label: string; self?: unknown } = { label: "first" };
    const second: { label: string; self?: unknown } = { label: "second" };
    first.self = first;
    second.self = second;
    first.toString = () => first.label;
    second.toString = () => second.label;
    const graph = new Graph<object | string>(GraphRepr.ADJACENCY_LIST);
    graph.addEdge("root", first);
    graph.addEdge("root", second);

    assert.deepEqual(bfs(graph, "root"), ["root", first, second]);
  });
});
