library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded RSA-PSS encoded-message layout: validate the public
// `maskedDB || H || 0xbc` outer shape under caller-selected
// hash and salt lengths.

export 'src/encoded_message_layout.dart';
