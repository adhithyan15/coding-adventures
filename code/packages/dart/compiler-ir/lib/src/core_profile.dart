import 'dart:convert';

import 'constants.dart';
import 'errors.dart';
import 'ir.dart';
import 'opcodes.dart';

/// Returns `true` iff [name] is a valid BF03 ASCII identifier.
///
/// Matches `[A-Za-z_][A-Za-z0-9_]{0,63}` and excludes `v[0-9]+` (which parses
/// as a register operand). Keywords such as `ADD` or `NOP` remain legal labels.
bool isValidCoreName(String name) =>
    name.length >= minLabelLength &&
    name.length <= maxLabelLength &&
    coreNamePattern.hasMatch(name) &&
    !coreRegisterNamePattern.hasMatch(name);

/// Returns `true` iff [text] is a valid BF03 COMMENT payload.
///
/// Requires 1..256 printable ASCII code units (`0x20..0x7E`), without leading
/// or trailing spaces, leading `#`, `;`, or `:`.
bool isValidCoreText(String text) {
  if (text.length < minCommentLength || text.length > maxCommentLength) {
    return false;
  }
  final first = text.codeUnitAt(0);
  final last = text.codeUnitAt(text.length - 1);
  if (first == spaceCodeUnit ||
      first == hashCodeUnit ||
      last == spaceCodeUnit) {
    return false;
  }
  for (var i = 0; i < text.length; i++) {
    final cu = text.codeUnitAt(i);
    if (cu < minPrintableAscii ||
        cu > maxPrintableAscii ||
        cu == semicolonCodeUnit ||
        cu == colonCodeUnit) {
      return false;
    }
  }
  return true;
}

bool _isOperandAllowed(IrOperand operand, IrOperandRole role) =>
    switch (operand) {
      IrRegister(:final index) => (role == IrOperandRole.register ||
              role == IrOperandRole.registerOrImmediate) &&
          index >= minRegisterIndex &&
          index <= maxRegisterIndex,
      IrImmediate(:final value) => (role == IrOperandRole.immediate ||
              role == IrOperandRole.registerOrImmediate) &&
          value >= minImmediateValue &&
          value <= maxImmediateValue,
      IrLabel(:final name) =>
        role == IrOperandRole.label && isValidCoreName(name),
      IrText(:final value) =>
        role == IrOperandRole.text && isValidCoreText(value),
    };

String _renderCoreProfile(IrProgram program) {
  final buffer = StringBuffer()
    ..write(directiveVersionPrefix)
    ..write(expectedIrVersion)
    ..write(lineFeed);
  for (final decl in program.data) {
    buffer
      ..write(lineFeed)
      ..write(directiveDataPrefix)
      ..write(decl.label)
      ..write(' ')
      ..write(decl.size)
      ..write(' ')
      ..write(decl.init)
      ..write(lineFeed);
  }
  buffer
    ..write(lineFeed)
    ..write(directiveEntryPrefix)
    ..write(program.entryLabel)
    ..write(lineFeed);

  for (final ins in program.instructions) {
    if (ins.op == IrOp.label) {
      final label = ins.operands.first as IrLabel;
      buffer
        ..write(lineFeed)
        ..write(label.name)
        ..write(labelSuffix)
        ..write(lineFeed);
    } else if (ins.op == IrOp.comment) {
      final text = ins.operands.first as IrText;
      buffer
        ..write(commentPrefix)
        ..write(text.value)
        ..write(lineFeed);
    } else {
      buffer.write(instructionIndent);
      if (ins.operands.isEmpty) {
        buffer.write(ins.op.irName);
      } else {
        buffer.write(ins.op.irName.padRight(opcodePadWidth));
        for (var i = 0; i < ins.operands.length; i++) {
          if (i > 0) {
            buffer.write(operandSeparator);
          }
          buffer.write(ins.operands[i].render());
        }
      }
      buffer
        ..write(idCommentSeparator)
        ..write(ins.id)
        ..write(lineFeed);
    }
  }
  return buffer.toString();
}

/// Validates [program] against every BF03 `core-text-v1` domain rule.
///
/// Throws a payload-blind [CompilerIrException] on any violation.
void validateCoreProfile(IrProgram program) {
  if (program.version != expectedIrVersion) {
    throw const CompilerIrException.invalidVersion();
  }
  if (!isValidCoreName(program.entryLabel)) {
    throw const CompilerIrException.invalidIdentifier();
  }
  if (program.data.length > maxDataDecls ||
      program.instructions.length > maxInstructions) {
    throw const CompilerIrException.budgetExceeded();
  }

  final dataNames = <String>{};
  for (final decl in program.data) {
    if (!isValidCoreName(decl.label) ||
        !dataNames.add(decl.label) ||
        decl.size < minDataSize ||
        decl.size > maxDataSize ||
        decl.init < minDataInit ||
        decl.init > maxDataInit) {
      throw const CompilerIrException.invalidDataDecl();
    }
  }

  final seenIds = <int>{};
  final seenLabels = <String>{};
  for (final ins in program.instructions) {
    final roles = ins.op.roles;
    if (ins.operands.length != roles.length) {
      throw const CompilerIrException.invalidOperand();
    }
    if (ins.op.usesSentinelId) {
      if (ins.id != metadataSentinelId) {
        throw const CompilerIrException.invalidInstructionId();
      }
    } else {
      if (ins.id < minOrdinaryId ||
          ins.id > maxOrdinaryId ||
          !seenIds.add(ins.id)) {
        throw const CompilerIrException.invalidInstructionId();
      }
    }
    for (var i = 0; i < ins.operands.length; i++) {
      if (!_isOperandAllowed(ins.operands[i], roles[i])) {
        throw const CompilerIrException.invalidOperand();
      }
    }
    if (ins.op == IrOp.label) {
      final label = ins.operands.first as IrLabel;
      if (!seenLabels.add(label.name)) {
        throw const CompilerIrException.duplicateLabel();
      }
    }
  }

  if (utf8.encode(_renderCoreProfile(program)).length > maxTextBytes) {
    throw const CompilerIrException.budgetExceeded();
  }
}

/// Validates [program] and renders its exact canonical LF-only text bytes.
String printCoreProfile(IrProgram program) {
  validateCoreProfile(program);
  return _renderCoreProfile(program);
}

int _parseCanonicalInt(String raw, {required bool allowNegative}) {
  final pattern =
      allowNegative ? canonicalIntPattern : canonicalUnsignedPattern;
  if (!pattern.hasMatch(raw)) {
    throw const CompilerIrException.invalidText();
  }
  final value = int.tryParse(raw);
  if (value == null) {
    throw const CompilerIrException.invalidText();
  }
  return value;
}

IrOperand _parseOperand(String token, IrOperandRole role) {
  if (token.isEmpty) {
    throw const CompilerIrException.invalidOperand();
  }
  if (role == IrOperandRole.label) {
    if (!isValidCoreName(token)) {
      throw const CompilerIrException.invalidIdentifier();
    }
    return IrLabel(token);
  }
  if (token.startsWith(registerPrefix) &&
      token.length > 1 &&
      coreRegisterNamePattern.hasMatch(token)) {
    if (role != IrOperandRole.register &&
        role != IrOperandRole.registerOrImmediate) {
      throw const CompilerIrException.invalidOperand();
    }
    final index = _parseCanonicalInt(token.substring(1), allowNegative: false);
    if (index < minRegisterIndex || index > maxRegisterIndex) {
      throw const CompilerIrException.invalidOperand();
    }
    return IrRegister(index);
  }
  if (role == IrOperandRole.immediate ||
      role == IrOperandRole.registerOrImmediate) {
    final value = _parseCanonicalInt(token, allowNegative: true);
    if (value < minImmediateValue || value > maxImmediateValue) {
      throw const CompilerIrException.invalidOperand();
    }
    return IrImmediate(value);
  }
  throw const CompilerIrException.invalidOperand();
}

/// Parses strictly canonical BF03 `core-text-v1` source text.
///
/// Enforces byte, ASCII/LF, line, declaration, instruction, and operand budgets
/// before parsing, and requires exact byte equality with [printCoreProfile].
IrProgram parseCoreProfile(String text) {
  if (text.length > maxTextBytes) {
    throw const CompilerIrException.budgetExceeded();
  }
  var lineCount = 0;
  for (var i = 0; i < text.length; i++) {
    final cu = text.codeUnitAt(i);
    if (cu == lineFeedCodeUnit) {
      lineCount++;
      if (lineCount > maxTextLines) {
        throw const CompilerIrException.budgetExceeded();
      }
    } else if (cu < minPrintableAscii || cu > maxPrintableAscii) {
      throw const CompilerIrException.invalidText();
    }
  }
  if (text.isEmpty || !text.endsWith(lineFeed)) {
    throw const CompilerIrException.invalidText();
  }

  final lines = text.substring(0, text.length - 1).split(lineFeed);
  var index = 0;
  if (index >= lines.length ||
      !lines[index].startsWith(directiveVersionPrefix)) {
    throw const CompilerIrException.invalidText();
  }
  final version = _parseCanonicalInt(
    lines[index].substring(directiveVersionPrefix.length),
    allowNegative: false,
  );
  if (version != expectedIrVersion) {
    throw const CompilerIrException.invalidVersion();
  }
  index++;

  final data = <IrDataDecl>[];
  String? entryLabel;
  while (index < lines.length) {
    if (lines[index].isNotEmpty) {
      throw const CompilerIrException.invalidText();
    }
    index++;
    if (index >= lines.length) {
      throw const CompilerIrException.invalidText();
    }
    final line = lines[index];
    if (line.startsWith(directiveDataPrefix)) {
      if (data.length >= maxDataDecls) {
        throw const CompilerIrException.budgetExceeded();
      }
      final parts = line.substring(directiveDataPrefix.length).split(' ');
      if (parts.length != 3) {
        throw const CompilerIrException.invalidDataDecl();
      }
      final label = parts[0];
      final size = _parseCanonicalInt(parts[1], allowNegative: false);
      final init = _parseCanonicalInt(parts[2], allowNegative: false);
      data.add(IrDataDecl(label: label, size: size, init: init));
      index++;
    } else if (line.startsWith(directiveEntryPrefix)) {
      entryLabel = line.substring(directiveEntryPrefix.length);
      index++;
      break;
    } else {
      throw const CompilerIrException.invalidText();
    }
  }

  if (entryLabel == null) {
    throw const CompilerIrException.invalidText();
  }

  final instructions = <IrInstruction>[];
  while (index < lines.length) {
    if (instructions.length >= maxInstructions) {
      throw const CompilerIrException.budgetExceeded();
    }
    final line = lines[index];
    if (line.isEmpty) {
      index++;
      if (index >= lines.length) {
        throw const CompilerIrException.invalidText();
      }
      final labelLine = lines[index];
      if (!labelLine.endsWith(labelSuffix)) {
        throw const CompilerIrException.invalidText();
      }
      final name = labelLine.substring(0, labelLine.length - 1);
      if (!isValidCoreName(name)) {
        throw const CompilerIrException.invalidIdentifier();
      }
      instructions.add(
        IrInstruction(
          op: IrOp.label,
          operands: <IrOperand>[IrLabel(name)],
          id: metadataSentinelId,
        ),
      );
      index++;
    } else if (line.startsWith(commentPrefix)) {
      final comment = line.substring(commentPrefix.length);
      if (!isValidCoreText(comment)) {
        throw const CompilerIrException.invalidText();
      }
      instructions.add(
        IrInstruction(
          op: IrOp.comment,
          operands: <IrOperand>[IrText(comment)],
          id: metadataSentinelId,
        ),
      );
      index++;
    } else if (line.startsWith(instructionIndent)) {
      final bodyAndId = line.substring(instructionIndent.length);
      final sepIndex = bodyAndId.indexOf(idCommentSeparator);
      if (sepIndex < 0) {
        throw const CompilerIrException.invalidText();
      }
      final idStr = bodyAndId.substring(sepIndex + idCommentSeparator.length);
      final id = _parseCanonicalInt(idStr, allowNegative: false);
      final body = bodyAndId.substring(0, sepIndex);
      final commaCount = ','.allMatches(body).length;
      if (commaCount > maxOperandCommas) {
        throw const CompilerIrException.budgetExceeded();
      }

      final spaceIndex = body.indexOf(' ');
      final String opName;
      final List<IrOperand> operands;
      if (spaceIndex < 0) {
        opName = body;
        final op = IrOp.fromName(opName);
        if (op.roles.isNotEmpty || op.usesSentinelId) {
          throw const CompilerIrException.invalidOperand();
        }
        operands = const <IrOperand>[];
        instructions.add(IrInstruction(op: op, operands: operands, id: id));
      } else {
        opName = body.substring(0, spaceIndex);
        final op = IrOp.fromName(opName);
        if (op.roles.isEmpty || op.usesSentinelId) {
          throw const CompilerIrException.invalidOperand();
        }
        if (body.length <= opcodePadWidth) {
          throw const CompilerIrException.invalidText();
        }
        final rest = body.substring(opcodePadWidth);
        final parts = rest.split(operandSeparator);
        if (parts.length != op.roles.length) {
          throw const CompilerIrException.invalidOperand();
        }
        operands = <IrOperand>[
          for (var i = 0; i < parts.length; i++)
            _parseOperand(parts[i], op.roles[i]),
        ];
        instructions.add(IrInstruction(op: op, operands: operands, id: id));
      }
      index++;
    } else {
      throw const CompilerIrException.invalidText();
    }
  }

  final program = IrProgram(
    version: version,
    entryLabel: entryLabel,
    data: data,
    instructions: instructions,
  );
  final canonical = printCoreProfile(program);
  if (canonical != text) {
    throw const CompilerIrException.invalidText();
  }
  return program;
}

final class _JsonTreeBudget {
  int visitedValues = 0;
  int stringBytes = 0;

  void visitNode() {
    visitedValues++;
    if (visitedValues > maxJsonVisitedValues) {
      throw const CompilerIrException.budgetExceeded();
    }
  }

  void accountString(String value) {
    for (var i = 0; i < value.length; i++) {
      final cu = value.codeUnitAt(i);
      if (cu <= utf8OneByteMax) {
        stringBytes += 1;
      } else if (cu <= utf8TwoByteMax) {
        stringBytes += utf8TwoByteWidth;
      } else if (cu >= highSurrogateMin && cu <= highSurrogateMax) {
        if (i + 1 >= value.length) {
          throw const CompilerIrException.invalidCorpus();
        }
        final next = value.codeUnitAt(i + 1);
        if (next < lowSurrogateMin || next > lowSurrogateMax) {
          throw const CompilerIrException.invalidCorpus();
        }
        i++;
        stringBytes += utf8FourByteWidth;
      } else if (cu >= lowSurrogateMin && cu <= lowSurrogateMax) {
        throw const CompilerIrException.invalidCorpus();
      } else {
        stringBytes += utf8ThreeByteWidth;
      }
      if (stringBytes > maxCorpusBytes) {
        throw const CompilerIrException.budgetExceeded();
      }
    }
  }
}

void _validateJsonTree(Object? value, int depth, _JsonTreeBudget budget) {
  if (depth > maxJsonDepth) {
    throw const CompilerIrException.budgetExceeded();
  }
  budget.visitNode();
  if (value is String) {
    budget.accountString(value);
  } else if (value is Map) {
    for (final entry in value.entries) {
      budget.visitNode();
      final key = entry.key;
      if (key is String) {
        budget.accountString(key);
      }
      _validateJsonTree(entry.value, depth + 1, budget);
    }
  } else if (value is List) {
    for (final item in value) {
      _validateJsonTree(item, depth + 1, budget);
    }
  }
}

Map<String, Object?> _requireClosedObject(
  Object? raw,
  Set<String> allowedKeys,
) {
  if (raw is! Map) {
    throw const CompilerIrException.invalidCorpus();
  }
  if (raw.length != allowedKeys.length) {
    throw const CompilerIrException.invalidCorpus();
  }
  final out = <String, Object?>{};
  for (final entry in raw.entries) {
    final key = entry.key;
    if (key is! String || !allowedKeys.contains(key)) {
      throw const CompilerIrException.invalidCorpus();
    }
    out[key] = entry.value;
  }
  return out;
}

int _requireInt(Object? raw) {
  if (raw is! int) {
    throw const CompilerIrException.invalidCorpus();
  }
  return raw;
}

String _requireString(Object? raw) {
  if (raw is! String) {
    throw const CompilerIrException.invalidCorpus();
  }
  return raw;
}

List<Object?> _requireList(Object? raw) {
  if (raw is! List) {
    throw const CompilerIrException.invalidCorpus();
  }
  return List<Object?>.from(raw, growable: false);
}

IrOperand _decodeOperandJson(Object? raw) {
  if (raw is! Map) {
    throw const CompilerIrException.invalidOperand();
  }
  final kindRaw = raw['kind'];
  if (kindRaw is! String) {
    throw const CompilerIrException.invalidOperand();
  }
  return switch (kindRaw) {
    operandKindRegister => IrRegister(
        _requireInt(_requireClosedObject(raw, registerJsonKeys)['index']),
      ),
    operandKindImmediate => IrImmediate(
        _requireInt(_requireClosedObject(raw, immediateJsonKeys)['value']),
      ),
    operandKindLabel => IrLabel(
        _requireString(_requireClosedObject(raw, labelJsonKeys)['name']),
      ),
    operandKindText => IrText(
        _requireString(_requireClosedObject(raw, textJsonKeys)['value']),
      ),
    _ => throw const CompilerIrException.invalidOperand(),
  };
}

/// Strictly decodes a BF03 `core-text-v1` JSON DTO into a validated [IrProgram].
///
/// Enforces exact closed keys, depth limit ([maxJsonDepth]), strict types
/// (rejecting booleans/doubles/wrong types), and full [validateCoreProfile].
IrProgram decodeCoreProgramJson(Object? raw) {
  _validateJsonTree(raw, 1, _JsonTreeBudget());
  final map = _requireClosedObject(raw, programJsonKeys);
  final version = _requireInt(map['version']);
  final entryLabel = _requireString(map['entry']);
  final dataRaw = _requireList(map['data']);
  final instructionsRaw = _requireList(map['instructions']);

  if (dataRaw.length > maxDataDecls ||
      instructionsRaw.length > maxInstructions) {
    throw const CompilerIrException.budgetExceeded();
  }

  final data = <IrDataDecl>[];
  for (final item in dataRaw) {
    final declMap = _requireClosedObject(item, dataJsonKeys);
    data.add(
      IrDataDecl(
        label: _requireString(declMap['label']),
        size: _requireInt(declMap['size']),
        init: _requireInt(declMap['init']),
      ),
    );
  }

  final instructions = <IrInstruction>[];
  for (final item in instructionsRaw) {
    final insMap = _requireClosedObject(item, instructionJsonKeys);
    final op = IrOp.fromName(_requireString(insMap['op']));
    final id = _requireInt(insMap['id']);
    final operandsRaw = _requireList(insMap['operands']);
    if (operandsRaw.length > maxOperandsPerInstruction) {
      throw const CompilerIrException.budgetExceeded();
    }
    final operands = <IrOperand>[
      for (final operandRaw in operandsRaw) _decodeOperandJson(operandRaw),
    ];
    instructions.add(IrInstruction(op: op, operands: operands, id: id));
  }

  final program = IrProgram(
    version: version,
    entryLabel: entryLabel,
    data: data,
    instructions: instructions,
  );
  validateCoreProfile(program);
  return program;
}
