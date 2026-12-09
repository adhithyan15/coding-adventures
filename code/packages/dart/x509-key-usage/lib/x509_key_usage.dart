library;

// SPDX-License-Identifier: Apache-2.0
//
// Allocation-free RFC 5280 key usage decoding: validates the
// 2.5.29.15 extension identifier, requires the value to be one exact BIT
// STRING, and folds the DER named bits into a normalized mask.

export 'src/key_usage.dart';
