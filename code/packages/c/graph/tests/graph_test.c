/*
 * Tests for graph, using the header-only iso_test.h harness (pure ISO).
 * The vectors mirror the Rust crate's unit tests, run for BOTH representation
 * values (they must produce identical results, as in the crate).
 */
#include "iso_test.h"

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "graph.h"

/* Compare a GraphStrList against a NULL-terminated array of expected names. */
static int list_equals(const GraphStrList *l, const char *const *expected) {
    size_t i = 0;
    for (; expected[i] != NULL; i++) {
        if (i >= l->len || strcmp(l->items[i], expected[i]) != 0) {
            return 0;
        }
    }
    return i == l->len;
}

static Graph *make_graph(GraphRepr repr) {
    Graph *g = graph_new(repr);
    graph_add_edge(g, "London", "Paris", 300.0);
    graph_add_edge(g, "London", "Amsterdam", 520.0);
    graph_add_edge(g, "Paris", "Berlin", 878.0);
    graph_add_edge(g, "Amsterdam", "Berlin", 655.0);
    graph_add_edge(g, "Amsterdam", "Brussels", 180.0);
    return g;
}
static Graph *make_triangle(GraphRepr repr) {
    Graph *g = graph_new(repr);
    graph_add_edge(g, "A", "B", 1.0);
    graph_add_edge(g, "B", "C", 1.0);
    graph_add_edge(g, "C", "A", 1.0);
    return g;
}
static Graph *make_path(GraphRepr repr) {
    Graph *g = graph_new(repr);
    graph_add_edge(g, "A", "B", 1.0);
    graph_add_edge(g, "B", "C", 1.0);
    return g;
}

static void run_for_repr(GraphRepr repr) {
    /* ── construction / nodes ──────────────────────────────────────────────*/
    {
        Graph *g = graph_new(repr);
        ISO_CHECK_EQ_UINT(graph_size(g), 0u);
        graph_add_node(g, "A");
        graph_add_node(g, "B");
        ISO_CHECK(graph_has_node(g, "A"));
        ISO_CHECK(graph_has_node(g, "B"));
        ISO_CHECK_EQ_INT(graph_remove_node(g, "A"), GRAPH_OK);
        ISO_CHECK(!graph_has_node(g, "A"));
        ISO_CHECK_EQ_UINT(graph_size(g), 1u);
        ISO_CHECK_EQ_INT(graph_remove_node(g, "Z"), GRAPH_ERR_NODE_NOT_FOUND);
        graph_free(g);
    }

    /* ── edge operations / undirected neighbors ────────────────────────────*/
    {
        Graph *g = graph_new(repr);
        double w = 0.0;
        GraphStrList nb;
        const char *expect[] = {"B", NULL};
        graph_add_edge(g, "A", "B", 2.5);
        ISO_CHECK(graph_has_edge(g, "A", "B"));
        ISO_CHECK(graph_has_edge(g, "B", "A"));
        ISO_CHECK_EQ_INT(graph_edge_weight(g, "A", "B", &w), GRAPH_OK);
        ISO_CHECK_EQ_DBL(w, 2.5, 0.0);
        ISO_CHECK_EQ_INT(graph_neighbors(g, "A", &nb), GRAPH_OK);
        ISO_CHECK(list_equals(&nb, expect));
        graph_str_list_free(&nb);
        graph_free(g);
    }

    /* ── property bags ─────────────────────────────────────────────────────*/
    {
        Graph *g = graph_new(repr);
        GraphPropValue out;
        int found = 0;
        GraphPropEntry np[1];
        GraphPropEntry ep[1];

        graph_set_graph_property(g, "name", graph_prop_string("city-map"));
        graph_set_graph_property(g, "version", graph_prop_number(1.0));
        ISO_CHECK(graph_get_graph_property(g, "name", &out));
        ISO_CHECK(graph_prop_equal(out, graph_prop_string("city-map")));
        graph_remove_graph_property(g, "version");
        ISO_CHECK(!graph_get_graph_property(g, "version", &out));

        np[0].key = "kind";
        np[0].value = graph_prop_string("input");
        graph_add_node_props(g, "A", np, 1);
        {
            GraphPropEntry extra[1];
            extra[0].key = "trainable";
            extra[0].value = graph_prop_bool(0);
            graph_add_node_props(g, "A", extra, 1);
        }
        graph_set_node_property(g, "A", "slot", graph_prop_number(0.0));
        ISO_CHECK_EQ_INT(graph_get_node_property(g, "A", "kind", &out, &found),
                         GRAPH_OK);
        ISO_CHECK(found);
        ISO_CHECK(graph_prop_equal(out, graph_prop_string("input")));

        ep[0].key = "role";
        ep[0].value = graph_prop_string("distance");
        graph_add_edge_props(g, "A", "B", 2.5, ep, 1);
        ISO_CHECK_EQ_INT(
            graph_get_edge_property(g, "B", "A", "weight", &out, &found),
            GRAPH_OK);
        ISO_CHECK(found);
        ISO_CHECK(graph_prop_equal(out, graph_prop_number(2.5)));

        graph_set_edge_property(g, "B", "A", "weight", graph_prop_number(7.0));
        {
            double w = 0.0;
            ISO_CHECK_EQ_INT(graph_edge_weight(g, "A", "B", &w), GRAPH_OK);
            ISO_CHECK_EQ_DBL(w, 7.0, 0.0);
        }
        graph_set_edge_property(g, "A", "B", "trainable", graph_prop_bool(1));
        graph_remove_edge_property(g, "A", "B", "role");
        ISO_CHECK_EQ_INT(
            graph_get_edge_property(g, "A", "B", "trainable", &out, &found),
            GRAPH_OK);
        ISO_CHECK(found);
        ISO_CHECK(graph_prop_equal(out, graph_prop_bool(1)));
        ISO_CHECK_EQ_INT(
            graph_get_edge_property(g, "A", "B", "weight", &out, &found),
            GRAPH_OK);
        ISO_CHECK(graph_prop_equal(out, graph_prop_number(7.0)));
        ISO_CHECK_EQ_INT(
            graph_get_edge_property(g, "A", "B", "role", &out, &found),
            GRAPH_OK);
        ISO_CHECK(!found);

        graph_remove_edge(g, "A", "B");
        ISO_CHECK_EQ_INT(
            graph_get_edge_property(g, "A", "B", "weight", &out, &found),
            GRAPH_ERR_EDGE_NOT_FOUND);
        graph_free(g);
    }

    /* ── self-loops and zero-weight edges ──────────────────────────────────*/
    {
        Graph *g = graph_new(repr);
        double w = 1.0;
        GraphStrList nb;
        const char *expect[] = {"A", NULL};
        graph_add_edge(g, "A", "A", 0.0);
        ISO_CHECK(graph_has_edge(g, "A", "A"));
        ISO_CHECK_EQ_INT(graph_edge_weight(g, "A", "A", &w), GRAPH_OK);
        ISO_CHECK_EQ_DBL(w, 0.0, 0.0);
        ISO_CHECK_EQ_INT(graph_neighbors(g, "A", &nb), GRAPH_OK);
        ISO_CHECK(list_equals(&nb, expect));
        graph_str_list_free(&nb);
        graph_free(g);
    }

    /* ── traversals / connectivity / cycles ────────────────────────────────*/
    {
        const char *path_order[] = {"A", "B", "C", NULL};
        const char *city_order[] = {"London", "Amsterdam", "Paris", "Berlin",
                                    "Brussels", NULL};
        Graph *p, *gr, *tri;
        GraphStrList t;

        p = make_path(repr);
        ISO_CHECK_EQ_INT(graph_bfs(p, "A", &t), GRAPH_OK);
        ISO_CHECK(list_equals(&t, path_order));
        graph_str_list_free(&t);
        ISO_CHECK_EQ_INT(graph_dfs(p, "A", &t), GRAPH_OK);
        ISO_CHECK(list_equals(&t, path_order));
        graph_str_list_free(&t);
        ISO_CHECK(!graph_has_cycle(p));
        graph_free(p);

        gr = make_graph(repr);
        ISO_CHECK_EQ_INT(graph_bfs(gr, "London", &t), GRAPH_OK);
        ISO_CHECK(list_equals(&t, city_order));
        graph_str_list_free(&t);
        ISO_CHECK(graph_is_connected(gr));
        graph_free(gr);

        tri = make_triangle(repr);
        ISO_CHECK(graph_has_cycle(tri));
        graph_free(tri);
    }

    /* ── connected components ──────────────────────────────────────────────*/
    {
        Graph *g = graph_new(repr);
        GraphComponents comps;
        const char *abc[] = {"A", "B", "C", NULL};
        const char *de[] = {"D", "E", NULL};
        const char *f[] = {"F", NULL};
        int has_abc = 0, has_de = 0, has_f = 0;
        size_t i;
        graph_add_edge(g, "A", "B", 1.0);
        graph_add_edge(g, "B", "C", 1.0);
        graph_add_edge(g, "D", "E", 1.0);
        graph_add_node(g, "F");
        ISO_CHECK_EQ_INT(graph_connected_components(g, &comps), GRAPH_OK);
        ISO_CHECK_EQ_UINT(comps.len, 3u);
        for (i = 0; i < comps.len; i++) {
            if (list_equals(&comps.items[i], abc)) has_abc = 1;
            if (list_equals(&comps.items[i], de)) has_de = 1;
            if (list_equals(&comps.items[i], f)) has_f = 1;
        }
        ISO_CHECK(has_abc && has_de && has_f);
        graph_components_free(&comps);
        graph_free(g);
    }

    /* ── shortest path / MST ───────────────────────────────────────────────*/
    {
        Graph *g = make_graph(repr);
        GraphStrList path;
        GraphEdgeList mst;
        const char *expect[] = {"London", "Amsterdam", "Berlin", NULL};
        ISO_CHECK_EQ_INT(graph_shortest_path(g, "London", "Berlin", &path),
                         GRAPH_OK);
        ISO_CHECK(list_equals(&path, expect));
        graph_str_list_free(&path);
        ISO_CHECK_EQ_INT(graph_minimum_spanning_tree(g, &mst), GRAPH_OK);
        ISO_CHECK_EQ_UINT(mst.len, 4u);
        graph_edge_list_free(&mst);
        graph_free(g);
    }

    /* ── disconnected graph has no spanning tree ───────────────────────────*/
    {
        Graph *g = graph_new(repr);
        GraphEdgeList mst;
        graph_add_edge(g, "A", "B", 1.0);
        graph_add_node(g, "C");
        ISO_CHECK_EQ_INT(graph_minimum_spanning_tree(g, &mst),
                         GRAPH_ERR_NOT_CONNECTED);
        graph_free(g);
    }
}

/* Independent edge-set oracle: a repeated union or a loop closes a cycle. */
static int cycle_root(int parent[4], int node) {
    while (parent[node] != node) node = parent[node];
    return node;
}

static int model_has_cycle(const unsigned char *edges, int n) {
    int parent[4] = {0, 1, 2, 3};
    int i, j;
    for (i = 0; i < n; i++) {
        for (j = i; j < n; j++) {
            int a, b;
            if (!edges[i * 4 + j]) continue;
            if (i == j) return 1;
            a = cycle_root(parent, i);
            b = cycle_root(parent, j);
            if (a == b) return 1;
            parent[b] = a;
        }
    }
    return 0;
}

static int cycle_matches(const Graph *g, int expected) {
    return graph_has_cycle(g) == expected;
}

static uint32_t replay_next(uint32_t *state) {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    return *state;
}

static void run_cycle_model(GraphRepr repr) {
    static const char *const names[] = {"A", "B", "C", "D"};
    int n, order;
    for (n = 0; n <= 4; n++) {
        int edge_count = n * (n + 1) / 2;
        unsigned int mask;
        for (mask = 0; mask < (1u << edge_count); mask++) {
            for (order = 0; order < 2; order++) {
                Graph *g = graph_new(repr);
                unsigned char edges[4][4] = {{0}};
                int k, i, j;
                ISO_CHECK(g != NULL);
                for (i = 0; i < n; i++) ISO_CHECK_EQ_INT(graph_add_node(g, names[i]), GRAPH_OK);
                for (k = 0; k < edge_count; k++) {
                    int index = order ? edge_count - 1 - k : k;
                    int pos = 0;
                    for (i = 0; i < n; i++) {
                        for (j = i; j < n; j++, pos++) {
                            if (pos == index && (mask & (1u << index))) {
                                edges[i][j] = edges[j][i] = 1;
                                ISO_CHECK_EQ_INT(graph_add_edge(g, names[i], names[j],
                                                                 (index & 1) ? 1.0 : 0.0), GRAPH_OK);
                            }
                        }
                    }
                }
                ISO_CHECK(cycle_matches(g, model_has_cycle(&edges[0][0], n)));
                if (n == 3 && mask == 42u) {
                    /* A fabricated wrong answer must fail the same predicate. */
                    ISO_CHECK(!cycle_matches(g, !model_has_cycle(&edges[0][0], n)));
                }
                graph_free(g);
            }
        }
    }

    for (n = 1; n <= 64; n++) {
        uint32_t state = (uint32_t)n;
        unsigned char edges[4][4] = {{0}};
        Graph *g = graph_new(repr);
        char history[33][16] = {{0}};
        int step, i;
        ISO_CHECK(g != NULL);
        for (i = 0; i < 4; i++) ISO_CHECK_EQ_INT(graph_add_node(g, names[i]), GRAPH_OK);
        for (step = 0; step < 32; step++) {
            unsigned int r = replay_next(&state);
            int a = (int)(r & 3u), b = (int)((r >> 2) & 3u);
            int expected;
            if (edges[a][b]) {
                ISO_CHECK_EQ_INT(graph_remove_edge(g, names[a], names[b]), GRAPH_OK);
                edges[a][b] = edges[b][a] = 0;
                snprintf(history[step], sizeof history[step], "-%d,%d", a, b);
            } else {
                ISO_CHECK_EQ_INT(graph_add_edge(g, names[a], names[b],
                                                 (step & 1) ? 0.0 : 1.0), GRAPH_OK);
                edges[a][b] = edges[b][a] = 1;
                snprintf(history[step], sizeof history[step], "+%d,%d", a, b);
            }
            expected = model_has_cycle(&edges[0][0], 4);
            if (!cycle_matches(g, expected)) {
                fprintf(stderr, "cycle replay repr=%d seed=%d step=%d history=", repr, n, step);
                for (i = 0; i <= step; i++) fprintf(stderr, "%s ", history[i]);
                fputc('\n', stderr);
                ISO_CHECK(0);
            }
        }
        graph_free(g);
    }

    {
        Graph *g = graph_new(repr);
        GraphEdgeList before, after;
        int i;
        ISO_CHECK(g != NULL);
        for (i = 0; i < 2048; i++) {
            char a[32], b[32];
            snprintf(a, sizeof a, "n%05d", i);
            snprintf(b, sizeof b, "n%05d", i + 1);
            ISO_CHECK_EQ_INT(graph_add_edge(g, a, b, 0.0), GRAPH_OK);
        }
        ISO_CHECK_EQ_INT(graph_edges(g, &before), GRAPH_OK);
        ISO_CHECK(!graph_has_cycle(g));
        ISO_CHECK_EQ_INT(graph_edges(g, &after), GRAPH_OK);
        ISO_CHECK_EQ_INT((int)after.len, (int)before.len);
        for (i = 0; i < (int)before.len; i++) {
            ISO_CHECK(strcmp(before.items[i].left, after.items[i].left) == 0);
            ISO_CHECK(strcmp(before.items[i].right, after.items[i].right) == 0);
            ISO_CHECK(before.items[i].weight == after.items[i].weight);
        }
        graph_edge_list_free(&before);
        graph_edge_list_free(&after);
        ISO_CHECK_EQ_INT(graph_add_edge(g, "n00000", "n02048", 0.0), GRAPH_OK);
        ISO_CHECK(graph_has_cycle(g));
        ISO_CHECK_EQ_INT(graph_remove_edge(g, "n00000", "n02048"), GRAPH_OK);
        ISO_CHECK(!graph_has_cycle(g));
        graph_free(g);
    }
}

int main(void) {
    run_for_repr(GRAPH_ADJ_LIST);
    run_for_repr(GRAPH_ADJ_MATRIX);
    run_cycle_model(GRAPH_ADJ_LIST);
    run_cycle_model(GRAPH_ADJ_MATRIX);

    /* bfs on a missing node reports NODE_NOT_FOUND, not a crash. */
    {
        Graph *g = graph_new(GRAPH_ADJ_LIST);
        GraphStrList t;
        graph_add_node(g, "A");
        ISO_CHECK_EQ_INT(graph_bfs(g, "Z", &t), GRAPH_ERR_NODE_NOT_FOUND);
        ISO_CHECK_EQ_INT(graph_repr(g), GRAPH_ADJ_LIST);
        graph_free(g);
    }

    return ISO_TEST_RESULT();
}
