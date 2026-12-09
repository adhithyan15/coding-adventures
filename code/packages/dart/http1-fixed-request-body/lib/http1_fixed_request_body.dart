library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded allocation-free HTTP/1 fixed request-body length
// binding: retain one body under an explicit ceiling, bind it to
// one exact Content-Length field, and encode its length as
// canonical shortest decimal.

export 'src/fixed_request_body.dart';
