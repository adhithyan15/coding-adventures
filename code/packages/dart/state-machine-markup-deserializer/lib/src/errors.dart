/// Errors returned by the strict phase 1 State Machine Markup reader.
/// Messages mirror the reference texts exactly.
library;

/// Base type for State Machine Markup failures.
sealed class StateMachineMarkupError implements Exception {
  const StateMachineMarkupError();
}

/// The input document is larger than the reader accepts.
final class MarkupSourceTooLarge extends StateMachineMarkupError {
  const MarkupSourceTooLarge({required this.len, required this.max});
  final int len;
  final int max;

  @override
  bool operator ==(Object other) =>
      other is MarkupSourceTooLarge && other.len == len && other.max == max;

  @override
  int get hashCode => Object.hash('sourceTooLarge', len, max);

  @override
  String toString() =>
      'source is $len bytes, which exceeds the $max byte limit';
}

/// A single line is larger than the reader accepts.
final class MarkupLineTooLong extends StateMachineMarkupError {
  const MarkupLineTooLong(
      {required this.line, required this.len, required this.max});
  final int line;
  final int len;
  final int max;

  @override
  bool operator ==(Object other) =>
      other is MarkupLineTooLong &&
      other.line == line &&
      other.len == len &&
      other.max == max;

  @override
  int get hashCode => Object.hash('lineTooLong', line, len, max);

  @override
  String toString() =>
      'line $line is $len bytes, which exceeds the $max byte limit';
}

/// The document contains more state tables than the reader accepts.
final class MarkupTooManyStates extends StateMachineMarkupError {
  const MarkupTooManyStates({required this.count, required this.max});
  final int count;
  final int max;

  @override
  bool operator ==(Object other) =>
      other is MarkupTooManyStates && other.count == count && other.max == max;

  @override
  int get hashCode => Object.hash('tooManyStates', count, max);

  @override
  String toString() =>
      'document has $count states, which exceeds the $max state limit';
}

/// The document contains more transition tables than the reader accepts.
final class MarkupTooManyTransitions extends StateMachineMarkupError {
  const MarkupTooManyTransitions({required this.count, required this.max});
  final int count;
  final int max;

  @override
  bool operator ==(Object other) =>
      other is MarkupTooManyTransitions &&
      other.count == count &&
      other.max == max;

  @override
  int get hashCode => Object.hash('tooManyTransitions', count, max);

  @override
  String toString() =>
      'document has $count transitions, which exceeds the $max transition limit';
}

/// The document contains more array values than the reader accepts.
final class MarkupTooManyArrayItems extends StateMachineMarkupError {
  const MarkupTooManyArrayItems(
      {required this.line, required this.count, required this.max});
  final int line;
  final int count;
  final int max;

  @override
  bool operator ==(Object other) =>
      other is MarkupTooManyArrayItems &&
      other.line == line &&
      other.count == count &&
      other.max == max;

  @override
  int get hashCode => Object.hash('tooManyArrayItems', line, count, max);

  @override
  String toString() =>
      'line $line has $count array items, which exceeds the $max item limit';
}

/// The TOML-compatible subset parser found malformed syntax.
final class MarkupParse extends StateMachineMarkupError {
  const MarkupParse(
      {required this.line, required this.column, required this.message});
  final int line;
  final int column;
  final String message;

  @override
  bool operator ==(Object other) =>
      other is MarkupParse &&
      other.line == line &&
      other.column == column &&
      other.message == message;

  @override
  int get hashCode => Object.hash('parse', line, column, message);

  @override
  String toString() => 'parse error at line $line, column $column: $message';
}

/// A required field is missing.
final class MarkupMissingField extends StateMachineMarkupError {
  const MarkupMissingField({required this.table, required this.field});
  final String table;
  final String field;

  @override
  bool operator ==(Object other) =>
      other is MarkupMissingField &&
      other.table == table &&
      other.field == field;

  @override
  int get hashCode => Object.hash('missingField', table, field);

  @override
  String toString() => '$table is missing required field `$field`';
}

/// A field appears more than once in one table.
final class MarkupDuplicateKey extends StateMachineMarkupError {
  const MarkupDuplicateKey(
      {required this.table, required this.field, required this.line});
  final String table;
  final String field;
  final int line;

  @override
  bool operator ==(Object other) =>
      other is MarkupDuplicateKey &&
      other.table == table &&
      other.field == field &&
      other.line == line;

  @override
  int get hashCode => Object.hash('duplicateKey', table, field, line);

  @override
  String toString() => 'line $line repeats field `$field` in $table';
}

/// A table is outside the phase 1 profile.
final class MarkupUnsupportedTable extends StateMachineMarkupError {
  const MarkupUnsupportedTable({required this.table, required this.line});
  final String table;
  final int line;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnsupportedTable &&
      other.table == table &&
      other.line == line;

  @override
  int get hashCode => Object.hash('unsupportedTable', table, line);

  @override
  String toString() => 'line $line uses unsupported table `$table`';
}

/// A field is outside the table's phase 1 profile.
final class MarkupUnsupportedField extends StateMachineMarkupError {
  const MarkupUnsupportedField(
      {required this.table, required this.field, required this.line});
  final String table;
  final String field;
  final int line;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnsupportedField &&
      other.table == table &&
      other.field == field &&
      other.line == line;

  @override
  int get hashCode => Object.hash('unsupportedField', table, field, line);

  @override
  String toString() => 'line $line uses unsupported field `$field` in $table';
}

/// A field has the wrong value type.
final class MarkupInvalidField extends StateMachineMarkupError {
  const MarkupInvalidField(
      {required this.table, required this.field, required this.expected});
  final String table;
  final String field;
  final String expected;

  @override
  bool operator ==(Object other) =>
      other is MarkupInvalidField &&
      other.table == table &&
      other.field == field &&
      other.expected == expected;

  @override
  int get hashCode => Object.hash('invalidField', table, field, expected);

  @override
  String toString() => '$table.$field must be $expected';
}

/// The `format` field is not the supported version.
final class MarkupInvalidFormat extends StateMachineMarkupError {
  const MarkupInvalidFormat({required this.found});
  final String found;

  @override
  bool operator ==(Object other) =>
      other is MarkupInvalidFormat && other.found == found;

  @override
  int get hashCode => Object.hash('invalidFormat', found);

  @override
  String toString() => 'unsupported State Machine Markup format `$found`';
}

/// The `kind` field is unknown.
final class MarkupUnknownKind extends StateMachineMarkupError {
  const MarkupUnknownKind({required this.kind});
  final String kind;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnknownKind && other.kind == kind;

  @override
  int get hashCode => Object.hash('unknownKind', kind);

  @override
  String toString() => 'unknown machine kind `$kind`';
}

/// The `profile` field is unknown.
final class MarkupUnknownProfile extends StateMachineMarkupError {
  const MarkupUnknownProfile({required this.profile});
  final String profile;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnknownProfile && other.profile == profile;

  @override
  int get hashCode => Object.hash('unknownProfile', profile);

  @override
  String toString() => 'unknown machine profile `$profile`';
}

/// The machine kind exists but the first reader does not support it yet.
final class MarkupUnsupportedKind extends StateMachineMarkupError {
  const MarkupUnsupportedKind({required this.kind});
  final String kind;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnsupportedKind && other.kind == kind;

  @override
  int get hashCode => Object.hash('unsupportedKind', kind);

  @override
  String toString() =>
      'machine kind `$kind` is not supported by the phase 1 reader';
}

/// A profile is incompatible with the selected machine kind.
final class MarkupProfileKindMismatch extends StateMachineMarkupError {
  const MarkupProfileKindMismatch({required this.profile, required this.kind});
  final String profile;
  final String kind;

  @override
  bool operator ==(Object other) =>
      other is MarkupProfileKindMismatch &&
      other.profile == profile &&
      other.kind == kind;

  @override
  int get hashCode => Object.hash('profileKindMismatch', profile, kind);

  @override
  String toString() =>
      'profile `$profile` is incompatible with machine kind `$kind`';
}

/// A state identifier appears more than once.
final class MarkupDuplicateState extends StateMachineMarkupError {
  const MarkupDuplicateState({required this.id});
  final String id;

  @override
  bool operator ==(Object other) =>
      other is MarkupDuplicateState && other.id == id;

  @override
  int get hashCode => Object.hash('duplicateState', id);

  @override
  String toString() => 'state `$id` is declared more than once';
}

/// A token identifier appears more than once.
final class MarkupDuplicateToken extends StateMachineMarkupError {
  const MarkupDuplicateToken({required this.id});
  final String id;

  @override
  bool operator ==(Object other) =>
      other is MarkupDuplicateToken && other.id == id;

  @override
  int get hashCode => Object.hash('duplicateToken', id);

  @override
  String toString() => 'token `$id` is declared more than once';
}

/// A token field appears more than once.
final class MarkupDuplicateTokenField extends StateMachineMarkupError {
  const MarkupDuplicateTokenField({required this.token, required this.field});
  final String token;
  final String field;

  @override
  bool operator ==(Object other) =>
      other is MarkupDuplicateTokenField &&
      other.token == token &&
      other.field == field;

  @override
  int get hashCode => Object.hash('duplicateTokenField', token, field);

  @override
  String toString() => 'token `$token` repeats field `$field`';
}

/// An input class identifier appears more than once.
final class MarkupDuplicateInput extends StateMachineMarkupError {
  const MarkupDuplicateInput({required this.id});
  final String id;

  @override
  bool operator ==(Object other) =>
      other is MarkupDuplicateInput && other.id == id;

  @override
  int get hashCode => Object.hash('duplicateInput', id);

  @override
  String toString() => 'input class `$id` is declared more than once';
}

/// A register identifier appears more than once.
final class MarkupDuplicateRegister extends StateMachineMarkupError {
  const MarkupDuplicateRegister({required this.id});
  final String id;

  @override
  bool operator ==(Object other) =>
      other is MarkupDuplicateRegister && other.id == id;

  @override
  int get hashCode => Object.hash('duplicateRegister', id);

  @override
  String toString() => 'register `$id` is declared more than once';
}

/// A guard identifier appears more than once.
final class MarkupDuplicateGuard extends StateMachineMarkupError {
  const MarkupDuplicateGuard({required this.id});
  final String id;

  @override
  bool operator ==(Object other) =>
      other is MarkupDuplicateGuard && other.id == id;

  @override
  int get hashCode => Object.hash('duplicateGuard', id);

  @override
  String toString() => 'guard `$id` is declared more than once';
}

/// A required identifier is empty.
final class MarkupEmptyIdentifier extends StateMachineMarkupError {
  const MarkupEmptyIdentifier({required this.field});
  final String field;

  @override
  bool operator ==(Object other) =>
      other is MarkupEmptyIdentifier && other.field == field;

  @override
  int get hashCode => Object.hash('emptyIdentifier', field);

  @override
  String toString() => '`$field` must not be empty';
}

/// An identifier references a state that was never declared.
final class MarkupUnknownState extends StateMachineMarkupError {
  const MarkupUnknownState({required this.field, required this.state});
  final String field;
  final String state;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnknownState &&
      other.field == field &&
      other.state == state;

  @override
  int get hashCode => Object.hash('unknownState', field, state);

  @override
  String toString() => '`$field` references unknown state `$state`';
}

/// A transition event is not listed in the input alphabet.
final class MarkupUnknownAlphabetSymbol extends StateMachineMarkupError {
  const MarkupUnknownAlphabetSymbol({required this.symbol});
  final String symbol;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnknownAlphabetSymbol && other.symbol == symbol;

  @override
  int get hashCode => Object.hash('unknownAlphabetSymbol', symbol);

  @override
  String toString() => 'transition event `$symbol` is not in the alphabet';
}

/// A stack symbol is not listed in the stack alphabet.
final class MarkupUnknownStackSymbol extends StateMachineMarkupError {
  const MarkupUnknownStackSymbol({required this.field, required this.symbol});
  final String field;
  final String symbol;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnknownStackSymbol &&
      other.field == field &&
      other.symbol == symbol;

  @override
  int get hashCode => Object.hash('unknownStackSymbol', field, symbol);

  @override
  String toString() =>
      '`$field` uses stack symbol `$symbol` outside the stack alphabet';
}

/// A lexer matcher references an input class that was never declared.
final class MarkupUnknownInputClass extends StateMachineMarkupError {
  const MarkupUnknownInputClass({required this.id});
  final String id;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnknownInputClass && other.id == id;

  @override
  int get hashCode => Object.hash('unknownInputClass', id);

  @override
  String toString() => 'matcher references unknown input class `$id`';
}

/// A lexer transition references a guard that was never declared.
final class MarkupUnknownGuard extends StateMachineMarkupError {
  const MarkupUnknownGuard({required this.id});
  final String id;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnknownGuard && other.id == id;

  @override
  int get hashCode => Object.hash('unknownGuard', id);

  @override
  String toString() => 'transition references unknown guard `$id`';
}

/// An action references a token that was never declared.
final class MarkupUnknownToken extends StateMachineMarkupError {
  const MarkupUnknownToken({required this.id});
  final String id;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnknownToken && other.id == id;

  @override
  int get hashCode => Object.hash('unknownToken', id);

  @override
  String toString() => 'action references unknown token `$id`';
}

/// A portable action name is outside the current vocabulary.
final class MarkupUnknownAction extends StateMachineMarkupError {
  const MarkupUnknownAction({required this.action});
  final String action;

  @override
  bool operator ==(Object other) =>
      other is MarkupUnknownAction && other.action == action;

  @override
  int get hashCode => Object.hash('unknownAction', action);

  @override
  String toString() => 'unknown lexer action `$action`';
}

/// A set-like array contains the same item more than once.
final class MarkupDuplicateArrayValue extends StateMachineMarkupError {
  const MarkupDuplicateArrayValue({required this.field, required this.value});
  final String field;
  final String value;

  @override
  bool operator ==(Object other) =>
      other is MarkupDuplicateArrayValue &&
      other.field == field &&
      other.value == value;

  @override
  int get hashCode => Object.hash('duplicateArrayValue', field, value);

  @override
  String toString() => '`$field` repeats value `$value`';
}

/// DFA/NFA/PDA documents need exactly one initial state.
final class MarkupMissingInitial extends StateMachineMarkupError {
  const MarkupMissingInitial();

  @override
  bool operator ==(Object other) => other is MarkupMissingInitial;

  @override
  int get hashCode => 'missingInitial'.hashCode;

  @override
  String toString() => 'document must declare exactly one initial state';
}

/// More than one state table is marked as initial.
final class MarkupMultipleInitialStates extends StateMachineMarkupError {
  const MarkupMultipleInitialStates({required this.states});
  final List<String> states;

  @override
  bool operator ==(Object other) =>
      other is MarkupMultipleInitialStates &&
      _stringListsEqual(other.states, states);

  @override
  int get hashCode =>
      Object.hash('multipleInitialStates', Object.hashAll(states));

  @override
  String toString() =>
      'multiple states are marked initial: ${states.join(', ')}';
}

/// The root initial field and state marker disagree.
final class MarkupInitialMismatch extends StateMachineMarkupError {
  const MarkupInitialMismatch({required this.root, required this.state});
  final String root;
  final String state;

  @override
  bool operator ==(Object other) =>
      other is MarkupInitialMismatch &&
      other.root == root &&
      other.state == state;

  @override
  int get hashCode => Object.hash('initialMismatch', root, state);

  @override
  String toString() =>
      'root initial `$root` does not match state marker `$state`';
}

/// A transition has no targets.
final class MarkupEmptyTargets extends StateMachineMarkupError {
  const MarkupEmptyTargets({required this.from});
  final String from;

  @override
  bool operator ==(Object other) =>
      other is MarkupEmptyTargets && other.from == from;

  @override
  int get hashCode => Object.hash('emptyTargets', from);

  @override
  String toString() => 'transition from `$from` has no targets';
}

/// DFA transitions cannot consume epsilon.
final class MarkupDfaEpsilon extends StateMachineMarkupError {
  const MarkupDfaEpsilon({required this.from});
  final String from;

  @override
  bool operator ==(Object other) =>
      other is MarkupDfaEpsilon && other.from == from;

  @override
  int get hashCode => Object.hash('dfaEpsilon', from);

  @override
  String toString() => 'DFA transition from `$from` uses epsilon';
}

/// DFA and PDA transitions must have one target.
final class MarkupMultipleTargets extends StateMachineMarkupError {
  const MarkupMultipleTargets(
      {required this.kind, required this.from, required this.on});
  final String kind;
  final String from;
  final String on;

  @override
  bool operator ==(Object other) =>
      other is MarkupMultipleTargets &&
      other.kind == kind &&
      other.from == from &&
      other.on == on;

  @override
  int get hashCode => Object.hash('multipleTargets', kind, from, on);

  @override
  String toString() =>
      '$kind transition from `$from` on `$on` must have exactly one target';
}

/// DFA transition keys must be deterministic.
final class MarkupDuplicateDfaTransition extends StateMachineMarkupError {
  const MarkupDuplicateDfaTransition({required this.from, required this.on});
  final String from;
  final String on;

  @override
  bool operator ==(Object other) =>
      other is MarkupDuplicateDfaTransition &&
      other.from == from &&
      other.on == on;

  @override
  int get hashCode => Object.hash('duplicateDfaTransition', from, on);

  @override
  String toString() =>
      'DFA transition from `$from` on `$on` is declared more than once';
}

/// Only PDA documents may carry stack effects.
final class MarkupStackEffectOnNonPda extends StateMachineMarkupError {
  const MarkupStackEffectOnNonPda({required this.from});
  final String from;

  @override
  bool operator ==(Object other) =>
      other is MarkupStackEffectOnNonPda && other.from == from;

  @override
  int get hashCode => Object.hash('stackEffectOnNonPda', from);

  @override
  String toString() =>
      'transition from `$from` has stack effects outside a PDA';
}

/// PDA documents need an initial stack marker.
final class MarkupMissingInitialStack extends StateMachineMarkupError {
  const MarkupMissingInitialStack();

  @override
  bool operator ==(Object other) => other is MarkupMissingInitialStack;

  @override
  int get hashCode => 'missingInitialStack'.hashCode;

  @override
  String toString() => 'PDA document is missing `initial_stack`';
}

/// PDA transitions must say which stack symbol they pop/read.
final class MarkupMissingStackPop extends StateMachineMarkupError {
  const MarkupMissingStackPop({required this.from, required this.on});
  final String from;
  final String on;

  @override
  bool operator ==(Object other) =>
      other is MarkupMissingStackPop && other.from == from && other.on == on;

  @override
  int get hashCode => Object.hash('missingStackPop', from, on);

  @override
  String toString() =>
      'PDA transition from `$from` on `$on` is missing `stack_pop`';
}

/// Transducer transitions must use an explicit matcher event.
final class MarkupMissingTransducerMatcher extends StateMachineMarkupError {
  const MarkupMissingTransducerMatcher({required this.from});
  final String from;

  @override
  bool operator ==(Object other) =>
      other is MarkupMissingTransducerMatcher && other.from == from;

  @override
  int get hashCode => Object.hash('missingTransducerMatcher', from);

  @override
  String toString() =>
      'transducer transition from `$from` must use `${endInputMark}` for EOF, '
      'not null';
}

/// One transition declared both `on` and `matcher`.
final class MarkupConflictingTransitionMatchers
    extends StateMachineMarkupError {
  const MarkupConflictingTransitionMatchers({required this.from});
  final String from;

  @override
  bool operator ==(Object other) =>
      other is MarkupConflictingTransitionMatchers && other.from == from;

  @override
  int get hashCode => Object.hash('conflictingTransitionMatchers', from);

  @override
  String toString() =>
      'transition from `$from` must not declare both `on` and `matcher`';
}

/// Transducer transitions must have exactly one target.
final class MarkupInvalidTransducerTargetCount extends StateMachineMarkupError {
  const MarkupInvalidTransducerTargetCount({required this.from});
  final String from;

  @override
  bool operator ==(Object other) =>
      other is MarkupInvalidTransducerTargetCount && other.from == from;

  @override
  int get hashCode => Object.hash('invalidTransducerTargetCount', from);

  @override
  String toString() =>
      'transducer transition from `$from` must have exactly one target';
}

/// EOF transitions cannot consume input.
final class MarkupConsumingEndTransition extends StateMachineMarkupError {
  const MarkupConsumingEndTransition({required this.from});
  final String from;

  @override
  bool operator ==(Object other) =>
      other is MarkupConsumingEndTransition && other.from == from;

  @override
  int get hashCode => Object.hash('consumingEndTransition', from);

  @override
  String toString() => 'EOF transition from `$from` must not consume input';
}

/// A lexer matcher object is malformed.
final class MarkupInvalidMatcher extends StateMachineMarkupError {
  const MarkupInvalidMatcher({required this.context, required this.message});
  final String context;
  final String message;

  @override
  bool operator ==(Object other) =>
      other is MarkupInvalidMatcher &&
      other.context == context &&
      other.message == message;

  @override
  int get hashCode => Object.hash('invalidMatcher', context, message);

  @override
  String toString() => '$context has invalid matcher: $message';
}

/// The declared lexer done state must be final.
final class MarkupDoneStateNotFinal extends StateMachineMarkupError {
  const MarkupDoneStateNotFinal({required this.state});
  final String state;

  @override
  bool operator ==(Object other) =>
      other is MarkupDoneStateNotFinal && other.state == state;

  @override
  int get hashCode => Object.hash('doneStateNotFinal', state);

  @override
  String toString() => 'done state `$state` must be marked final';
}

/// The `$end` marker spelled without a `$` escape.
const String endInputMark = r'$end';

bool _stringListsEqual(List<String> a, List<String> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
