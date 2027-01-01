package com.codingadventures.compilersourcemap;

import java.util.ArrayList;
import java.util.List;

/** Shared validation helpers enforcing UTF-16 scalar, range, and budget invariants. */
final class Validators {
    private Validators() {}

    static boolean isValidUtf16Text(String value, int maxLength) {
        if (value == null || value.isEmpty() || value.length() > maxLength) {
            return false;
        }
        int index = 0;
        while (index < value.length()) {
            int unit = value.charAt(index);
            if (unit == Constants.CHAR_NUL) {
                return false;
            }
            if (unit >= Constants.HIGH_SURROGATE_START && unit <= Constants.HIGH_SURROGATE_END) {
                if (index + 1 >= value.length()) {
                    return false;
                }
                int next = value.charAt(index + 1);
                if (next < Constants.LOW_SURROGATE_START || next > Constants.LOW_SURROGATE_END) {
                    return false;
                }
                index += 2;
                continue;
            }
            if (unit >= Constants.LOW_SURROGATE_START && unit <= Constants.LOW_SURROGATE_END) {
                return false;
            }
            index += 1;
        }
        return true;
    }

    static void validateIdentifier(int value) {
        if (value < Constants.MIN_NON_NEGATIVE) {
            throw new CompilerSourceMapException.InvalidIdentifierException();
        }
    }

    static void validateSpanValue(int value) {
        if (value < Constants.MIN_NON_NEGATIVE) {
            throw new CompilerSourceMapException.InvalidSpanException();
        }
    }

    static void validateSpanRange(int mcOffset, int mcLength) {
        validateSpanValue(mcOffset);
        validateSpanValue(mcLength);
        if (mcOffset > Constants.MAX_SAFE_INT32 - mcLength) {
            throw new CompilerSourceMapException.InvalidSpanException();
        }
    }

    static List<Integer> copyAndValidateIds(List<Integer> ids, int maxIdsPerEntry) {
        if (ids == null) {
            throw new CompilerSourceMapException.InvalidIdentifierException();
        }
        if (ids.size() > maxIdsPerEntry) {
            throw new CompilerSourceMapException.BudgetExceededException();
        }
        List<Integer> copied = new ArrayList<>(ids.size());
        for (Integer id : ids) {
            if (id == null) {
                throw new CompilerSourceMapException.InvalidIdentifierException();
            }
            validateIdentifier(id);
            copied.add(id);
        }
        return List.copyOf(copied);
    }
}
