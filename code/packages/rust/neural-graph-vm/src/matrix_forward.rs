//! Lower closed NN02 forward bytecode into native, batched F32 columns.

use std::collections::{HashMap, HashSet};

use matrix_ir::{DType, Graph, GraphBuilder, Shape, Tensor, TensorId};

use crate::{Instruction, Module, Opcode};

const MAX_ROWS: u32 = 16_384;
const MAX_INSTRUCTIONS: usize = 4_096;
const MAX_EDGES: usize = 4_096;
const MAX_SUM_OPERANDS: usize = 64;
const MAX_NAME_BYTES: usize = 256;
const MAX_TENSORS: usize = 8_192;
const MAX_COLUMN_ELEMENTS: u64 = 8_388_608;

/// A public name and its tensor in the lowered graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TensorBinding {
    pub name: String,
    pub tensor: TensorId,
}

/// A validated F32 MatrixIR graph, with its stable named column bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatrixForwardGraph {
    pub graph: Graph,
    pub inputs: Vec<TensorBinding>,
    pub outputs: Vec<TensorBinding>,
}

#[derive(Clone, Copy)]
enum Activation {
    None,
    Relu,
    Tanh,
}

/// Normalized source operations carry only their required operands. The
/// lowerer can then use explicit matches without inspecting optional fields.
enum Step<'a> {
    Input {
        dst: &'a str,
        name: &'a str,
    },
    Literal {
        dst: &'a str,
        value: f32,
    },
    Multiply {
        dst: &'a str,
        lhs: &'a str,
        rhs: &'a str,
    },
    Sum {
        dst: &'a str,
        terms: &'a [String],
    },
    Activate {
        dst: &'a str,
        input: &'a str,
        kind: Activation,
    },
    Output {
        name: &'a str,
        input: &'a str,
    },
}

impl Step<'_> {
    fn tensor_budget(&self) -> usize {
        // A literal needs its encoded slot, a Const result and possibly a
        // broadcast column. Reuse and single-row omission only lower the cost.
        match self {
            Step::Input { .. } | Step::Multiply { .. } => 1,
            Step::Literal { .. } => 3,
            Step::Sum { terms, .. } => terms.len() - 1,
            Step::Activate {
                kind: Activation::Relu,
                ..
            } => 4,
            Step::Activate {
                kind: Activation::Tanh,
                ..
            } => 1,
            Step::Activate {
                kind: Activation::None,
                ..
            }
            | Step::Output { .. } => 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Dst,
    InputName,
    OutputName,
    EdgeId,
    Value,
    Left,
    Right,
    Terms,
    Input,
    Activation,
}

fn validate_fields(instruction: &Instruction) -> Result<(), String> {
    use Field::*;
    let actual = [
        (Dst, instruction.dst.is_some()),
        (InputName, instruction.input_name.is_some()),
        (OutputName, instruction.output_name.is_some()),
        (EdgeId, instruction.edge_id.is_some()),
        (Value, instruction.value.is_some()),
        (Left, instruction.left.is_some()),
        (Right, instruction.right.is_some()),
        (Terms, !instruction.inputs.is_empty()),
        (Input, instruction.input.is_some()),
        (Activation, instruction.activation.is_some()),
    ];
    let required: &[Field] = match instruction.op {
        Opcode::LoadInput => &[Dst, InputName],
        Opcode::LoadConst => &[Dst, Value],
        Opcode::LoadEdgeWeight => &[Dst, EdgeId],
        Opcode::Mul => &[Dst, Left, Right],
        Opcode::Add => &[Dst, Terms],
        Opcode::Activate => &[Dst, Input, Activation],
        Opcode::StoreOutput => &[OutputName, Input],
    };
    if actual
        .iter()
        .any(|(field, set)| *set != required.contains(field))
    {
        return Err(format!("malformed {:?} operands", instruction.op));
    }
    Ok(())
}

fn name(value: Option<&str>) -> Result<&str, String> {
    match value {
        Some(text) if !text.is_empty() && text.len() <= MAX_NAME_BYTES => Ok(text),
        _ => Err("expected a nonempty name within the byte limit".into()),
    }
}

fn literal(value: f64) -> Result<f32, String> {
    let rounded = value as f32;
    if !rounded.is_finite() {
        return Err("literal must convert to a finite F32 value".into());
    }
    Ok(rounded)
}

fn decode<'a>(
    instruction: &'a Instruction,
    weights: &HashMap<&str, f32>,
) -> Result<Step<'a>, String> {
    validate_fields(instruction)?;
    let dst = || name(instruction.dst.as_deref());
    let input = || name(instruction.input.as_deref());
    match instruction.op {
        Opcode::LoadInput => Ok(Step::Input {
            dst: dst()?,
            name: name(instruction.input_name.as_deref())?,
        }),
        Opcode::LoadConst => Ok(Step::Literal {
            dst: dst()?,
            value: literal(instruction.value.ok_or("missing literal")?)?,
        }),
        Opcode::LoadEdgeWeight => {
            let edge_id = name(instruction.edge_id.as_deref())?;
            let value = *weights
                .get(edge_id)
                .ok_or_else(|| format!("undefined edge weight {edge_id}"))?;
            Ok(Step::Literal { dst: dst()?, value })
        }
        Opcode::Mul => Ok(Step::Multiply {
            dst: dst()?,
            lhs: name(instruction.left.as_deref())?,
            rhs: name(instruction.right.as_deref())?,
        }),
        Opcode::Add => {
            if instruction.inputs.len() > MAX_SUM_OPERANDS {
                return Err("add exceeds the operand limit".into());
            }
            for term in &instruction.inputs {
                name(Some(term))?;
            }
            Ok(Step::Sum {
                dst: dst()?,
                terms: &instruction.inputs,
            })
        }
        Opcode::Activate => {
            let kind = match instruction.activation.as_deref() {
                Some("none") => Activation::None,
                Some("relu") => Activation::Relu,
                Some("tanh") => Activation::Tanh,
                _ => return Err("unsupported activation for native F32 forward".into()),
            };
            Ok(Step::Activate {
                dst: dst()?,
                input: input()?,
                kind,
            })
        }
        Opcode::StoreOutput => Ok(Step::Output {
            name: name(instruction.output_name.as_deref())?,
            input: input()?,
        }),
    }
}

fn bounded_steps(module: &Module, rows: u32) -> Result<Vec<Step<'_>>, String> {
    if !(1..=MAX_ROWS).contains(&rows) {
        return Err("batch row count exceeds the supported range".into());
    }
    let [forward] = module.functions.as_slice() else {
        return Err("expected one forward function".into());
    };
    if module.magic != "CANN" || module.version != 0 || forward.kind != "forward" {
        return Err("expected a CANN v0 forward module".into());
    }
    if forward.instructions.len() > MAX_INSTRUCTIONS || module.edges.len() > MAX_EDGES {
        return Err("module exceeds the instruction or edge limit".into());
    }
    let mut weights = HashMap::new();
    for edge in &module.edges {
        let id = name(Some(&edge.id))?;
        if weights.insert(id, literal(edge.weight)?).is_some() {
            return Err(format!("duplicate edge weight {id}"));
        }
    }
    let mut steps = Vec::with_capacity(forward.instructions.len());
    let mut tensors = 0;
    for (index, instruction) in forward.instructions.iter().enumerate() {
        let step =
            decode(instruction, &weights).map_err(|err| format!("instruction {index} {err}"))?;
        tensors += step.tensor_budget();
        if tensors > MAX_TENSORS || (tensors as u64) * u64::from(rows) > MAX_COLUMN_ELEMENTS {
            return Err("module exceeds the lowered tensor or column element budget".into());
        }
        steps.push(step);
    }
    Ok(steps)
}

/// Compile one scalar forward bytecode module for a batch of F32 input rows.
///
/// Each ordered input/output binding addresses a `[batch_rows, 1]` graph
/// tensor. Named output aliases can share a tensor. The caller owns execution.
pub fn lower_forward_to_matrix_ir(
    module: &Module,
    batch_rows: u32,
) -> Result<MatrixForwardGraph, String> {
    let steps = bounded_steps(module, batch_rows)?;
    let mut builder = GraphBuilder::new();
    let column = Shape::from(&[batch_rows, 1]);
    let mut input_ids = HashMap::new();
    let mut inputs = Vec::new();

    // MatrixIR reserves its lowest IDs for all inputs. Scan source declarations
    // before emitting any constants, while leaving VM value definitions in
    // bytecode order so an early read still fails.
    for step in &steps {
        if let Step::Input { name, .. } = step {
            input_ids.entry(*name).or_insert_with(|| {
                let tensor = builder.input(DType::F32, column.clone());
                inputs.push(TensorBinding {
                    name: (*name).into(),
                    tensor: tensor.id,
                });
                tensor
            });
        }
    }
    let mut values = HashMap::<&str, Tensor>::new();
    let mut constants = HashMap::<u32, Tensor>::new();
    let mut output_names = HashSet::new();
    let mut output_ids = HashSet::new();
    let mut outputs = Vec::new();

    for step in steps {
        let read = |id| {
            values
                .get(id)
                .ok_or_else(|| format!("undefined bytecode value {id}"))
        };
        let (dst, tensor) = match step {
            Step::Input { dst, name } => (dst, input_ids[name].clone()),
            Step::Literal { dst, value } => (
                dst,
                constant_column(&mut builder, &column, &mut constants, value),
            ),
            Step::Multiply { dst, lhs, rhs } => (dst, builder.mul(read(lhs)?, read(rhs)?)),
            Step::Sum { dst, terms } => {
                let mut ordered = terms.iter().map(String::as_str);
                let first = ordered.next().ok_or("empty sum")?;
                let mut result = read(first)?.clone();
                for term in ordered {
                    result = builder.add(&result, read(term)?);
                }
                (dst, result)
            }
            Step::Activate { dst, input, kind } => {
                let source = read(input)?;
                let activation = match kind {
                    Activation::None => source.clone(),
                    Activation::Relu => {
                        let zero = constant_column(&mut builder, &column, &mut constants, 0.0);
                        builder.max(source, &zero)
                    }
                    Activation::Tanh => builder.tanh(source),
                };
                (dst, activation)
            }
            Step::Output { name, input } => {
                let tensor = read(input)?;
                if !output_names.insert(name) {
                    return Err(format!("duplicate output name {name}"));
                }
                if output_ids.insert(tensor.id) {
                    builder.output(tensor);
                }
                outputs.push(TensorBinding {
                    name: name.into(),
                    tensor: tensor.id,
                });
                continue;
            }
        };
        if values.insert(dst, tensor).is_some() {
            return Err(format!("duplicate bytecode destination {dst}"));
        }
    }
    if outputs.is_empty() {
        return Err("forward module needs an output".into());
    }
    let graph = builder
        .build()
        .map_err(|err| format!("lowered MatrixIR graph invalid: {err:?}"))?;
    Ok(MatrixForwardGraph {
        graph,
        inputs,
        outputs,
    })
}

fn constant_column(
    builder: &mut GraphBuilder,
    column: &Shape,
    cache: &mut HashMap<u32, Tensor>,
    value: f32,
) -> Tensor {
    cache
        .entry(value.to_bits())
        .or_insert_with(|| {
            let scalar = builder.constant(
                DType::F32,
                Shape::from(&[1, 1]),
                value.to_le_bytes().to_vec(),
            );
            if &scalar.shape == column {
                scalar
            } else {
                builder.broadcast(&scalar, column.clone())
            }
        })
        .clone()
}
