use matrix_ir::{DType, Graph, GraphBuilder, Shape, Tensor, TensorId};
use matrix_ir_json::{
    decode, decode_inference_manifest, encode, encode_inference_manifest, InferenceManifest,
};

const WITNESS: &str =
    include_str!("../../../../specs/fixtures/matrix-inference-v1/named-affine.json");
const BASE: &str = include_str!(
    "../../../../specs/fixtures/backend-parity-v1/matrix-ir/00-dense-batch.graph.json"
);

fn wrap(graph: &Graph, input: &str, output: &str) -> String {
    format!(
        r#"{{"manifest_version":1,"graph":{},"input_names":{input},"output_names":{output}}}"#,
        encode(graph)
    )
}

#[test]
fn shared_affine_keeps_canonical_graph_bits_aliases_and_order() {
    let parsed = decode_inference_manifest(WITNESS).unwrap();
    let mut expected = decode(BASE).unwrap();
    expected.outputs.push(expected.outputs[0]);
    assert_eq!(parsed.graph().to_bytes(), expected.to_bytes());

    let inputs = parsed.input_bindings().collect::<Vec<_>>();
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].name, "reading");
    assert_eq!(inputs[0].tensor.id, TensorId(0));
    assert_eq!(inputs[0].tensor.dtype, DType::F32);
    assert_eq!(inputs[0].tensor.shape, Shape::from(&[3, 1]));
    assert_eq!(inputs[0].byte_len, 12);
    let outputs = parsed.output_bindings().collect::<Vec<_>>();
    assert_eq!(
        outputs.iter().map(|b| b.name).collect::<Vec<_>>(),
        ["prediction", "summary"]
    );
    assert_eq!(outputs[0].tensor, outputs[1].tensor);
    let canonical = encode_inference_manifest(&parsed).unwrap();
    assert_eq!(
        encode_inference_manifest(&decode_inference_manifest(&canonical).unwrap()).unwrap(),
        canonical
    );
}

#[test]
fn accepts_a_literal_only_scalar_and_zero_extent() {
    let mut graph = GraphBuilder::new();
    let scalar = graph.constant(
        DType::F64,
        Shape::scalar(),
        (-0.0_f64).to_le_bytes().to_vec(),
    );
    let empty = graph.constant(DType::F32, Shape::from(&[0, 1]), vec![]);
    graph.output(&scalar);
    graph.output(&empty);
    let spec = InferenceManifest::new(
        graph.build().unwrap(),
        vec![],
        vec!["scalar".into(), "empty".into()],
    )
    .unwrap();
    let read = decode_inference_manifest(&encode_inference_manifest(&spec).unwrap()).unwrap();
    assert_eq!(read.input_bindings().count(), 0);
    assert_eq!(
        read.output_bindings()
            .map(|b| b.byte_len)
            .collect::<Vec<_>>(),
        [8, 0]
    );
    assert_eq!(read.graph().constants[0].bytes, (-0.0_f64).to_le_bytes());
}

#[test]
fn rejects_unknown_repeated_and_mismatched_bindings() {
    let graph = decode(BASE).unwrap();
    let ordinary = wrap(&graph, r#"["x"]"#, r#"["x"]"#);
    assert!(
        decode_inference_manifest(&ordinary).is_ok(),
        "distinct input/output namespaces"
    );
    for mutation in [
        ordinary.replacen("\"manifest_version\":1", "\"manifest_version\":2", 1),
        ordinary.replacen("\"manifest_version\":1", "\"manifest_version\":1.0", 1),
        ordinary.replacen(
            "\"manifest_version\":1",
            "\"manifest_version\":1,\"manifest_version\":1",
            1,
        ),
        ordinary.replacen(
            "\"manifest_version\":1",
            "\"manifest_version\":1,\"backend\":\"cpu\"",
            1,
        ),
        wrap(&graph, "[]", r#"["y"]"#),
        wrap(&graph, r#"[""]"#, r#"["y"]"#),
        wrap(&graph, "[true]", r#"["y"]"#),
        wrap(&graph, &format!(r#"["{}"]"#, "é".repeat(65)), r#"["y"]"#),
    ] {
        assert!(
            decode_inference_manifest(&mutation).is_err(),
            "accepted {mutation}"
        );
    }
    let mut aliases = graph.clone();
    aliases.outputs.push(aliases.outputs[0]);
    assert!(decode_inference_manifest(&wrap(&aliases, r#"["x"]"#, r#"["same","same"]"#)).is_err());
    let ambiguous = ordinary.replacen(
        "\"matrix_ir_version\":1",
        "\"matrix_ir_version\":1,\"matrix_ir_version\":9",
        1,
    );
    assert!(decode_inference_manifest(&ambiguous).is_err());
    assert!(decode_inference_manifest("{}").is_err());
    assert!(decode_inference_manifest(&format!("{ordinary} false")).is_err());
}

#[test]
fn manifest_closes_embedded_graph_schema_without_changing_raw_decode() {
    let graph = decode(BASE).unwrap();
    let expected = graph.to_bytes();
    let source = encode(&graph);
    let wrap_source = |json: &str| {
        format!(
            r#"{{"manifest_version":1,"graph":{json},"input_names":["x"],"output_names":["y"]}}"#
        )
    };
    for (field, extra) in [
        (r#""matrix_ir_version":1"#, r#","backend":"cpu""#),
        (r#""id":0"#, r#","layout":"row-major""#),
        (r#""kind":"MatMul""#, r#","lhs":0"#),
        (r#""tensor_id":1"#, r#","training":false"#),
    ] {
        let changed = source.replacen(field, &format!("{field}{extra}"), 1);
        assert_ne!(changed, source);
        assert_eq!(decode(&changed).unwrap().to_bytes(), expected);
        assert!(
            decode_inference_manifest(&wrap_source(&changed)).is_err(),
            "accepted extra member {extra}"
        );
    }

    let alternate = source
        .replacen(r#""id":0,"dtype":"f32""#, r#""dtype":"f32","id":0"#, 1)
        .replace("0000803f", "0000803F");
    assert_ne!(source, alternate);
    let manifest = decode_inference_manifest(&wrap_source(&alternate)).unwrap();
    assert_eq!(manifest.graph().to_bytes(), expected);
}

#[test]
fn malformed_manifest_does_not_invoke_panic_hook() {
    const CHILD_ENV: &str = "MATRIX_INFERENCE_MALFORMED_CHILD";
    if std::env::var_os(CHILD_ENV).is_some() {
        for text in ["{invalid", r#"{"manifest_version":1,}"#] {
            assert!(decode_inference_manifest(text).is_err());
        }
        return;
    }

    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "malformed_manifest_does_not_invoke_panic_hook"])
        .args(["--nocapture"])
        .env(CHILD_ENV, "1")
        .output()
        .unwrap();
    assert!(child.status.success(), "{child:?}");
    assert!(
        child.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn rejects_const_table_mismatch_duplicate_producers_and_undeclared_tensors() {
    let source = decode(BASE).unwrap();
    let make = |g| decode_inference_manifest(&wrap(g, r#"["x"]"#, r#"["y"]"#));
    let mut invalid = source.clone();
    invalid.constants[0].tensor.id = TensorId(u32::MAX);
    assert!(make(&invalid).is_err());
    let mut invalid = source.clone();
    invalid.constants[0].tensor.shape = Shape::from(&[1, 1, 1]);
    assert!(make(&invalid).is_err());
    let mut invalid = source.clone();
    invalid.ops.push(invalid.ops[0].clone());
    assert!(make(&invalid).is_err());
    let mut invalid = source.clone();
    invalid
        .tensors
        .push(Tensor::new(TensorId(5), DType::U8, Shape::scalar()));
    assert!(make(&invalid).is_err());
    let mut invalid = source.clone();
    invalid.outputs[0] = TensorId(5);
    assert!(make(&invalid).is_err());
    let mut invalid = source.clone();
    invalid.inputs[0] = invalid.tensors[1].clone();
    assert!(make(&invalid).is_err());
}

#[test]
fn rejects_large_text_arithmetic_and_explicit_duplicate_axes() {
    let source = decode(BASE).unwrap();
    assert!(
        decode_inference_manifest(&format!("{}{}", " ".repeat(2 * 1024 * 1024), WITNESS)).is_err()
    );
    assert!(decode_inference_manifest(&format!(
        r#"{{"graph":[{}]}}"#,
        "0,".repeat(128 * 1024) + "0"
    ))
    .is_err());

    let mut graph = GraphBuilder::new();
    let above = graph.input(DType::F32, Shape::from(&[4 * 1024 * 1024 + 1]));
    graph.output(&above);
    assert!(
        InferenceManifest::new(graph.build().unwrap(), vec!["x".into()], vec!["y".into()]).is_err()
    );

    let mut graph = GraphBuilder::new();
    let x = graph.input(DType::F32, Shape::from(&[2, 2]));
    let y = graph.reduce_mean(&x, vec![0, 0], false);
    graph.output(&y);
    assert!(
        InferenceManifest::new(graph.build().unwrap(), vec!["x".into()], vec!["y".into()]).is_err()
    );

    let mut graph = source;
    graph.tensors[0].shape = Shape::from(&[u32::MAX, u32::MAX, 2]);
    assert!(decode_inference_manifest(&wrap(&graph, r#"["x"]"#, r#"["y"]"#)).is_err());
}

#[test]
fn output_aliases_count_at_each_readback_position() {
    let mut builder = GraphBuilder::new();
    let slab = builder.input(DType::F32, Shape::from(&[4 * 1024 * 1024]));
    for _ in 0..4 {
        builder.output(&slab);
    }
    let base = builder.build().unwrap();
    let names = (0..4)
        .map(|index| format!("out-{index}"))
        .collect::<Vec<_>>();
    let valid = InferenceManifest::new(base.clone(), vec!["slab".into()], names.clone()).unwrap();
    assert_eq!(
        valid
            .output_bindings()
            .map(|binding| binding.byte_len)
            .sum::<u64>(),
        64 * 1024 * 1024
    );
    let mut above = base;
    above.outputs.push(slab.id);
    let mut too_many = names;
    too_many.push("extra".into());
    assert!(InferenceManifest::new(above, vec!["slab".into()], too_many).is_err());
}

#[test]
fn binding_names_have_portable_equality_across_languages() {
    let mut graph = decode(BASE).unwrap();
    graph.outputs.push(graph.outputs[0]);
    let ambiguous = wrap(&graph, r#"["input"]"#, r#"["é","e\u0301"]"#);
    assert!(decode_inference_manifest(&ambiguous).is_err());

    assert!(InferenceManifest::new(
        graph.clone(),
        vec!["input with space".into()],
        vec!["sample.out".into(), "sample_out".into()],
    )
    .is_err());

    let portable = wrap(&graph, r#"["input.1"]"#, r#"["Output-main","output_main"]"#);
    let artifact = decode_inference_manifest(&portable).unwrap();
    assert_eq!(
        artifact
            .output_bindings()
            .map(|binding| binding.name)
            .collect::<Vec<_>>(),
        ["Output-main", "output_main"]
    );
}
