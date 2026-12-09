/// Strict adapter for the independently authored GAME input
/// frame corpus (`specs/fixtures/game-input-frame-v1`), mirroring
/// `tests/conformance.rs`.
///
/// The reference decodes with a bounded JSON parser that rejects
/// duplicate fields; `dart:convert` collapses duplicates instead.
/// The sha256 digest pin below guards fixture integrity at least
/// as strongly (any substitution, including a duplicate-field
/// edit, changes the bytes), so the adapter checks exact field
/// sets, ranges, and canonical decimals on top of it.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:coding_adventures_sha256/coding_adventures_sha256.dart';

const _corpusPath = '../../../specs/fixtures/game-input-frame-v1/cases.json';
const _corpusSha256 =
    '8db2c0fdc9bb6ab93785f3bd6d5dc52183b67682ca0e8d693fcdbfaa30aff785';
const _expectedCaseIds = [
  'empty_frame_preserves_levels_and_clears_edges',
  'press_from_up',
  'release_from_down',
  'duplicate_down_is_noop',
  'duplicate_up_is_noop',
  'same_tick_tap_sets_both_edges',
  'repeated_taps_are_presence_masks',
  'down_up_down_finishes_held',
  'axis_update_and_persistence',
  'axis_last_change_wins',
  'button_slot_63_and_full_width_tick',
  'u32_player_max_and_axis_lower_bound',
  'too_many_precedes_invalid_state_and_event',
  'lowest_invalid_prior_axis_wins',
  'invalid_button_slot',
  'invalid_axis_slot_precedes_axis_value',
  'invalid_axis_value',
  'first_invalid_change_wins',
  'accept_255_changes',
  'accept_256_changes',
  'reject_257_changes',
];

class CorpusCase {
  CorpusCase({
    required this.id,
    required this.previous,
    required this.tick,
    required this.changes,
    required this.expectedFrame,
    required this.expectedError,
  });

  final String id;
  final InputState previous;
  final BigInt tick;
  final List<ActionChange> changes;
  final ActionFrame? expectedFrame;
  final FrameError? expectedError;
}

Map<String, Object?> _object(Object? value, String context) {
  if (value is Map<String, Object?>) {
    return value;
  }
  throw FormatException('$context: expected object');
}

Object? _field(Map<String, Object?> value, String name, String context) {
  if (!value.containsKey(name)) {
    throw FormatException('$context: missing field $name');
  }
  return value[name];
}

void _exactFields(
  Map<String, Object?> value,
  List<String> expected,
  String context,
) {
  final names = value.keys.toList();
  if (names.length != expected.length ||
      names.any((name) => !expected.contains(name)) ||
      expected.any((name) => names.where((got) => got == name).length != 1)) {
    throw FormatException('$context: fields $names, expected $expected');
  }
}

String _string(Object? value, String context) {
  if (value is String) {
    return value;
  }
  throw FormatException('$context: expected string');
}

int _integer(Object? value, int low, int high, String context) {
  if (value is int && value >= low && value <= high) {
    return value;
  }
  throw FormatException('$context: expected exact integer in $low..=$high');
}

BigInt _u64string(Object? value, String context) {
  final raw = _string(value, context);
  final parsed = BigInt.tryParse(raw);
  if (parsed == null || parsed < BigInt.zero || parsed > _u64max) {
    throw FormatException('$context: invalid u64 decimal');
  }
  if (parsed.toString() != raw) {
    throw FormatException('$context: non-canonical u64 decimal');
  }
  return parsed;
}

final BigInt _u64max = (BigInt.one << 64) - BigInt.one;

List<int> _axes(Object? value, String context) {
  if (value is! List || value.length != 16) {
    throw FormatException('$context: expected exactly 16 axes');
  }
  return [
    for (final raw in value) _integer(raw, -32768, 32767, context),
  ];
}

CorpusCase _readCase(Object? value) {
  final top = _object(value, 'case');
  _exactFields(top, ['id', 'input', 'expected'], 'case');
  final id = _string(_field(top, 'id', 'case'), 'case.id');
  final input = _object(_field(top, 'input', id), id);
  _exactFields(input, ['player_id', 'tick', 'state', 'changes'], '$id.input');
  final playerId = _integer(
    _field(input, 'player_id', id),
    0,
    0xffffffff,
    '$id.player_id',
  );
  final tick = _u64string(_field(input, 'tick', id), '$id.tick');
  final state = _object(_field(input, 'state', id), id);
  _exactFields(state, ['held_buttons', 'axes'], '$id.state');
  final heldButtons = _u64string(
    _field(state, 'held_buttons', id),
    '$id.state.held_buttons',
  );
  final priorAxes = _axes(_field(state, 'axes', id), '$id.state.axes');
  final previous = InputState(
    playerId: PlayerId(playerId),
    heldButtons: heldButtons,
    axes: priorAxes,
  );
  final rawChanges = _field(input, 'changes', id);
  if (rawChanges is! List) {
    throw FormatException('$id.changes: expected array');
  }
  final changes = <ActionChange>[];
  for (var index = 0; index < rawChanges.length; index++) {
    final change = _object(rawChanges[index], '$id.changes[$index]');
    final kind = _string(
      _field(change, 'kind', '$id.changes[$index]'),
      'change.kind',
    );
    if (kind == 'button') {
      _exactFields(change, ['kind', 'slot', 'down'], '$id.changes[$index]');
      final slot = _integer(_field(change, 'slot', id), 0, 255, 'button slot');
      final downValue = _field(change, 'down', id);
      if (downValue is! bool) {
        throw FormatException('$id.changes[$index].down: expected boolean');
      }
      changes.add(ActionChange.button(ButtonActionId(slot), downValue));
    } else if (kind == 'axis') {
      _exactFields(change, ['kind', 'slot', 'value'], '$id.changes[$index]');
      final slot = _integer(_field(change, 'slot', id), 0, 255, 'axis slot');
      final val = _integer(
        _field(change, 'value', id),
        -32768,
        32767,
        'axis value',
      );
      changes.add(ActionChange.axis(AxisActionId(slot), val));
    } else {
      throw FormatException('$id.changes[$index]: unknown kind $kind');
    }
  }
  final (frame, error) = _readExpected(_field(top, 'expected', id), id);
  return CorpusCase(
    id: id,
    previous: previous,
    tick: tick,
    changes: changes,
    expectedFrame: frame,
    expectedError: error,
  );
}

(ActionFrame?, FrameError?) _readExpected(Object? value, String id) {
  final top = _object(value, '$id.expected');
  final hasFrame = top.containsKey('frame');
  final hasError = top.containsKey('error');
  if (hasFrame == hasError) {
    throw FormatException('$id.expected: want exactly one of frame/error');
  }
  if (hasFrame) {
    final frame = _object(top['frame'], '$id.expected');
    _exactFields(
        frame,
        [
          'player_id',
          'tick',
          'held_buttons',
          'pressed_buttons',
          'released_buttons',
          'axes',
        ],
        '$id.expected.frame');
    final player = _integer(
      _field(frame, 'player_id', id),
      0,
      0xffffffff,
      'expected player',
    );
    final tick = _u64string(_field(frame, 'tick', id), 'expected tick');
    final held = _u64string(_field(frame, 'held_buttons', id), 'expected held');
    final pressed = _u64string(
      _field(frame, 'pressed_buttons', id),
      'expected pressed',
    );
    final released = _u64string(
      _field(frame, 'released_buttons', id),
      'expected released',
    );
    final axes = _axes(_field(frame, 'axes', id), 'expected axes');
    if (axes.contains(-32768)) {
      throw FormatException(
        '$id.expected.frame.axes: i16::MIN is outside the v1 axis domain',
      );
    }
    return (
      ActionFrame(
        playerId: PlayerId(player),
        tick: tick,
        heldButtons: held,
        pressedButtons: pressed,
        releasedButtons: released,
        axes: axes,
      ),
      null,
    );
  }
  final error = _object(top['error'], '$id.expected');
  final code = _string(_field(error, 'code', id), 'expected error code');
  FrameError parsed;
  if (code == 'TooManyChanges') {
    _exactFields(error, ['code'], 'expected TooManyChanges');
    parsed = FrameError.tooManyChanges;
  } else if (code == 'InvalidPreviousAxisValue') {
    _exactFields(
      error,
      ['code', 'axis_slot', 'value'],
      'expected prior-axis error',
    );
    parsed = FrameError.invalidPreviousAxisValue(
      axisSlot:
          _integer(_field(error, 'axis_slot', id), 0, 15, 'expected axis slot'),
      value: _integer(
        _field(error, 'value', id),
        -32768,
        32767,
        'expected axis value',
      ),
    );
  } else if (code == 'InvalidButtonActionId') {
    _exactFields(
      error,
      ['code', 'change_index', 'action_id'],
      'expected button-id error',
    );
    parsed = FrameError.invalidButtonActionId(
      changeIndex: _integer(
        _field(error, 'change_index', id),
        0,
        255,
        'expected change index',
      ),
      actionId: _integer(
        _field(error, 'action_id', id),
        64,
        255,
        'expected button id',
      ),
    );
  } else if (code == 'InvalidAxisActionId') {
    _exactFields(
      error,
      ['code', 'change_index', 'action_id'],
      'expected axis-id error',
    );
    parsed = FrameError.invalidAxisActionId(
      changeIndex: _integer(
        _field(error, 'change_index', id),
        0,
        255,
        'expected change index',
      ),
      actionId: _integer(
        _field(error, 'action_id', id),
        16,
        255,
        'expected axis id',
      ),
    );
  } else if (code == 'InvalidAxisValue') {
    _exactFields(
      error,
      ['code', 'change_index', 'axis_slot', 'value'],
      'expected axis-value error',
    );
    parsed = FrameError.invalidAxisValue(
      changeIndex: _integer(
        _field(error, 'change_index', id),
        0,
        255,
        'expected change index',
      ),
      axisSlot: _integer(
        _field(error, 'axis_slot', id),
        0,
        15,
        'expected axis slot',
      ),
      value: _integer(
        _field(error, 'value', id),
        -32768,
        32767,
        'expected axis value',
      ),
    );
  } else {
    throw FormatException('$id.expected.error: unknown code $code');
  }
  return (null, parsed);
}

/// Load and validate the whole corpus, pinning its digest and case IDs.
List<CorpusCase> loadCorpus() {
  final bytes = File(_corpusPath).readAsBytesSync();
  final digest = sha256Hex(bytes);
  if (digest != _corpusSha256) {
    throw StateError('canonical bytes changed: $digest');
  }
  final parsed = _object(
    jsonDecode(String.fromCharCodes(bytes)),
    'corpus',
  );
  _exactFields(parsed, ['version', 'suite', 'cases'], 'corpus');
  if (_integer(parsed['version'], 1, 1, 'version') != 1) {
    throw StateError('bad version');
  }
  if (_string(parsed['suite'], 'suite') != 'game-input-frame-v1') {
    throw StateError('bad suite');
  }
  final rows = parsed['cases'];
  if (rows is! List) {
    throw StateError('cases must be an array');
  }
  final cases = [for (final row in rows) _readCase(row)];
  final ids = cases.map((c) => c.id).toList()..sort();
  final expected = List.of(_expectedCaseIds)..sort();
  if (ids.join(',') != expected.join(',')) {
    throw StateError('every exact case ID must appear once: $ids');
  }
  return cases;
}
