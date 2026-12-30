/// `IIRModule` — the top-level container for an InterpreterIR program.
///
/// The Dart lane of the reference `module` module.
library;

import 'debug_escape.dart';
import 'function.dart';
import 'instr.dart';
import 'module_exports.dart';

// ---------------------------------------------------------------------------
// The string ceiling
// ---------------------------------------------------------------------------

/// The most errors of one kind a string-literal check reports in full.
const int maxLiteralErrors = 16;

/// The most characters of a function, op or module name an error shows.
const int maxErrorNameChars = 64;

/// A name for an error message: quoted and escaped like `{:?}`, and cut
/// to [maxErrorNameChars] characters with its full length in bytes noted.
String errorName(String name) {
  if (name.runes.length <= maxErrorNameChars) {
    return '"${debugEscape(name)}"';
  }
  final head = String.fromCharCodes(name.runes.take(maxErrorNameChars));
  return '"${debugEscape(head)}"… (${_utf8Length(name)} bytes)';
}

int _utf8Length(String s) {
  var n = 0;
  for (final rune in s.runes) {
    if (rune < 0x80) {
      n += 1;
    } else if (rune < 0x800) {
      n += 2;
    } else if (rune < 0x10000) {
      n += 3;
    } else {
      n += 4;
    }
  }
  return n;
}

/// Collects at most [maxLiteralErrors] messages and counts the rest.
class _BoundedErrors {
  final List<String> errors = [];
  int omitted = 0;

  void push(String Function() message) {
    if (errors.length < maxLiteralErrors) {
      errors.add(message());
    } else {
      omitted += 1;
    }
  }

  List<String> finish(String kind) {
    if (omitted > 0) {
      errors.add('$kind: and $omitted more like these');
    }
    return errors;
  }
}

/// The largest string any IIR module may hold, in bytes: 2³⁰ − 64.
const int strMaxBytes = _registryStrMaxBytes;

const int _registryStrMaxBytes = (1 << 30) - 64;

/// Top-level container for an InterpreterIR program.
class IIRModule {
  /// Create a new, empty module.
  IIRModule({required this.name, required this.language})
    : functions = [],
      entryPoint = 'main',
      exports = [],
      imports = [],
      release = null,
      strMaxBytes = null;

  /// A human-readable name, typically the source file path.
  String name;

  /// All functions in the program, in definition order.
  final List<IIRFunction> functions;

  /// Name of the function to call when the module is executed.
  String? entryPoint;

  /// Source language identifier.
  String language;

  /// Functions this module makes visible to other modules.
  final List<IIRExport> exports;

  /// Functions this module requires from other modules.
  final List<IIRImport> imports;

  /// The exact source-language release this module was compiled against.
  String? release;

  /// The module's string ceiling in bytes, or null for [strMaxBytes].
  int? strMaxBytes;

  /// The effective string ceiling in bytes, clamped to [strMaxBytes].
  int strCeiling() {
    final max = this.strMaxBytes;
    if (max == null) {
      return _registryStrMaxBytes;
    }
    return max < _registryStrMaxBytes ? max : _registryStrMaxBytes;
  }

  /// Every [OpBytes] that is not `str_const`'s literal, and nothing else.
  List<String> bytesOperandErrors() {
    final errors = _BoundedErrors();
    for (final fn in functions) {
      for (final instr in fn.instructions) {
        for (var idx = 0; idx < instr.srcs.length; idx++) {
          final src = instr.srcs[idx];
          if (src is OpBytes && !(instr.op == 'str_const' && idx == 0)) {
            errors.push(
              () =>
                  'BytesOperand: function ${errorName(fn.name)}: op ${errorName(instr.op)} '
                  'operand $idx is a raw-byte literal, which only str_const\'s literal may be',
            );
          }
        }
      }
    }
    return errors.finish('BytesOperand');
  }

  /// The string-literal checks every column runs: ceiling + bytes-operand.
  List<String> strLiteralErrors() => [
    ...strCeilingErrors(),
    ...bytesOperandErrors(),
  ];

  /// The string-ceiling checks, and nothing else.
  List<String> strCeilingErrors() {
    // A ceiling above the registry's is malformed (at most one error).
    final maxError = <String>[];
    final max = this.strMaxBytes;
    if (max != null && max > _registryStrMaxBytes) {
      maxError.add(
        'StrMaxBytes: module ${errorName(name)} '
        'sets str_max_bytes = $max, above the registry '
        'ceiling STR_MAX_BYTES = $_registryStrMaxBytes',
      );
    }
    final errors = _BoundedErrors();
    // So is a literal longer than the (clamped) ceiling.
    final ceiling = strCeiling();
    for (final fn in functions) {
      for (final instr in fn.instructions.where((i) => i.op == 'str_const')) {
        final first = instr.srcs.isEmpty ? null : instr.srcs.first.asLitBytes();
        if (first != null && first.length > ceiling) {
          errors.push(
            () =>
                'StrTooLong: function ${errorName(fn.name)}: a ${first.length}-byte '
                "str_const exceeds the module's string ceiling of $ceiling bytes",
          );
        }
      }
    }
    return [...maxError, ...errors.finish('StrTooLong')];
  }

  /// Return the function with the given name, or null if not found.
  ///
  /// Dart references are mutable, so this serves both the reference's
  /// `get_function` and `get_function_mut` (the VM updates profiling
  /// counters through the returned object directly).
  IIRFunction? getFunction(String fnName) {
    for (final f in functions) {
      if (f.name == fnName) {
        return f;
      }
    }
    return null;
  }

  /// Return all function names in definition order.
  List<String> functionNames() => [for (final f in functions) f.name];

  /// Append [fn] or replace an existing function with the same name.
  void addOrReplace(IIRFunction fn) {
    final pos = functions.indexWhere((f) => f.name == fn.name);
    if (pos >= 0) {
      functions[pos] = fn;
    } else {
      functions.add(fn);
    }
  }

  /// Return a list of validation error strings (empty = valid).
  List<String> validate() {
    final errors = <String>[];
    final seen = <String>{};

    for (final fn in functions) {
      if (!seen.add(fn.name)) {
        errors.add('duplicate function name: "${debugEscape(fn.name)}"');
      }
    }

    errors.addAll(bytesOperandErrors());

    final ep = entryPoint;
    if (ep != null && getFunction(ep) == null) {
      errors.add(
        'entry_point "${debugEscape(ep)}" not found in module functions',
      );
    }

    for (final fn in functions) {
      final labelPositions = <String, int>{};
      for (var idx = 0; idx < fn.instructions.length; idx++) {
        final i = fn.instructions[idx];
        if (i.op == 'label' &&
            i.srcs.isNotEmpty &&
            i.srcs.first.asVar() != null) {
          labelPositions[i.srcs.first.asVar()!] = idx;
        }
      }

      for (final instr in fn.instructions) {
        if (instr.op == 'jmp' ||
            instr.op == 'jmp_if_true' ||
            instr.op == 'jmp_if_false') {
          final label = instr.srcs.isEmpty ? null : instr.srcs.last.asVar();
          if (label != null && !labelPositions.containsKey(label)) {
            errors.add(
              'function "${debugEscape(fn.name)}": branch to '
              'undefined label "${debugEscape(label)}"',
            );
          }
        }

        if (instr.op == 'catch') {
          final tryEnd = instr.srcs.length > 1 ? instr.srcs[1].asVar() : null;
          final handler = instr.srcs.length > 2 ? instr.srcs[2].asVar() : null;

          if (tryEnd != null && !labelPositions.containsKey(tryEnd)) {
            errors.add(
              'function "${debugEscape(fn.name)}": catch refers to '
              'undefined try_end_label "${debugEscape(tryEnd)}"',
            );
          } else if (tryEnd == null) {
            errors.add(
              'function "${debugEscape(fn.name)}": catch is missing '
              'its try_end_label operand',
            );
          }

          if (handler != null) {
            final labelIdx = labelPositions[handler];
            if (labelIdx == null) {
              errors.add(
                'function "${debugEscape(fn.name)}": catch refers to '
                'undefined handler_label "${debugEscape(handler)}"',
              );
            } else {
              final landingpadIdx = labelIdx + 1;
              final isLandingpad =
                  landingpadIdx < fn.instructions.length &&
                  fn.instructions[landingpadIdx].op == 'landingpad';
              if (!isLandingpad) {
                errors.add(
                  'function "${debugEscape(fn.name)}": handler_label '
                  '"${debugEscape(handler)}" is not immediately followed by '
                  'a landingpad instruction',
                );
              }
            }
          } else {
            errors.add(
              'function "${debugEscape(fn.name)}": catch is missing '
              'its handler_label operand',
            );
          }
        }
      }
    }

    errors.addAll(strCeilingErrors());

    final fnNames = {for (final f in functions) f.name};
    final publicNames = <String>{};

    for (final export in exports) {
      if (!fnNames.contains(export.functionName)) {
        errors.add(
          'ExportNotFound: exported function '
          '"${debugEscape(export.functionName)}" not found in module '
          '"${debugEscape(name)}"',
        );
      }
      final pn = export.publicName();
      if (!publicNames.add(pn)) {
        errors.add(
          'DuplicateExport: public name "${debugEscape(pn)}" '
          'is exported more than once in module "${debugEscape(name)}"',
        );
      }
    }

    return errors;
  }

  @override
  String toString() {
    final fns =
        '[${functionNames().map((n) => '"${debugEscape(n)}"').join(', ')}]';
    final ep = entryPoint;
    final epText = ep == null ? 'None' : 'Some("${debugEscape(ep)}")';
    return 'IIRModule("${debugEscape(name)}", '
        'language="${debugEscape(language)}", functions=$fns, entry=$epText)';
  }
}
