# merkle-tree

Reusable Merkle tree primitive with inclusion proofs ([MERKLE00](../../../../specs/MERKLE00-merkle-tree.md)).

The hash function is injected, so this crate has no algorithm opinions and
no dependencies: leaf hash is `H(0x00 || data)`, node hash is
`H(0x01 || left || right)`, odd levels duplicate their last node, and an
empty leaf set is an explicit error. Proofs carry sibling hashes with
left/right directions; verification recomputes and compares, failing
closed on hostile bytes.

```rust
use coding_adventures_merkle_tree::{HashFn, MerkleTree};

let tree = MerkleTree::new(
    &[b"a".to_vec(), b"b".to_vec()],
    HashFn::new(32, |data| vec![data.len() as u8; 32]).unwrap(),
)
.unwrap();
let proof = tree.prove(0).unwrap();
assert!(tree.verify(tree.root(), b"a", &proof));
```
