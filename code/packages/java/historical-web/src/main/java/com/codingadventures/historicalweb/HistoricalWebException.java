package com.codingadventures.historicalweb;

import java.io.Serial;
import java.util.Objects;
import java.util.OptionalInt;

/** A profile error with a stable kind and source-relative offset. */
public final class HistoricalWebException extends IllegalArgumentException {
    @Serial
    private static final long serialVersionUID = 1L;

    private final HistoricalWebErrorKind kind;
    private final int offsetValue;
    private final boolean hasOffset;

    public HistoricalWebException(
            HistoricalWebErrorKind kind, OptionalInt offset, String message) {
        super(message);
        this.kind = Objects.requireNonNull(kind, "kind");
        OptionalInt checkedOffset = Objects.requireNonNull(offset, "offset");
        this.hasOffset = checkedOffset.isPresent();
        this.offsetValue = checkedOffset.orElse(0);
    }

    public HistoricalWebErrorKind kind() {
        return kind;
    }

    /** Byte offset for HTTP, UTF-16 code-unit offset for HTML Unicode errors. */
    public OptionalInt offset() {
        return hasOffset ? OptionalInt.of(offsetValue) : OptionalInt.empty();
    }
}
