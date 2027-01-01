package com.codingadventures.compilersourcemap;

/** Validated source location in a compiler input file. */
public record SourcePosition(String file, int line, int column, int length) {
    public SourcePosition {
        if (!Validators.isValidUtf16Text(file, Constants.MAX_FILE_LENGTH)
                || line < Constants.MIN_LINE_OR_COLUMN
                || column < Constants.MIN_LINE_OR_COLUMN
                || length < Constants.MIN_NON_NEGATIVE) {
            throw new CompilerSourceMapException.InvalidPositionException();
        }
    }

    @Override
    public String toString() {
        return file + ":" + line + ":" + column + " (len=" + length + ")";
    }
}
