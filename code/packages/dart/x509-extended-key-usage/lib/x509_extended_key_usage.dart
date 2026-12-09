library;

// SPDX-License-Identifier: Apache-2.0
//
// Allocation-free RFC 5280 extended key usage decoding:
// validates the 2.5.29.37 extension identifier, requires the
// value to be one exact SEQUENCE of OIDs, and retains at most
// 64 purposes in wire order.

export 'src/extended_key_usage.dart';
