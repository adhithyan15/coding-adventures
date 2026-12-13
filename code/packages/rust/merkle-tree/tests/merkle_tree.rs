//! Merkle tree tests: known-answer vectors, round trips, tamper refusal.
//!
//! Roots and the leaf-2 proof below are independent vectors generated with
//! Python hashlib (not this crate): leaves `a`, `bb`, `ccc`, `dddd`,
//! `eeeee`, leaf `H(0x00 || data)`, node `H(0x01 || left || right)`, odd
//! duplication. A tampered byte anywhere must refuse, never panic.

use coding_adventures_merkle_tree::{HashFn, MerkleError, MerkleTree};
use coding_adventures_sha256::sha256;

fn sha256_fn() -> HashFn {
    HashFn::new(32, |data| sha256(data).to_vec()).unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn leaves() -> Vec<Vec<u8>> {
    ["a", "bb", "ccc", "dddd", "eeeee"]
        .iter()
        .map(|s| s.as_bytes().to_vec())
        .collect()
}

#[test]
fn empty_leaf_set_is_an_explicit_error() {
    let empty: Vec<Vec<u8>> = Vec::new();
    assert!(matches!(
        MerkleTree::new(&empty, sha256_fn()),
        Err(MerkleError::EmptyTree)
    ));
}

#[test]
fn known_answer_roots_match_hashlib() {
    let all = leaves();
    let cases = [
        (
            1usize,
            "022a6979e6dab7aa5ae4c3e5e45f7e977112a7e63593820dbec1ec738a24f93c",
        ),
        (
            2,
            "3ea3f8423cf12b1398d6e9b468114e368fceab86b53bcc57adb29a1564c0226d",
        ),
        (
            3,
            "37200fad3469f595963f9eb71ae8557270c08e459c72ca0c7e14682021842c3e",
        ),
        (
            5,
            "1b4edffbe5a15a8d92743cb4aac67957a008289c5119bcf25b22816bbfe0b2a8",
        ),
    ];
    for (n, want) in cases {
        let tree = MerkleTree::new(&all[..n], sha256_fn()).unwrap();
        assert_eq!(hex(tree.root()), want, "n = {n}");
    }
}

#[test]
fn known_answer_proof_verifies() {
    let all = leaves();
    let tree = MerkleTree::new(&all, sha256_fn()).unwrap();
    let proof = tree.prove(2).unwrap();
    let want = [
        (
            "d11edf2b22a5e116c89e7242dbfce68bfa304f2e9b9533b5a8ba24a9db30fe28",
            false,
        ),
        (
            "3ea3f8423cf12b1398d6e9b468114e368fceab86b53bcc57adb29a1564c0226d",
            true,
        ),
        (
            "fe749db58c7648ab21ca44b34dd0962d94594b136ac48a4b3731560c95e9c295",
            false,
        ),
    ];
    assert_eq!(proof.siblings.len(), want.len());
    for ((hash, left), (hex_want, left_want)) in proof.siblings.iter().zip(want.iter()) {
        assert_eq!(hex(hash), *hex_want);
        assert_eq!(left, left_want);
    }
    assert!(tree.verify(tree.root(), b"ccc", &proof));
}

#[test]
fn out_of_range_prove_is_typed() {
    let tree = MerkleTree::new(&leaves()[..2], sha256_fn()).unwrap();
    match tree.prove(2) {
        Err(MerkleError::IndexOutOfRange { index, leaves }) => {
            assert_eq!((index, leaves), (2, 2));
        }
        other => panic!("expected IndexOutOfRange, got {other:?}"),
    }
}

#[test]
fn tampered_proofs_refuse_without_panicking() {
    let all = leaves();
    let tree = MerkleTree::new(&all, sha256_fn()).unwrap();
    let root = tree.root().to_vec();
    let good = tree.prove(2).unwrap();
    assert!(tree.verify(&root, b"ccc", &good));

    let mut flipped = good.clone();
    flipped.siblings[0].0[0] ^= 0x01;
    assert!(!tree.verify(&root, b"ccc", &flipped));

    assert!(!tree.verify(&root, b"ccd", &good));
    assert!(!tree.verify(b"wrong-root-32-bytes-padding!!!!!", b"ccc", &good));

    let mut truncated = good.clone();
    truncated.siblings.pop();
    assert!(!tree.verify(&root, b"ccc", &truncated));

    let mut extended = good.clone();
    extended.siblings.push((vec![0u8; 32], false));
    assert!(!tree.verify(&root, b"ccc", &extended));

    let mut short = good;
    short.siblings[1].0.pop();
    assert!(!tree.verify(&root, b"ccc", &short));
}

#[test]
fn round_trip_every_leaf_for_small_trees() {
    for n in 1..=16usize {
        let leaves: Vec<Vec<u8>> = (0..n)
            .map(|i| format!("leaf-{i:02}").into_bytes())
            .collect();
        let tree = MerkleTree::new(&leaves, sha256_fn()).unwrap();
        let root = tree.root().to_vec();
        assert_eq!(tree.len(), n);
        for (i, leaf) in leaves.iter().enumerate() {
            let proof = tree.prove(i).unwrap();
            assert!(tree.verify(&root, leaf, &proof), "n={n} i={i}");
        }
    }
}

#[test]
fn bad_provider_sizes_refuse_typed() {
    assert!(HashFn::new(0, |data| data.to_vec()).is_err());
    let lying = HashFn::new(32, |_| vec![0u8; 16]).unwrap();
    assert!(MerkleTree::new(&[b"x".to_vec()], lying).is_err());
}
