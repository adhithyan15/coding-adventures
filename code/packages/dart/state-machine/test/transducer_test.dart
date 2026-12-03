/// Mirror of the reference `transducer_test` integration suite.
library;

import 'package:coding_adventures_state_machine/state_machine.dart';
import 'package:test/test.dart';

/// Matches a definition import failure whose message contains [part].
Matcher throwsDefinitionError(String part) {
  return throwsA(isA<StateMachineDefinitionError>()
      .having((e) => e.message, 'message', contains(part)));
}

sealed class HtmlToken {
  const HtmlToken();
}

final class HtmlText extends HtmlToken {
  const HtmlText(this.text);
  final String text;

  @override
  bool operator ==(Object other) => other is HtmlText && other.text == text;

  @override
  int get hashCode => Object.hash('text', text);
}

final class HtmlStartTag extends HtmlToken {
  const HtmlStartTag(this.name);
  final String name;

  @override
  bool operator ==(Object other) => other is HtmlStartTag && other.name == name;

  @override
  int get hashCode => Object.hash('start', name);
}

final class HtmlEndTag extends HtmlToken {
  const HtmlEndTag(this.name);
  final String name;

  @override
  bool operator ==(Object other) => other is HtmlEndTag && other.name == name;

  @override
  int get hashCode => Object.hash('end', name);
}

final class HtmlEof extends HtmlToken {
  const HtmlEof();

  @override
  bool operator ==(Object other) => other is HtmlEof;

  @override
  int get hashCode => 'eof'.hashCode;
}

class MiniHtmlTokenizer {
  String text = '';
  String tagName = '';
  bool currentTagIsEnd = false;
  final List<HtmlToken> tokens = [];

  void apply(List<String> effects, String? current) {
    for (final effect in effects) {
      switch (effect) {
        case 'append_text(current)':
          text += current!;
        case 'flush_text':
          if (text.isNotEmpty) {
            tokens.add(HtmlText(text));
            text = '';
          }
        case 'create_start_tag':
          currentTagIsEnd = false;
          tagName = '';
        case 'create_end_tag':
          currentTagIsEnd = true;
          tagName = '';
        case 'append_tag_name(current_lowercase)':
          tagName += current!.toLowerCase();
        case 'emit_current_tag':
          final name = tagName;
          tagName = '';
          tokens.add(currentTagIsEnd ? HtmlEndTag(name) : HtmlStartTag(name));
        case 'emit(EOF)':
          tokens.add(const HtmlEof());
        default:
          throw StateError('unknown effect $effect');
      }
    }
  }
}

EffectfulStateMachine htmlSkeletonMachine() {
  return EffectfulStateMachine(
    <String>{
      'data',
      'tag_open',
      'tag_name',
      'end_tag_open',
      'end_tag_name',
      'done'
    },
    <String>{'<', '/', '>', 'h', 'e', 'l', 'o', 'b', 'x'},
    [
      const EffectfulTransition(
        source: 'data',
        matcher: EffectfulEventMatcher('<'),
        target: 'tag_open',
      ).withEffects(['flush_text']),
      const EffectfulTransition(
        source: 'data',
        matcher: EffectfulEndMatcher(),
        target: 'done',
      ).withEffects(['flush_text', 'emit(EOF)']).consuming(false),
      const EffectfulTransition(
        source: 'data',
        matcher: EffectfulAnyMatcher(),
        target: 'data',
      ).withEffects(['append_text(current)']),
      const EffectfulTransition(
        source: 'tag_open',
        matcher: EffectfulEventMatcher('/'),
        target: 'end_tag_open',
      ),
      const EffectfulTransition(
        source: 'tag_open',
        matcher: EffectfulAnyMatcher(),
        target: 'tag_name',
      ).withEffects(['create_start_tag', 'append_tag_name(current_lowercase)']),
      const EffectfulTransition(
        source: 'tag_name',
        matcher: EffectfulEventMatcher('>'),
        target: 'data',
      ).withEffects(['emit_current_tag']),
      const EffectfulTransition(
        source: 'tag_name',
        matcher: EffectfulAnyMatcher(),
        target: 'tag_name',
      ).withEffects(['append_tag_name(current_lowercase)']),
      const EffectfulTransition(
        source: 'end_tag_open',
        matcher: EffectfulAnyMatcher(),
        target: 'end_tag_name',
      ).withEffects(['create_end_tag', 'append_tag_name(current_lowercase)']),
      const EffectfulTransition(
        source: 'end_tag_name',
        matcher: EffectfulEventMatcher('>'),
        target: 'data',
      ).withEffects(['emit_current_tag']),
      const EffectfulTransition(
        source: 'end_tag_name',
        matcher: EffectfulAnyMatcher(),
        target: 'end_tag_name',
      ).withEffects(['append_tag_name(current_lowercase)']),
    ],
    'data',
    <String>{'done'},
  );
}

void main() {
  test('effectful_machine_can_drive_html_tokenizer_skeleton', () {
    final machine = htmlSkeletonMachine();
    final tokenizer = MiniHtmlTokenizer();

    const input = 'hello<b>x</b>';
    for (final rune in input.runes) {
      final event = String.fromCharCode(rune);
      final step = machine.process(EffectfulInput.event(event));
      expect(step.consume, isTrue);
      tokenizer.apply(step.effects, event);
    }
    final step = machine.process(const EffectfulInput.end());
    expect(step.consume, isFalse);
    tokenizer.apply(step.effects, null);

    expect(
      tokenizer.tokens,
      [
        const HtmlText('hello'),
        const HtmlStartTag('b'),
        const HtmlText('x'),
        const HtmlEndTag('b'),
        const HtmlEof(),
      ],
    );
    expect(machine.currentState, 'done');
    expect(machine.isFinal(), isTrue);
    expect(machine.trace.length, input.runes.length + 1);
  });

  test('effectful_machine_round_trips_through_definition_layer', () {
    final machine = htmlSkeletonMachine();
    final definition = machine.toDefinition('html-skeleton');
    final imported = EffectfulStateMachine.fromDefinition(definition);

    expect(definition.kind.asString, 'transducer');
    expect(
        definition.transitions.any((transition) => transition.on == anyInput),
        isTrue);
    expect(
        definition.transitions.any(
            (transition) => transition.on == endInput && !transition.consume),
        isTrue);
    expect(imported.currentState, 'data');
    expect(imported.transitions.length, machine.transitions.length);
  });

  test('effectful_machine_imports_typed_matcher_definitions', () {
    final definition = StateMachineDefinition(
      name: 'typed-html-skeleton',
      kind: MachineKind.transducer,
      alphabet: ['<', 'x'],
      initial: 'data',
      states: [
        const StateDefinition(id: 'data', initial: true),
        const StateDefinition(id: 'tag_open'),
        const StateDefinition(id: 'done', finalState: true),
      ],
      transitions: [
        const TransitionDefinition(
          from: 'data',
          to: ['tag_open'],
          on: null,
          consume: true,
          actions: ['flush_text'],
          matcher: MatcherLiteral('<'),
        ),
        const TransitionDefinition(
          from: 'data',
          to: ['done'],
          on: null,
          consume: false,
          actions: ['emit(EOF)'],
          matcher: MatcherEof(),
        ),
        const TransitionDefinition(
          from: 'tag_open',
          to: ['tag_open'],
          on: null,
          consume: true,
          actions: ['append_text(current)'],
          matcher: MatcherAnything(),
        ),
      ],
    );

    final machine = EffectfulStateMachine.fromDefinition(definition);

    final open = machine.process(EffectfulInput.event('<'));
    expect(open.consume, isTrue);
    expect(open.effects, ['flush_text']);
    expect(machine.currentState, 'tag_open');

    final any = machine.process(EffectfulInput.event('x'));
    expect(any.consume, isTrue);
    expect(any.effects, ['append_text(current)']);
    expect(machine.currentState, 'tag_open');
  });

  test('effectful_machine_executes_range_and_one_of_matchers', () {
    final definition = StateMachineDefinition(
      name: 'numeric-character-reference',
      kind: MachineKind.transducer,
      initial: 'data',
      states: [
        const StateDefinition(id: 'data', initial: true),
        const StateDefinition(id: 'hex'),
      ],
      transitions: [
        const TransitionDefinition(
          from: 'data',
          to: ['data'],
          on: null,
          consume: true,
          actions: ['append_digit'],
          matcher: MatcherRange(start: '0', end: '9'),
        ),
        const TransitionDefinition(
          from: 'data',
          to: ['hex'],
          on: null,
          consume: true,
          actions: ['switch_to_hex'],
          matcher: MatcherOneOf('xX'),
        ),
      ],
    );

    final machine = EffectfulStateMachine.fromDefinition(definition);

    final digit = machine.process(EffectfulInput.event('7'));
    expect(digit.effects, ['append_digit']);
    expect(machine.currentState, 'data');

    final hex = machine.process(EffectfulInput.event('X'));
    expect(hex.effects, ['switch_to_hex']);
    expect(machine.currentState, 'hex');
  });

  test('effectful_machine_rejects_consuming_eof_transition', () {
    expect(
      () => EffectfulStateMachine(
        <String>{'data', 'done'},
        <String>{'x'},
        [
          const EffectfulTransition(
            source: 'data',
            matcher: EffectfulEndMatcher(),
            target: 'done',
          ),
        ],
        'data',
        <String>{'done'},
      ),
      throwsDefinitionError('EOF'),
    );
  });

  test('any_transition_accepts_events_outside_declared_alphabet', () {
    final machine = EffectfulStateMachine(
      <String>{'data'},
      <String>{'<'},
      [
        const EffectfulTransition(
          source: 'data',
          matcher: EffectfulAnyMatcher(),
          target: 'data',
        ).withEffects(['append_text(current)']),
      ],
      'data',
      <String>{},
    );

    final step = machine.process(EffectfulInput.event('unicode-snowman'));

    expect(step.effects, ['append_text(current)']);
  });

  test('effectful_matcher_semantics', () {
    expect(const EffectfulMatcher.event('x').asDefinitionEvent(), 'x');
    expect(const EffectfulMatcher.oneOf('ab').asDefinitionEvent(), anyInput);
    expect(const EffectfulMatcher.range(start: 48, end: 57).asDefinitionEvent(),
        anyInput);
    expect(const EffectfulMatcher.any().asDefinitionEvent(), anyInput);
    expect(const EffectfulMatcher.end().asDefinitionEvent(), endInput);
    expect(anyInput, r'$any');
    expect(endInput, r'$end');
    // Input equality and rendering.
    expect(EffectfulInput.event('x') == EffectfulInput.event('x'), isTrue);
    expect(EffectfulInput.event('x') == EffectfulInput.event('y'), isFalse);
    expect(EffectfulInput.event('x') == const EffectfulInput.end(), isFalse);
    expect('${EffectfulInput.event('x')}', contains('x'));
    expect('${const EffectfulInput.end()}', contains('End'));
    // Matcher equality across types.
    expect(const EffectfulMatcher.event('x') == const EffectfulMatcher.any(),
        isFalse);
    expect(const EffectfulMatcher.oneOf('a') == const EffectfulMatcher.any(),
        isFalse);
    expect(
        const EffectfulMatcher.range(start: 1, end: 2) ==
            const EffectfulMatcher.range(start: 1, end: 3),
        isFalse);
    expect(
        const EffectfulMatcher.end() == const EffectfulMatcher.any(), isFalse);
    // Transition builders and value semantics.
    const base = EffectfulTransition(
      source: 's',
      matcher: EffectfulAnyMatcher(),
      target: 't',
    );
    expect(base.effects, isEmpty);
    expect(base.consume, isTrue);
    final withFx = base.withEffects(['a', 'b']);
    expect(withFx.effects, ['a', 'b']);
    expect(base.effects, isEmpty);
    expect(base.consuming(false).consume, isFalse);
    expect(base.consuming(true).consume, isTrue);
    expect(base == base.withEffects([]), isTrue);
    expect(base.hashCode, base.withEffects([]).hashCode);
    expect(base == base.consuming(false), isFalse);
    expect('$base', contains('s'));
    const step = EffectfulStep(
        from: 'a', input: 'x', to: 'b', effects: ['e'], consume: true);
    expect(step == step, isTrue);
    expect(
        step ==
            const EffectfulStep(
                from: 'a', input: 'x', to: 'b', effects: ['e'], consume: false),
        isFalse);
    expect('$step', contains('a'));
  });

  test('effectful_one_of_and_range_matching_edges', () {
    EffectfulStateMachine oneOfMachine() {
      return EffectfulStateMachine(
        <String>{'s'},
        <String>{},
        [
          const EffectfulTransition(
            source: 's',
            matcher: EffectfulOneOfMatcher('ab'),
            target: 's',
          ),
        ],
        's',
        <String>{},
      );
    }

    expect(oneOfMachine().process(EffectfulInput.event('a')).to, 's');
    // Multi-scalar events never match scalar matchers.
    expect(() => oneOfMachine().process(EffectfulInput.event('ab')),
        throwsDefinitionError('No transition'));
    expect(() => oneOfMachine().process(EffectfulInput.event('')),
        throwsDefinitionError('No transition'));
    expect(() => oneOfMachine().process(EffectfulInput.event('z')),
        throwsDefinitionError('No transition'));
    // End input never matches a scalar matcher.
    expect(() => oneOfMachine().process(const EffectfulInput.end()),
        throwsDefinitionError('EOF'));

    EffectfulStateMachine rangeMachine() {
      return EffectfulStateMachine(
        <String>{'s'},
        <String>{},
        [
          const EffectfulTransition(
            source: 's',
            matcher: EffectfulRangeMatcher(start: 48, end: 57),
            target: 's',
          ),
        ],
        's',
        <String>{},
      );
    }

    expect(rangeMachine().process(EffectfulInput.event('0')).to, 's');
    expect(rangeMachine().process(EffectfulInput.event('9')).to, 's');
    expect(() => rangeMachine().process(EffectfulInput.event('/')),
        throwsDefinitionError('No transition'));
    expect(() => rangeMachine().process(EffectfulInput.event(':')),
        throwsDefinitionError('No transition'));
    expect(() => rangeMachine().process(EffectfulInput.event('42')),
        throwsDefinitionError('No transition'));

    // Scalar matchers round-trip through definitions with $any events.
    final definition = rangeMachine().toDefinition('r');
    expect(definition.transitions.single.on, anyInput);
    expect(definition.transitions.single.matcher,
        const MatcherDefinition.range(start: '0', end: '9'));
    final oneOfDefinition = oneOfMachine().toDefinition('o');
    expect(oneOfDefinition.transitions.single.matcher,
        const MatcherDefinition.oneOf('ab'));
  });

  test('effectful_machine_construction_edges', () {
    List<EffectfulTransition> none() => [];
    expect(
      () => EffectfulStateMachine(
          <String>{}, <String>{}, none(), 's', <String>{}),
      throwsDefinitionError('non-empty'),
    );
    expect(
      () => EffectfulStateMachine(
          <String>{'s'}, <String>{}, none(), 'missing', <String>{}),
      throwsDefinitionError('Initial state'),
    );
    expect(
      () => EffectfulStateMachine(
          <String>{'s'}, <String>{}, none(), 's', <String>{'missing'}),
      throwsDefinitionError('Final state'),
    );
    expect(
      () => EffectfulStateMachine(
        <String>{'s'},
        <String>{},
        [
          const EffectfulTransition(
            source: 'missing',
            matcher: EffectfulAnyMatcher(),
            target: 's',
          ),
        ],
        's',
        <String>{},
      ),
      throwsDefinitionError('source'),
    );
    expect(
      () => EffectfulStateMachine(
        <String>{'s'},
        <String>{},
        [
          const EffectfulTransition(
            source: 's',
            matcher: EffectfulAnyMatcher(),
            target: 'missing',
          ),
        ],
        's',
        <String>{},
      ),
      throwsDefinitionError('target'),
    );
    expect(
      () => EffectfulStateMachine(
        <String>{'s'},
        <String>{},
        [
          const EffectfulTransition(
            source: 's',
            matcher: EffectfulEventMatcher('x'),
            target: 's',
          ),
        ],
        's',
        <String>{},
      ),
      throwsDefinitionError('not in the alphabet'),
    );
  });

  test('effectful_machine_runtime_edges', () {
    final machine = EffectfulStateMachine(
      <String>{'s', 't'},
      <String>{'x'},
      [
        const EffectfulTransition(
          source: 's',
          matcher: EffectfulEventMatcher('x'),
          target: 't',
        ),
      ],
      's',
      <String>{'t'},
    );
    expect(machine.hasState('s'), isTrue);
    expect(machine.hasState('missing'), isFalse);
    expect(machine.isFinal(), isFalse);
    expect(machine.states, <String>{'s', 't'});
    expect(machine.alphabet, <String>{'x'});
    expect(machine.initial, 's');
    machine.process(EffectfulInput.event('x'));
    expect(machine.isFinal(), isTrue);
    expect(machine.trace.single.input, 'x');
    machine.reset();
    expect(machine.currentState, 's');
    expect(machine.trace, isEmpty);
    expect(machine.isFinal(), isFalse);
    // Unknown event with no broad transition.
    expect(() => machine.process(EffectfulInput.event('y')),
        throwsDefinitionError('not in the alphabet'));
    // Known event with no matching transition from here.
    final stuck = EffectfulStateMachine(
      <String>{'s', 't'},
      <String>{'x'},
      [
        const EffectfulTransition(
          source: 't',
          matcher: EffectfulEventMatcher('x'),
          target: 't',
        ),
      ],
      's',
      <String>{},
    );
    expect(() => stuck.process(EffectfulInput.event('x')),
        throwsDefinitionError("No transition from state 's' on 'x'"));
    // End input with no End transition reports EOF.
    expect(() => stuck.process(const EffectfulInput.end()),
        throwsDefinitionError('on EOF'));
  });

  test('effectful_import_rejects_malformed_definitions', () {
    StateMachineDefinition minimal() {
      return StateMachineDefinition(
        name: 'minimal',
        kind: MachineKind.transducer,
        initial: 'start',
        alphabet: ['tick'],
        states: [const StateDefinition(id: 'start', initial: true)],
        transitions: [
          const TransitionDefinition(from: 'start', on: 'tick', to: ['start']),
        ],
      );
    }

    expect(
        () => EffectfulStateMachine.fromDefinition(
            minimal().copyWith(kind: MachineKind.dfa)),
        throwsDefinitionError('expected transducer'));
    expect(
        () => EffectfulStateMachine.fromDefinition(minimal().copyWith(states: [
              const StateDefinition(id: 'start', initial: true),
              const StateDefinition(id: 'start')
            ])),
        throwsDefinitionError('Duplicate state'));
    expect(
        () => EffectfulStateMachine.fromDefinition(minimal()
            .copyWith(states: [const StateDefinition(id: '', initial: true)])),
        throwsDefinitionError('must not be empty'));
    expect(
        () => EffectfulStateMachine.fromDefinition(
            minimal().copyWith(initial: null)),
        throwsDefinitionError('declare an initial state'));
    expect(
        () => EffectfulStateMachine.fromDefinition(
            minimal().copyWith(states: [const StateDefinition(id: 'start')])),
        throwsDefinitionError('exactly one initial'));
    expect(
        () => EffectfulStateMachine.fromDefinition(minimal().copyWith(
              states: [
                const StateDefinition(id: 'start', initial: true),
                const StateDefinition(id: 'other', initial: true),
              ],
            )),
        throwsDefinitionError('exactly one initial'));
    expect(
        () => EffectfulStateMachine.fromDefinition(minimal().copyWith(
              states: [
                const StateDefinition(id: 'start'),
                const StateDefinition(id: 'other', initial: true),
              ],
            )),
        throwsDefinitionError('mismatch'));
    expect(
        () => EffectfulStateMachine.fromDefinition(
            minimal().copyWith(stackAlphabet: [r'$'])),
        throwsDefinitionError('stack alphabet'));
    expect(
        () => EffectfulStateMachine.fromDefinition(
            minimal().copyWith(initialStack: r'$')),
        throwsDefinitionError('initial stack'));
    final twoTargets = minimal().copyWith(transitions: [
      const TransitionDefinition(from: 'start', on: 'tick', to: ['a', 'b']),
    ]);
    expect(() => EffectfulStateMachine.fromDefinition(twoTargets),
        throwsDefinitionError('exactly one target'));
    final stacked = minimal().copyWith(transitions: [
      const TransitionDefinition(
          from: 'start', on: 'tick', to: ['start'], stackPop: r'$'),
    ]);
    expect(() => EffectfulStateMachine.fromDefinition(stacked),
        throwsDefinitionError('stack effects'));
    for (final matcher in [
      const MatcherDefinition.class_('c'),
      const MatcherDefinition.anyOfClasses(['a']),
      const MatcherDefinition.lookahead(MatcherDefinition.eof()),
    ]) {
      final bad = minimal().copyWith(transitions: [
        TransitionDefinition(
            from: 'start', on: 'tick', to: ['start'], matcher: matcher),
      ]);
      expect(() => EffectfulStateMachine.fromDefinition(bad),
          throwsDefinitionError('not executable'));
    }
    final nullOn = minimal().copyWith(transitions: [
      const TransitionDefinition(from: 'start', on: null, to: ['start']),
    ]);
    expect(() => EffectfulStateMachine.fromDefinition(nullOn),
        throwsDefinitionError(r'must use `$end`'));
    final emptyBound = minimal().copyWith(transitions: [
      const TransitionDefinition(
        from: 'start',
        on: null,
        to: ['start'],
        matcher: MatcherDefinition.range(start: '', end: '9'),
      ),
    ]);
    expect(() => EffectfulStateMachine.fromDefinition(emptyBound),
        throwsDefinitionError('exactly one code point'));
    final wideBound = minimal().copyWith(transitions: [
      const TransitionDefinition(
        from: 'start',
        on: null,
        to: ['start'],
        matcher: MatcherDefinition.range(start: '0', end: '99'),
      ),
    ]);
    expect(() => EffectfulStateMachine.fromDefinition(wideBound),
        throwsDefinitionError('exactly one code point'));
  });

  test('effectful_hash_and_compare_arms', () {
    expect(
        EffectfulInput.event('x').hashCode, EffectfulInput.event('x').hashCode);
    expect(const EffectfulInput.end() == const EffectfulInput.end(), isTrue);
    expect(const EffectfulInput.end().hashCode,
        const EffectfulInput.end().hashCode);
    expect(const EffectfulMatcher.event('x').hashCode,
        const EffectfulMatcher.event('x').hashCode);
    expect(const EffectfulMatcher.oneOf('a').hashCode,
        const EffectfulMatcher.oneOf('a').hashCode);
    expect(const EffectfulMatcher.range(start: 1, end: 2).hashCode,
        const EffectfulMatcher.range(start: 1, end: 2).hashCode);
    expect(const EffectfulMatcher.end().hashCode,
        const EffectfulMatcher.end().hashCode);
    const a = EffectfulStep(
        from: 'a', input: 'x', to: 'b', effects: ['e'], consume: true);
    expect(a.hashCode, a.hashCode);
    expect(
        a ==
            const EffectfulStep(
                from: 'a',
                input: 'x',
                to: 'b',
                effects: ['e', 'f'],
                consume: true),
        isFalse);
    expect(
        a ==
            const EffectfulStep(
                from: 'a', input: 'x', to: 'b', effects: ['z'], consume: true),
        isFalse);
  });

  test('effectful_import_accepts_plain_string_events', () {
    final definition = StateMachineDefinition(
      name: 'plain',
      kind: MachineKind.transducer,
      initial: 'start',
      alphabet: ['tick'],
      states: [const StateDefinition(id: 'start', initial: true)],
      transitions: [
        const TransitionDefinition(
            from: 'start', on: 'tick', to: ['start'], actions: ['tock']),
      ],
    );
    final machine = EffectfulStateMachine.fromDefinition(definition);
    final step = machine.process(EffectfulInput.event('tick'));
    expect(step.effects, ['tock']);
    expect(machine.currentState, 'start');
  });

  test('effectful_machine_allows_controlled_runtime_state_hops', () {
    final machine = EffectfulStateMachine(
      <String>{'data', 'escaped'},
      <String>{'x'},
      [
        const EffectfulTransition(
          source: 'escaped',
          matcher: EffectfulAnyMatcher(),
          target: 'data',
        ),
      ],
      'data',
      <String>{},
    );

    machine.setCurrentState('escaped');
    expect(machine.currentState, 'escaped');

    expect(() => machine.setCurrentState('missing'),
        throwsDefinitionError('Unknown state'));
  });
}
