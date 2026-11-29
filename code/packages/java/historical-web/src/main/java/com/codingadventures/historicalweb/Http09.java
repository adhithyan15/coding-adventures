package com.codingadventures.historicalweb;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Objects;
import java.util.OptionalInt;

/** In-memory codecs for the CERN 1991 HTTP/0.9 wire profile. */
public final class Http09 {
    private static final int PREFIX_LENGTH = 4;
    private static final int CRLF_LENGTH = 2;

    private Http09() {}

    /** Encodes a nonempty printable-ASCII address as {@code GET SP address CRLF}. */
    public static byte[] encodeRequest(byte[] address) {
        Objects.requireNonNull(address, "address");
        if (address.length == 0) {
            throw new HistoricalWebException(
                    HistoricalWebErrorKind.INVALID_ADDRESS,
                    OptionalInt.empty(),
                    "HTTP/0.9 address must not be empty.");
        }

        for (int index = 0; index < address.length; index++) {
            int value = Byte.toUnsignedInt(address[index]);
            if (value < 0x21 || value > 0x7e) {
                throw new HistoricalWebException(
                        HistoricalWebErrorKind.INVALID_ADDRESS,
                        OptionalInt.of(index),
                        "HTTP/0.9 address must contain printable ASCII bytes.");
            }
        }

        // The checked offsets prove the subsequent arraycopy ranges fit.
        int addressEnd = Math.addExact(PREFIX_LENGTH, address.length);
        int requestLength = Math.addExact(addressEnd, CRLF_LENGTH);
        byte[] request = new byte[requestLength];
        request[0] = (byte) 'G';
        request[1] = (byte) 'E';
        request[2] = (byte) 'T';
        request[3] = (byte) ' ';
        System.arraycopy(address, 0, request, PREFIX_LENGTH, address.length);
        request[addressEnd] = '\r';
        request[addressEnd + 1] = '\n';
        return request;
    }

    /** Parses one request and returns a fresh copy of the address bytes. */
    public static byte[] parseRequest(byte[] request) {
        Objects.requireNonNull(request, "request");
        int compared = Math.min(request.length, PREFIX_LENGTH);
        for (int index = 0; index < compared; index++) {
            if (request[index] != prefixByte(index)) {
                throw invalidRequest(index);
            }
        }
        if (request.length < PREFIX_LENGTH) {
            throw invalidRequest(request.length);
        }

        int framedEnd;
        int length = request.length;
        if (length >= 2 && request[length - 2] == '\r' && request[length - 1] == '\n') {
            framedEnd = length - 2;
        } else if (length >= 1 && request[length - 1] == '\n') {
            framedEnd = length - 1;
        } else {
            throw invalidRequest(length);
        }

        if (framedEnd <= PREFIX_LENGTH) {
            throw invalidRequest(PREFIX_LENGTH);
        }
        int addressLength = framedEnd - PREFIX_LENGTH;
        for (int index = 0; index < addressLength; index++) {
            int value = Byte.toUnsignedInt(request[PREFIX_LENGTH + index]);
            if (value < 0x21 || value > 0x7e) {
                throw invalidRequest(PREFIX_LENGTH + index);
            }
        }
        return Arrays.copyOfRange(request, PREFIX_LENGTH, framedEnd);
    }

    /** Decodes an ASCII response body, preserving every accepted byte. */
    public static String decodeResponse(byte[] body) {
        Objects.requireNonNull(body, "body");
        for (int index = 0; index < body.length; index++) {
            if (Byte.toUnsignedInt(body[index]) > 0x7f) {
                throw new HistoricalWebException(
                        HistoricalWebErrorKind.INVALID_RESPONSE,
                        OptionalInt.of(index),
                        "HTTP/0.9 response body must contain ASCII bytes.");
            }
        }
        return body.length == 0 ? "" : new String(body, StandardCharsets.US_ASCII);
    }

    private static byte prefixByte(int index) {
        return switch (index) {
            case 0 -> (byte) 'G';
            case 1 -> (byte) 'E';
            case 2 -> (byte) 'T';
            default -> (byte) ' ';
        };
    }

    private static HistoricalWebException invalidRequest(int offset) {
        return new HistoricalWebException(
                HistoricalWebErrorKind.INVALID_REQUEST,
                OptionalInt.of(offset),
                "Malformed HTTP/0.9 request.");
    }
}
