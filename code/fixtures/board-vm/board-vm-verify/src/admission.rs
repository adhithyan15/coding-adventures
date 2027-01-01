use board_vm_ir::{
    FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, FeatureSet, Module, Op, ValidateError,
    called_capability, decode_next, parse_module, stack_effect, validate,
};

fn admit(
    module_bytes: &[u8],
    board_capabilities: FeatureSet,
    stack_slots: u8,
) -> Option<Module<'_>> {
    let module = parse_module(module_bytes).ok()?;
    validate(&module, board_capabilities, stack_slots).ok()?;
    Some(module)
}

#[kani::proof]
#[kani::unwind(8)]
fn symbolic_wire_admission_is_safe() {
    const MAX_MODULE_BYTES: usize = 16;
    let module_bytes: [u8; MAX_MODULE_BYTES] = kani::any();
    let module_size = usize::from(kani::any::<u8>());
    kani::assume(module_size <= MAX_MODULE_BYTES);
    let board_capabilities = FeatureSet::from_bits(kani::any());
    let stack_slots = if kani::any() { 16 } else { 32 };
    // Calling both production stages makes Kani check their own indexing,
    // arithmetic, and panic paths even when the bytes fail admission.
    let _ = admit(
        &module_bytes[..module_size],
        board_capabilities,
        stack_slots,
    );
}

#[kani::proof]
#[kani::unwind(6)]
fn wire_parser_safety() {
    const MAX_MODULE_BYTES: usize = 24;
    let module_bytes: [u8; MAX_MODULE_BYTES] = kani::any();
    let module_size = usize::from(kani::any::<u8>());
    kani::assume(module_size <= MAX_MODULE_BYTES);
    if let Ok(module) = parse_module(&module_bytes[..module_size]) {
        // A successful BVM1 wire parse consumes at least the eight-byte
        // header and two one-byte lengths before handing off its slices.
        assert!(module.code.len() + module.const_pool.len() + 10 <= module_size);
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn validation_safety_after_wire_parse() {
    const MAX_PAYLOAD_BYTES: usize = 6;
    let code_bytes: [u8; MAX_PAYLOAD_BYTES] = kani::any();
    let constant_bytes: [u8; MAX_PAYLOAD_BYTES] = kani::any();
    let code_size = usize::from(kani::any::<u8>());
    let constant_size = usize::from(kani::any::<u8>());
    kani::assume(code_size + constant_size <= MAX_PAYLOAD_BYTES);
    let module = Module {
        flags: kani::any::<u8>() & 7,
        max_stack: kani::any(),
        code: &code_bytes[..code_size],
        const_pool: &constant_bytes[..constant_size],
    };
    // Enabling all registered capabilities covers every continuation.
    // Smaller capability sets only add early returns from validation.
    let stack_slots = if kani::any() { 16 } else { 32 };
    let _ = validate(&module, FeatureSet::REGISTERED, stack_slots);
}

#[kani::proof]
#[kani::unwind(7)]
fn admitted_paths_stay_on_boundaries_and_within_stack() {
    const MAX_CODE_BYTES: usize = 6;
    const MAX_EXECUTED_INSTRUCTIONS: usize = 5;
    let code_bytes: [u8; MAX_CODE_BYTES] = kani::any();
    let code_size = usize::from(kani::any::<u8>());
    kani::assume(code_size <= MAX_CODE_BYTES);
    let module = Module {
        flags: if kani::any() {
            FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES
        } else {
            0
        },
        max_stack: kani::any(),
        code: &code_bytes[..code_size],
        const_pool: &[],
    };
    let board_capabilities = FeatureSet::from_bits(kani::any());
    if validate(&module, board_capabilities, 16).is_err() {
        return;
    }

    // Decode once into a random-access map. The real validator uses rolling
    // windows. Keeping the oracle independent also avoids re-decoding the
    // entire opcode table on each symbolic visit to the same instruction.
    let mut instructions = [None; MAX_CODE_BYTES];
    let mut instruction_index = 0;
    while instruction_index < code_size {
        let (instruction, next_instruction) = decode_next(module.code, instruction_index).unwrap();
        let (pops, pushes) = stack_effect(instruction);
        let flow = match instruction {
            Op::JumpS8(offset) => Flow::Jump(offset),
            Op::JumpIfTrueS8(offset) | Op::JumpIfFalseS8(offset) => Flow::Branch(offset),
            Op::Halt | Op::ReturnTop => Flow::Halt,
            _ => Flow::Next,
        };
        instructions[instruction_index] = Some(InstructionFacts {
            next_instruction,
            pops,
            pushes,
            flow,
            capability: called_capability(instruction),
        });
        instruction_index = next_instruction;
    }

    instruction_index = 0;
    let mut stack_depth = i16::from(module.flags != 0);
    for _ in 0..MAX_EXECUTED_INSTRUCTIONS {
        assert!(instruction_index <= code_size);
        if instruction_index == code_size {
            break;
        }
        let instruction = instructions[instruction_index].expect("valid instruction boundary");
        if let Some(capability) = instruction.capability {
            assert!(board_capabilities.runs_call(capability));
        }
        assert!(stack_depth >= instruction.pops);
        stack_depth = stack_depth - instruction.pops + instruction.pushes;
        assert!(stack_depth <= i16::from(module.max_stack));

        // A runtime fault can only shorten a path. Exploring either branch
        // outcome avoids assumptions about values returned by the hardware.
        let branch_offset = match instruction.flow {
            Flow::Jump(offset) => Some(offset),
            Flow::Branch(offset) if kani::any() => Some(offset),
            Flow::Halt => break,
            _ => None,
        };
        instruction_index = instruction.next_instruction;
        if let Some(offset) = branch_offset {
            instruction_index = instruction_index
                .checked_add_signed(isize::from(offset))
                .unwrap();
        }
        assert!(
            instruction_index == code_size
                || (instruction_index < code_size && instructions[instruction_index].is_some())
        );
    }
}

#[derive(Clone, Copy)]
struct InstructionFacts {
    next_instruction: usize,
    pops: i16,
    pushes: i16,
    flow: Flow,
    capability: Option<u16>,
}

#[derive(Clone, Copy)]
enum Flow {
    Next,
    Jump(i8),
    Branch(i8),
    Halt,
}

#[kani::proof]
#[kani::unwind(6)]
fn growing_loop_is_rejected() {
    let module = Module {
        flags: 0,
        max_stack: 1,
        code: &[0x11, 0x30, 0xfd], // PUSH_TRUE; JUMP -3
        const_pool: &[],
    };
    assert_eq!(
        validate(&module, FeatureSet::EMPTY, 16),
        Err(ValidateError::StackDepthMismatch(0))
    );
}

#[kani::proof]
#[kani::unwind(6)]
fn mutation_text_order_accepts_growing_loop() {
    let code = [0x11, 0x30, 0xfd];
    let mut stack_depth = 0;
    let mut instruction_index = 0;
    while instruction_index < code.len() {
        let (instruction, next_instruction) = decode_next(&code, instruction_index).unwrap();
        let (pops, pushes) = stack_effect(instruction);
        if stack_depth < pops || stack_depth - pops + pushes > 1 {
            return;
        }
        stack_depth = stack_depth - pops + pushes;
        instruction_index = next_instruction;
    }
    // Mutation: the legacy rule ignored branch edges. Two passes through
    // the actual target at zero require two stack slots.
    let (pops, pushes) = stack_effect(decode_next(&code, 0).unwrap().0);
    assert!(
        stack_depth - pops + pushes <= 1,
        "legacy guard admitted a depth-growing loop"
    );
}
