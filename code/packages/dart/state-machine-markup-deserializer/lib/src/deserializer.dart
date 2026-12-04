/// Strict State Machine Markup deserialization for typed definitions.
library;

import 'package:coding_adventures_state_machine/state_machine.dart';

import 'parser.dart';
import 'validate.dart';

/// Parse State Machine Markup v1 text into a validated typed definition.
StateMachineDefinition fromStatesToml(String source) {
  final raw = parseDocument(source);
  final definition = raw.intoDefinition();
  validateDefinition(definition);
  return definition;
}
