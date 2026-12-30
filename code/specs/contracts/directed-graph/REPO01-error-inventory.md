# Directed-graph error inventory for REPO01

The v2 interface needs an explicit `errors` row for every governed `Result` operation under VER37 W3701. The [v1 contract](directed-graph.warrant) declares 45 operations, including 35 that return `Result`, and 14 `GraphError` cases. The v1 examples and input rejection rows name 26 operation and error pairs across 18 operations. Keep the existing v1 contract identities from DG-001 through DG-014 when those cases receive explicit v2 numbers.

The inventory records existing evidence and candidate additions for the v2 rows. A direct v1 witness establishes one allowed error. Each complete row still needs a check. The TypeScript probes ran against compiled sources at `f7627c1b1991a61c8008d55159dbaf6bf846ed7a` and establish current behavior for the inputs stated in the table. Contract conformance requires the checks below. The [contract README](README.md) tracks broader lane differences, including payloads and ordering.

## Operations with a direct v1 error witness

| Operation | Witnessed `GraphError` cases | Remaining row review |
| --- | --- | --- |
| `new_graph` | `INVALID_LIMIT` | Cover all hard maxima and zero name/label byte limits. |
| `new_labeled_graph` | `INVALID_LIMIT` | Exercise all constructor limits, including the label byte minimum. |
| `add_node` | `INVALID_NAME`, `NODE_LIMIT_EXCEEDED`, `PROPERTY_LIMIT_EXCEEDED` | Add `INVALID_PROPERTY` for malformed or repeated entries. Verify replacement and whole-graph accounting. |
| `remove_node` | `NODE_NOT_FOUND` | Decide whether malformed names take `INVALID_NAME` before lookup. |
| `add_edge` | `INVALID_NAME`, `INVALID_WEIGHT`, `INVALID_PROPERTY`, `SELF_LOOP`, `EDGE_LIMIT_EXCEEDED` | Cover `NODE_LIMIT_EXCEEDED` when inserting endpoints, and `PROPERTY_LIMIT_EXCEEDED` for the supplied properties and graph budget. |
| `remove_edge` | `EDGE_NOT_FOUND` | Preserve the v1 witness for missing endpoints. Decide malformed endpoint handling separately. |
| `edge_weight` | `EDGE_NOT_FOUND` | Cover both absent edge and absent endpoints with the same code. |
| `successors` | `NODE_NOT_FOUND` | Cover malformed bytes as a missing node per v1 §5. |
| `set_graph_property` | `INVALID_PROPERTY` | Cover `PROPERTY_LIMIT_EXCEEDED` and replacement at capacity. |
| `set_edge_property` | `INVALID_WEIGHT` | Cover `EDGE_NOT_FOUND`, `INVALID_PROPERTY` for ordinary keys and values, and `PROPERTY_LIMIT_EXCEEDED`. Settle order when validation and lookup both fail. |
| `topological_sort` | `CYCLE` | Cover self-loop, multi-node cycle and the acyclic control. |
| `independent_groups` | `CYCLE` | Use the same cycle shapes and verify the order of valid groups separately. |
| `transitive_closure` | `NODE_NOT_FOUND` | Cover malformed bytes as a missing node per v1 §5. |
| `add_labeled_node` | `INVALID_NAME` | Cover `NODE_LIMIT_EXCEEDED` and idempotent insertion at capacity. |
| `add_labeled_edge` | `INVALID_NAME`, `INVALID_LABEL` | Cover `NODE_LIMIT_EXCEEDED` for new endpoints and `EDGE_LIMIT_EXCEEDED` by distinct triples. Keep the `labeled_self_loop` success witness. |
| `remove_labeled_edge` | `EDGE_NOT_FOUND` | Preserve the v1 witness for missing endpoints. The legacy TypeScript method reports `NodeNotFoundError` there. |
| `to_dot` | `NODE_NOT_FOUND`, `OUTPUT_LIMIT_EXCEEDED` | Cover `INVALID_OPTION` and precedence across options, references and the byte budget. |
| `to_ascii_table` | `OUTPUT_LIMIT_EXCEEDED` | Cover `INVALID_OPTION` for a size argument above the hard maximum and the exact byte boundary. |

## Operations that need their first v2 error witness

| Operation | First TypeScript probe | Candidate v2 row to verify |
| --- | --- | --- |
| `predecessors` | Missing node throws `NodeNotFoundError`. | `NODE_NOT_FOUND`. |
| `remove_graph_property` | Empty key succeeds. | Resolve `INVALID_PROPERTY` for malformed keys versus a total delete of absent keys. |
| `node_properties` | Missing node throws `NodeNotFoundError`. | `NODE_NOT_FOUND`. |
| `set_node_property` | Missing node throws `NodeNotFoundError`. | `NODE_NOT_FOUND`, `INVALID_PROPERTY`, `PROPERTY_LIMIT_EXCEEDED`. Check simultaneous invalid name, key and absent node. |
| `remove_node_property` | Missing node throws `NodeNotFoundError`. | `NODE_NOT_FOUND`. Settle malformed name and key handling. |
| `edge_properties` | An absent edge with a missing endpoint throws `EdgeNotFoundError`. | `EDGE_NOT_FOUND`. |
| `remove_edge_property` | An absent edge with a missing endpoint throws `EdgeNotFoundError`. | `EDGE_NOT_FOUND`. Settle malformed key handling. Keep the `weight` reset behavior. |
| `transitive_dependents` | Missing node throws `NodeNotFoundError`. | `NODE_NOT_FOUND`. |
| `affected_nodes` | A set of 65,537 unknown names succeeds. | `NODE_LIMIT_EXCEEDED` for an input above the graph's `max_nodes` per v1 §6. Check counting before filtering unknown names and deduplicating. |
| `remove_labeled_node` | Missing node throws `NodeNotFoundError`. | `NODE_NOT_FOUND`. Settle malformed name handling alongside `remove_node`. |
| `edge_labels` | Missing endpoint throws `NodeNotFoundError`. Existing endpoints with an absent pair return an empty set. | Clarify the missing-endpoint code. v1 §5 assigns `EDGE_NOT_FOUND` to edge lookups with absent endpoints. `labels_of_an_unconnected_pair` verifies that existing endpoints with no pair still return an empty list. |
| `labeled_successors` | Missing node throws `NodeNotFoundError` even with a label filter. | `NODE_NOT_FOUND`. Decide whether a malformed filter label is rejected or matches nothing. |
| `labeled_predecessors` | Missing node throws `NodeNotFoundError` even with a label filter. | `NODE_NOT_FOUND`. Use the same label-filter rule as `labeled_successors`. |
| `to_mermaid` | Missing initial node throws `NodeNotFoundError`. An invalid direction takes priority. | `INVALID_OPTION`, `NODE_NOT_FOUND`, `OUTPUT_LIMIT_EXCEEDED`. |
| `labeled_to_dot` | Missing initial node throws `NodeNotFoundError` through the shared DOT renderer. | `INVALID_OPTION`, `NODE_NOT_FOUND`, `OUTPUT_LIMIT_EXCEEDED`. |
| `labeled_to_mermaid` | Missing initial node throws `NodeNotFoundError` through the shared Mermaid renderer. | `INVALID_OPTION`, `NODE_NOT_FOUND`, `OUTPUT_LIMIT_EXCEEDED`. |
| `labeled_to_ascii_table` | A one-byte budget throws `OutputLimitExceededError`. A budget above the maximum throws `InvalidOptionError`. | `INVALID_OPTION`, `OUTPUT_LIMIT_EXCEEDED`. |

## Verification before generating the package roles

1. Resolve the open name, key, label-filter and missing-endpoint rules in the source contract. Keep graph lookup behavior that existing v1 witnesses establish. If malformed graph-property removal has no legitimate error, decide the operation's result shape explicitly before generating an `errors` row.
2. Port the v1 examples and input rejections. Add one witness for each newly authorized operation and code pair. Check disputed precedence with simultaneous failures. For example, the legacy DOT renderer refuses an invalid direction before a missing initial node, but checks a disallowed attribute on an existing node after the missing initial node. The v1 contract says options precede node references.
3. Run the checked example and reject cases against the actual TypeScript implementation. For mutators, assert that state and property accounting remain the same after every refusal, including injected faults before commit. Assert the closed error identity. Check that input strings and counts stay out of payload fields, messages and stacks.
4. Compare the first generated code and ordinal table with the committed v1 DG-001 through DG-014 baseline. Compare subsequent tables with the prior approved release. Generate the contracts, implementation scaffold when requested, and test kit from the approved v2 Warrant. Exercise the implementation at its normal entry point. Leave contract validation in the graph lane where the type-only adapter can observe it.
5. Rebuild `state-machine`, `cli-builder` and `doc-shard` through the actual graph package roles. Publication requires verification of the exact package artifact in a clean consumer.
