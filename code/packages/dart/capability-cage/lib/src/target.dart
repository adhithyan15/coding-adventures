/// Closed target grammars of Spec 13 for the device categories and for the
/// `fs` `web-storage:<name>` form.
///
/// ```text
///   audio, gpu               "default", a label, or "*"
///   clipboard, notification  "default"
///   bluetooth                "service:<uuid>", a label, or "*"
///   hid                      "<vid>:<pid>", "usage:<page>:<id>", or "*"
///   serial                   a label, "COM<n>", or a /dev/ path or glob
///   fs "web-storage:<name>"  read and write only
/// ```
///
/// A label is chosen by the application. It holds no `/`, `\`, `:` or `*`, so
/// it can never be mistaken for a path, a `host:port` or a pattern.
library;

import 'category.dart';

/// Prefix of the browser-persistence target form.
const webStoragePrefix = 'web-storage:';

const _deviceCategories = {
  Category.audio,
  Category.clipboard,
  Category.gpu,
  Category.serial,
  Category.bluetooth,
  Category.hid,
  Category.notification,
};

/// Whether [category] is one of the seven device categories.
bool isDeviceCategory(Category category) =>
    _deviceCategories.contains(category);

// `(?![\s\S])` is a true end of input, so a trailing newline never passes.
final _name = RegExp(r'^[A-Za-z0-9._-]+(?![\s\S])');
final _label = RegExp(r'^[A-Za-z0-9][A-Za-z0-9._-]*(?![\s\S])');
final _serviceUuid = RegExp(
    r'^service:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}(?![\s\S])');
final _hidId = RegExp(r'^(usage:)?[0-9a-f]{4}:[0-9a-f]{4}(?![\s\S])');

/// `tty` or `cu.`, at least one more character, then `*`s separated by
/// literals. Checked by splitting, so the time is linear: a regular
/// expression with nested repetition backtracks quadratically here.
bool _isSerialGlob(String segment) {
  final String rest;
  if (segment.startsWith('tty')) {
    rest = segment.substring('tty'.length);
  } else if (segment.startsWith('cu.')) {
    rest = segment.substring('cu.'.length);
  } else {
    return false;
  }
  final pieces = rest.split('*');
  if (pieces.length < 2) return false;
  // Every piece before a star is non-empty: no `tty*`, no `**`.
  for (var i = 0; i < pieces.length; i++) {
    final piece = pieces[i];
    if (piece.isEmpty) {
      if (i != pieces.length - 1) return false;
    } else if (!_name.hasMatch(piece)) {
      return false;
    }
  }
  return true;
}

/// Whether [target] fits the grammar of ([category], [action]). Categories
/// without a closed grammar accept any target here.
bool isValidTarget(Category category, Action action, String target) {
  final isLabel = _label.hasMatch(target) && target != 'default';
  switch (category) {
    case Category.audio:
    case Category.gpu:
      return target == '*' || _label.hasMatch(target);
    case Category.clipboard:
    case Category.notification:
      return target == 'default';
    case Category.bluetooth:
      return target == '*' || isLabel || _serviceUuid.hasMatch(target);
    case Category.hid:
      return target == '*' || _hidId.hasMatch(target);
    case Category.serial:
      // "COM<n>" is itself label-shaped, so it needs no case of its own.
      return isLabel || _isSerialPath(target);
    case Category.fs:
      if (!target.startsWith(webStoragePrefix)) return true;
      return (action == Action.read || action == Action.write) &&
          _name.hasMatch(target.substring(webStoragePrefix.length));
    case Category.net:
    case Category.proc:
    case Category.env:
    case Category.ffi:
    case Category.time:
    case Category.stdin:
    case Category.stdout:
    case Category.rand:
    case Category.thread:
    case Category.ui:
      return true;
  }
}

/// An absolute `/dev/` path, or one whose final segment is a restricted glob.
bool _isSerialPath(String target) {
  if (!target.startsWith('/dev/')) return false;
  final segments = target.substring('/dev/'.length).split('/');
  for (var i = 0; i < segments.length; i++) {
    final segment = segments[i];
    if (segment.isEmpty || segment == '.' || segment == '..') return false;
    if (_name.hasMatch(segment)) continue;
    if (i != segments.length - 1 || !_isSerialGlob(segment)) {
      return false;
    }
  }
  return true;
}
