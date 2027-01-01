import 'constants.dart';
import 'errors.dart';

/// Closed category tags for the BF03 core-text-v1 opcode table.
enum IrOpCategory {
  constants('constants'),
  memory('memory'),
  arithmetic('arithmetic'),
  comparison('comparison'),
  controlFlow('control_flow'),
  system('system'),
  meta('meta');

  const IrOpCategory(this.id);

  /// Neutral category string matching `compiler-ir-v1/cases.json`.
  final String id;
}

/// Expected operand role for each position in an instruction.
enum IrOperandRole {
  register(operandKindRegister),
  immediate(operandKindImmediate),
  label(operandKindLabel),
  text(operandKindText),
  registerOrImmediate(operandKindRegisterOrImmediate);

  const IrOperandRole(this.tag);

  /// Neutral role tag matching `compiler-ir-v1/cases.json`.
  final String tag;
}

/// Closed table of the 25 BF03 core-text-v1 opcodes in specification order.
enum IrOp {
  loadImm(
    'LOAD_IMM',
    IrOpCategory.constants,
    <IrOperandRole>[IrOperandRole.register, IrOperandRole.immediate],
  ),
  loadAddr(
    'LOAD_ADDR',
    IrOpCategory.constants,
    <IrOperandRole>[IrOperandRole.register, IrOperandRole.label],
  ),
  loadByte(
    'LOAD_BYTE',
    IrOpCategory.memory,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.registerOrImmediate,
    ],
  ),
  storeByte(
    'STORE_BYTE',
    IrOpCategory.memory,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.registerOrImmediate,
    ],
  ),
  loadWord(
    'LOAD_WORD',
    IrOpCategory.memory,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.registerOrImmediate,
    ],
  ),
  storeWord(
    'STORE_WORD',
    IrOpCategory.memory,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.registerOrImmediate,
    ],
  ),
  add(
    'ADD',
    IrOpCategory.arithmetic,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.register,
    ],
  ),
  addImm(
    'ADD_IMM',
    IrOpCategory.arithmetic,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.immediate,
    ],
  ),
  sub(
    'SUB',
    IrOpCategory.arithmetic,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.register,
    ],
  ),
  and(
    'AND',
    IrOpCategory.arithmetic,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.register,
    ],
  ),
  andImm(
    'AND_IMM',
    IrOpCategory.arithmetic,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.immediate,
    ],
  ),
  cmpEq(
    'CMP_EQ',
    IrOpCategory.comparison,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.register,
    ],
  ),
  cmpNe(
    'CMP_NE',
    IrOpCategory.comparison,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.register,
    ],
  ),
  cmpLt(
    'CMP_LT',
    IrOpCategory.comparison,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.register,
    ],
  ),
  cmpGt(
    'CMP_GT',
    IrOpCategory.comparison,
    <IrOperandRole>[
      IrOperandRole.register,
      IrOperandRole.register,
      IrOperandRole.register,
    ],
  ),
  label(
    'LABEL',
    IrOpCategory.controlFlow,
    <IrOperandRole>[IrOperandRole.label],
  ),
  jump(
    'JUMP',
    IrOpCategory.controlFlow,
    <IrOperandRole>[IrOperandRole.label],
  ),
  branchZ(
    'BRANCH_Z',
    IrOpCategory.controlFlow,
    <IrOperandRole>[IrOperandRole.register, IrOperandRole.label],
  ),
  branchNz(
    'BRANCH_NZ',
    IrOpCategory.controlFlow,
    <IrOperandRole>[IrOperandRole.register, IrOperandRole.label],
  ),
  call(
    'CALL',
    IrOpCategory.controlFlow,
    <IrOperandRole>[IrOperandRole.label],
  ),
  ret(
    'RET',
    IrOpCategory.controlFlow,
    <IrOperandRole>[],
  ),
  syscall(
    'SYSCALL',
    IrOpCategory.system,
    <IrOperandRole>[IrOperandRole.immediate],
  ),
  halt(
    'HALT',
    IrOpCategory.system,
    <IrOperandRole>[],
  ),
  nop(
    'NOP',
    IrOpCategory.meta,
    <IrOperandRole>[],
  ),
  comment(
    'COMMENT',
    IrOpCategory.meta,
    <IrOperandRole>[IrOperandRole.text],
  );

  const IrOp(this.irName, this.category, this.roles);

  /// Exact case-sensitive canonical opcode name.
  final String irName;

  /// Neutral category annotation.
  final IrOpCategory category;

  /// Positional operand roles required by this opcode.
  final List<IrOperandRole> roles;

  /// Whether this opcode carries the metadata sentinel ID (`-1`).
  ///
  /// Only `LABEL` and `COMMENT` carry `-1`; `NOP` requires an ordinary ID.
  bool get usesSentinelId => this == IrOp.label || this == IrOp.comment;

  static final Map<String, IrOp> _byName = <String, IrOp>{
    for (final op in IrOp.values) op.irName: op,
  };

  /// Looks up a closed core opcode by exact case-sensitive [name].
  ///
  /// Throws [CompilerIrException.invalidOpcode] if unrecognized.
  static IrOp fromName(String name) {
    final op = _byName[name];
    if (op == null) {
      throw const CompilerIrException.invalidOpcode();
    }
    return op;
  }

  /// Looks up a closed core opcode by exact case-sensitive [name], or `null`.
  static IrOp? tryFromName(String name) => _byName[name];
}
