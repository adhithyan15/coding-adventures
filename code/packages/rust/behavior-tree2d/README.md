# behavior-tree2d

Deterministic, pure-integer 2D behavior tree engine (`ITEM-50`) for AI and entity decision logic.

## Features

- **Pure Tier 0 Rust**: `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero floating-point arithmetic, zero heap allocation on hot paths, and only `coding_adventures_sha256` as a workspace dependency.
- **Fixed-Capacity `BehaviorTree`**:
  - `MAX_NODES = 64`, `MAX_DEPTH = 16`, `MAX_VISIT_BUDGET = 128`, `MAX_BLACKBOARD_KEYS = 32`.
  - Node kinds: `Sequence`, `Selector`, `Inverter`, `Repeat(u16)`, `Cooldown(u32)`, `Condition(key, op, rhs)`, `Action(action_id)`.
- **Pure-Integer `Blackboard`**: 32 `i32` slots with canonical `PartialEq`/`Eq` over live state.
- **Strict `CWE-835` Guards**: Iterative `validate()` and `decode_tree()` reject cycles, self-loops, shared nodes, unreachable nodes, out-of-bounds indices, and depth > 16; `tick()` enforces `MAX_VISIT_BUDGET = 128`.
- **Canonical `GBT1` Binary Codec**: `encode_tree`, `decode_tree`, `from_snapshot`, and `tree_digest` with trailing SHA-256 checksum and atomic destination preservation on error.

## Usage

```rust
use behavior_tree2d::{BehaviorTree, Blackboard, CompareOp, NodeStatus, tick};

let mut tree = BehaviorTree::new();
let cond = tree.add_condition(0, CompareOp::Gt, 10).unwrap();
let act = tree.add_action(1).unwrap();
let seq = tree.add_sequence(&[cond, act]).unwrap();
tree.set_root(seq).unwrap();
tree.validate().unwrap();

let mut bb = Blackboard::new();
bb.set(0, 25).unwrap();
let mut handler = |_id: u32, _bb: &mut Blackboard, _t: u32| NodeStatus::Success;
assert_eq!(tick(&mut tree, &mut bb, &mut handler, 0), Ok(NodeStatus::Success));
```
