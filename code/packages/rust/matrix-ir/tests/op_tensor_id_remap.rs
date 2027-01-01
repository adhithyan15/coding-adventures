use matrix_ir::{Graph, TensorId};

const OP_TAGS: [u8; 29] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F,
    0x10, 0x11, 0x12, 0x13, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D,
];

/// Write a one-op MX03 graph independently of the encoder and Op accessors.
/// Its ID slots and literal bytes are the oracle. Semantic graph validation
/// is intentionally separate because this transform also handles aliases,
/// sparse old IDs and caller-controlled metadata.
fn wire_op(tag: u8, operands: &[u32], output: u32) -> Vec<u8> {
    fn words(bytes: &mut Vec<u8>, values: &[u32]) {
        for value in values {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }

    let mut bytes = vec![1, 0, 0, 0, 0, 0, 0, 1, tag];
    if tag == 0x1D {
        let mut count = operands.len();
        while count >= 128 {
            bytes.push((count as u8) | 0x80);
            count >>= 7;
        }
        bytes.push(count as u8);
    }
    words(&mut bytes, operands);
    match tag {
        // Two axes/dimensions with values that could also occur as tensor IDs.
        0x0E..=0x10 => {
            bytes.push(2);
            words(&mut bytes, &[6, 1]);
            bytes.push(1);
        }
        0x11..=0x13 => {
            bytes.push(2);
            words(&mut bytes, &[2, 0]);
        }
        0x1A => bytes.push(0x05),                 // F64
        0x1B => words(&mut bytes, &[0]),          // literal table index
        0x1C => words(&mut bytes, &[3, 2, 7, 4]), // axis, start, end, step
        0x1D => words(&mut bytes, &[2]),          // axis
        _ => {}
    }
    words(&mut bytes, &[output]);
    // One U8 literal, with tensor ID 6, a 4-element shape and four raw bytes.
    bytes.extend_from_slice(&[1, 6, 0, 0, 0, 1, 1, 4, 0, 0, 0, 4, 0x80, 0, 0xFE, 1]);
    bytes
}

fn inputs_for(tag: u8, concat_len: usize) -> usize {
    match tag {
        0x07..=0x0D | 0x15..=0x18 => 2,
        0x19 => 3,
        0x1B => 0,
        0x1D => concat_len,
        _ => 1,
    }
}

fn remap_wire(wire: &[u8], ids: &[Option<TensorId>]) -> Result<Vec<u8>, TensorId> {
    let mut graph = Graph::from_bytes(wire).unwrap();
    assert_eq!(graph.to_bytes(), wire);
    let op = graph.ops.pop().unwrap().try_remap_tensor_ids(ids)?;
    graph.ops.push(op);
    Ok(graph.to_bytes())
}

#[test]
fn all_variants_change_exactly_the_tensor_id_words() {
    let replacements = [19, 0, 87, u32::MAX, 43, 9, 22, 4];
    let ids = replacements.map(|id| Some(TensorId(id)));
    for tag in OP_TAGS {
        let operands = &[5, 1, 6, 4, 2, 5][..inputs_for(tag, 6)];
        let expected_inputs: Vec<_> = operands
            .iter()
            .map(|&old| replacements[old as usize])
            .collect();
        assert_eq!(
            remap_wire(&wire_op(tag, operands, 3), &ids).unwrap(),
            wire_op(tag, &expected_inputs, u32::MAX),
            "op tag {tag:#04x}",
        );
    }
}

#[test]
fn every_missing_position_and_input_output_alias() {
    for tag in OP_TAGS {
        let operands = &[5, 3, 7, 1, 2, 4][..inputs_for(tag, 6)];
        let output = 0;
        let identity = [0, 1, 2, 3, 4, 5, 6, 7].map(|id| Some(TensorId(id)));
        let wire = wire_op(tag, operands, output);
        for (position, &missing) in operands.iter().chain([&output]).enumerate() {
            let make_holes = |from: usize| {
                let mut ids = identity;
                for &id in operands.iter().chain([&output]).skip(from) {
                    ids[id as usize] = None;
                }
                ids
            };
            assert_eq!(
                remap_wire(&wire, &make_holes(position)),
                Err(TensorId(missing))
            );
        }
        assert_eq!(
            remap_wire(&wire, &[]),
            Err(TensorId(*operands.first().unwrap_or(&output)))
        );
    }

    // Duplicate input positions and output alias all retain the same new ID.
    let ids = [None, Some(TensorId(2)), None, Some(TensorId(2))];
    assert_eq!(
        remap_wire(&wire_op(0x1D, &[3, 1, 3, 3], 3), &ids).unwrap(),
        wire_op(0x1D, &[2, 2, 2, 2], 2),
    );
}

#[test]
fn generated_dense_or_sparse_tables_follow_an_ordered_reference_walk() {
    let mut state = 0xbb0a_c535_u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    for round in 0..2048 {
        for tag in OP_TAGS {
            let len = 1 + next() as usize % 32;
            let ids: Vec<_> = (0..len)
                .map(|index| {
                    (round % 2 == 0 || next() & 3 != 0).then_some(TensorId(index as u32 ^ next()))
                })
                .collect();
            let mut old = || {
                if round % 3 == 0 {
                    next() % 40
                } else {
                    next() % len as u32
                }
            };
            let concat_len = 1 + round % 131;
            let operands: Vec<_> = (0..inputs_for(tag, concat_len)).map(|_| old()).collect();
            let output = old();
            let enumerate_entries = |id| {
                ids.iter()
                    .copied()
                    .nth(id as usize)
                    .flatten()
                    .map(|id| id.0)
                    .ok_or(TensorId(id))
            };
            let expected = operands
                .iter()
                .copied()
                .map(enumerate_entries)
                .collect::<Result<Vec<_>, _>>()
                .and_then(|mapped| Ok(wire_op(tag, &mapped, enumerate_entries(output)?)));
            assert_eq!(remap_wire(&wire_op(tag, &operands, output), &ids), expected);
        }
    }

    assert_eq!(
        remap_wire(&wire_op(0x01, &[u32::MAX], 0), &[Some(TensorId(1))]),
        Err(TensorId(u32::MAX)),
    );
}
