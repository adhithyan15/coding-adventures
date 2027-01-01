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
#[kani::unwind(25)]
fn symbolic_wire_admission_is_safe() {
    const MAX_MODULE_BYTES: usize = 24;
    let module_bytes: [u8; MAX_MODULE_BYTES] = kani::any();
    let module_size: usize = kani::any();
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
#[kani::unwind(10)]
fn admitted_paths_stay_on_boundaries_and_within_stack() {
    const MAX_CODE_BYTES: usize = 8;
    const MAX_EXECUTED_INSTRUCTIONS: usize = 5;
    let code_bytes: [u8; MAX_CODE_BYTES] = kani::any();
    let code_size: usize = kani::any();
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

    // Decode a separate boundary map. The end sentinel halts without
    // decoding an instruction and is also a legal branch destination.
    let mut boundaries = [false; MAX_CODE_BYTES + 1];
    let mut instruction_index = 0;
    while instruction_index < code_size {
        boundaries[instruction_index] = true;
        let (_, next_instruction) = decode_next(module.code, instruction_index).unwrap();
        instruction_index = next_instruction;
    }
    boundaries[code_size] = true;

    instruction_index = 0;
    let mut stack_depth = i16::from(module.flags != 0);
    for _ in 0..MAX_EXECUTED_INSTRUCTIONS {
        assert!(instruction_index <= code_size);
        assert!(boundaries[instruction_index]);
        if instruction_index == code_size {
            break;
        }
        let (instruction, next_instruction) = decode_next(module.code, instruction_index).unwrap();
        if let Some(capability_id) = called_capability(instruction) {
            assert!(board_capabilities.runs_call(capability_id));
        }
        let (pops, pushes) = stack_effect(instruction);
        assert!(stack_depth >= pops);
        stack_depth = stack_depth - pops + pushes;
        assert!(stack_depth <= i16::from(module.max_stack));

        // Either conditional outcome is permitted. A type or hardware
        // fault in the real interpreter can only shorten an explored path.
        let branch_offset = match instruction {
            Op::JumpS8(offset) => Some(offset),
            Op::JumpIfTrueS8(offset) | Op::JumpIfFalseS8(offset) if kani::any() => Some(offset),
            Op::Halt | Op::ReturnTop => break,
            _ => None,
        };
        instruction_index = next_instruction;
        if let Some(offset) = branch_offset {
            instruction_index = instruction_index
                .checked_add_signed(isize::from(offset))
                .unwrap();
        }
        assert!(instruction_index <= code_size && boundaries[instruction_index]);
    }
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
