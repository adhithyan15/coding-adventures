/// Cross-language runtime errors.
///
/// The Dart lane of the reference `error` module: the shared
/// [RuntimeError] type returned by dispatch methods.
library;

import 'value.dart';

/// Errors returned by `LangBinding` dispatch methods.
///
/// The runtime treats these as opaque transports — the binding
/// translates them into the language's own exception model.
sealed class RuntimeError implements Exception {
  const RuntimeError();
}

/// `apply_callable` on a non-callable value.
final class NotCallable extends RuntimeError {
  const NotCallable();

  @override
  bool operator ==(Object other) => other is NotCallable;

  @override
  int get hashCode => runtimeType.hashCode;

  @override
  String toString() => 'value is not callable';
}

/// `send_message`'s selector did not resolve on the receiver.
final class NoSuchMethod extends RuntimeError {
  /// Create the error.
  const NoSuchMethod({required this.selector});

  /// The selector that did not resolve.
  final SymbolId selector;

  @override
  bool operator ==(Object other) =>
      other is NoSuchMethod && other.selector == selector;

  @override
  int get hashCode => Object.hash(runtimeType, selector);

  @override
  String toString() => 'no such method: $selector';
}

/// `load_property` / `store_property` on a missing key.
final class NoSuchProperty extends RuntimeError {
  /// Create the error.
  const NoSuchProperty({required this.key});

  /// The property key.
  final SymbolId key;

  @override
  bool operator ==(Object other) => other is NoSuchProperty && other.key == key;

  @override
  int get hashCode => Object.hash(runtimeType, key);

  @override
  String toString() => 'no such property: $key';
}

/// Type mismatch in a runtime operation.
final class TypeError extends RuntimeError {
  /// Create the error.
  const TypeError(this.message);

  /// Binding-formatted human-readable message.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is TypeError && other.message == message;

  @override
  int get hashCode => Object.hash(runtimeType, message);

  @override
  String toString() => 'type error: $message';
}

/// A binding-defined error, opaque to the runtime.
final class Custom extends RuntimeError {
  /// Create the error.
  const Custom(this.message);

  /// The opaque message.
  final String message;

  @override
  bool operator ==(Object other) => other is Custom && other.message == message;

  @override
  int get hashCode => Object.hash(runtimeType, message);

  @override
  String toString() => message;
}

/// A builtin hit one of the standard traps rather than a type mismatch.
final class Trap extends RuntimeError {
  /// Create the error.
  const Trap({required this.kind});

  /// The trap's registered name, e.g. `"Trap.Bounds"`. Not checked
  /// against the registry here (this crate has no such dependency).
  final String kind;

  @override
  bool operator ==(Object other) => other is Trap && other.kind == kind;

  @override
  int get hashCode => Object.hash(runtimeType, kind);

  @override
  String toString() => 'trap: $kind';
}
