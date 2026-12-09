// SPDX-License-Identifier: Apache-2.0
//
// Generated from required_capabilities.json. Do not edit.
// Package: fixed-point
// Declared capabilities: none (pure computation)
// Proof label: proved

/// Pure computation witness token.
///
/// This package declares zero ambient capabilities. No I/O,
/// network, filesystem, process, environment, or threading
/// handles are exposed by this module.
final class PureCapabilities {
  const PureCapabilities();

  @override
  bool operator ==(Object other) => other is PureCapabilities;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'PureCapabilities';
}
