/// Static, payload-blind diagnostics for the BF03 core-text-v1 compiler IR.
///
/// Standing Rule #20: Every error identifier, message, and placeholder is
/// centralized in this file so operational code carries no inline diagnostic
/// strings and never reflects caller labels, opcodes, comments, or numbers.
library;

/// Error identifiers.
const String errorIdInvalidProgram = 'invalid-program';
const String errorIdInvalidVersion = 'invalid-version';
const String errorIdInvalidIdentifier = 'invalid-identifier';
const String errorIdInvalidDataDecl = 'invalid-data-decl';
const String errorIdInvalidOpcode = 'invalid-opcode';
const String errorIdInvalidOperand = 'invalid-operand';
const String errorIdInvalidInstructionId = 'invalid-instruction-id';
const String errorIdDuplicateLabel = 'duplicate-label';
const String errorIdBudgetExceeded = 'budget-exceeded';
const String errorIdInvalidText = 'invalid-text';
const String errorIdInvalidIdSequence = 'invalid-id-sequence';
const String errorIdInvalidCorpus = 'invalid-corpus';

/// Static payload-blind diagnostic messages.
const String messageInvalidProgram = 'Invalid compiler IR program structure.';
const String messageInvalidVersion = 'Unsupported compiler IR version.';
const String messageInvalidIdentifier = 'Invalid compiler IR identifier.';
const String messageInvalidDataDecl = 'Invalid compiler IR data declaration.';
const String messageInvalidOpcode = 'Unknown or invalid compiler IR opcode.';
const String messageInvalidOperand = 'Invalid compiler IR operand.';
const String messageInvalidInstructionId =
    'Invalid or duplicate compiler IR instruction ID.';
const String messageDuplicateLabel = 'Duplicate compiler IR label definition.';
const String messageBudgetExceeded = 'Compiler IR budget limit exceeded.';
const String messageInvalidText = 'Non-canonical or invalid compiler IR text.';
const String messageInvalidIdSequence =
    'Compiler IR ID allocation request is out of bounds.';
const String messageInvalidCorpus = 'Invalid compiler IR JSON input.';

/// Redacted placeholders for payload confidentiality (CWE-209).
const String redactedPlaceholder = '<redacted>';
const String invalidPlaceholder = '<invalid>';
