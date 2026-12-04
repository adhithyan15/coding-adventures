/// Version to state-machine definition lookup.
///
/// The Ruby 1.8 TOML is the canonical baseline shared by every era;
/// only the machine name differs per era.
library;

import 'package:coding_adventures_state_machine/state_machine.dart';
import 'package:coding_adventures_state_machine_markup_deserializer/state_machine_markup_deserializer.dart';

import 'ruby_1_8_states.dart';

/// All era versions modelled by the spec, in chronological order.
/// `1.8` is also the default when callers pass `""`.
const List<String> eraVersions = [
  '1.0',
  '1.6',
  '1.8',
  '1.9.1',
  '1.9.3',
  '2.0',
  '2.1',
  '2.3',
  '2.5',
  '2.6',
  '2.7',
  '3.0',
  '3.1',
  '3.2',
  '3.3',
];

/// Load the state-machine definition for [version].
///
/// Throws a [String] message on failure, mirroring the reference's
/// `Result<_, String>` channel.
StateMachineDefinition definitionForVersion(String version) {
  final String canonical;
  if (version.isEmpty) {
    canonical = '1.8';
  } else if (eraVersions.contains(version)) {
    canonical = version;
  } else {
    throw 'ruby lexer: version `$version` is not a recognized Ruby era — '
        'see code/specs/ruby-version-evolution.md for the list of 15 supported eras';
  }
  final source = eraToml(canonical);
  try {
    return fromStatesToml(source);
    // coverage:ignore-start
    // PROOF: unreachable — the embedded TOML parses for all 15 eras
    // (pinned by the machine tests); era retagging only renames the
    // machine.
  } on StateMachineMarkupError catch (e) {
    throw 'ruby lexer: failed to parse TOML — $e';
    // coverage:ignore-end
  }
}

/// Materialize the per-era TOML: the 1.8 baseline with only the
/// machine `name` retagged.
String eraToml(String version) {
  if (version == '1.8') {
    return ruby18StatesToml;
  }
  return ruby18StatesToml.replaceFirst(
      'name = "ruby-1.8-lexer"', 'name = "ruby-$version-lexer"');
}
