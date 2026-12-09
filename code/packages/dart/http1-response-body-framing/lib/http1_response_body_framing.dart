library;

// SPDX-License-Identifier: Apache-2.0
//
// Strict allocation-free HTTP/1 response body-framing policy:
// classify one response into a bounded body-consumption plan,
// rejecting transfer coding, ambiguity, and noncanonical lengths.

export 'src/body_framing.dart';
