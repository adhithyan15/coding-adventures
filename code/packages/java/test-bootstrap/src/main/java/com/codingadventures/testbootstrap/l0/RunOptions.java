package com.codingadventures.testbootstrap.l0;

import java.util.Arrays;
import java.util.Iterator;
import java.util.List;
import java.util.Objects;

/**
 * Command-line options for an L0 test run (TF01 section 5.2, 6, 8.3).
 *
 * <pre>
 *   []                              -> seed 0, sabotage false
 *   ["--seed", "42"]                -> seed 42, sabotage false
 *   ["--sabotage", "always-pass"]   -> seed 0, sabotage true
 *   ["--nocapture"]                 -> ignored (forwarded by build runners)
 * </pre>
 */
public record RunOptions(long seed, boolean sabotage) {

  public static RunOptions defaults() {
    return new RunOptions(0L, false);
  }

  public static RunOptions parseArgs(String... args) {
    Objects.requireNonNull(args, "args must not be null");
    return parseArgs(Arrays.asList(args));
  }

  /**
   * Parses CLI flags, rejecting non-ASCII-digit seeds (including leading {@code +}),
   * out-of-range u64 seeds, unknown sabotage modes, and unknown flags.
   */
  public static RunOptions parseArgs(List<String> args) {
    Objects.requireNonNull(args, "args must not be null");
    long seed = 0L;
    boolean sabotage = false;
    Iterator<String> it = args.iterator();
    while (it.hasNext()) {
      String arg = it.next();
      if ("--seed".equals(arg)) {
        if (!it.hasNext()) {
          throw new IllegalArgumentException("--seed needs a value");
        }
        String value = it.next();
        if (value == null || !isAsciiDigits(value)) {
          throw new IllegalArgumentException("--seed needs a decimal u64, got \"" + value + "\"");
        }
        try {
          seed = Long.parseUnsignedLong(value);
        } catch (NumberFormatException e) {
          throw new IllegalArgumentException(
              "--seed \"" + value + "\" does not fit in a u64", e);
        }
      } else if ("--sabotage".equals(arg)) {
        if (!it.hasNext()) {
          throw new IllegalArgumentException("--sabotage needs the mode always-pass");
        }
        String mode = it.next();
        if (!"always-pass".equals(mode)) {
          throw new IllegalArgumentException("--sabotage needs the mode always-pass");
        }
        sabotage = true;
      } else if ("--nocapture".equals(arg)) {
        // Ignored for parity with build runners forwarding flags.
      } else {
        throw new IllegalArgumentException("unknown argument \"" + arg + "\"");
      }
    }
    return new RunOptions(seed, sabotage);
  }

  private static boolean isAsciiDigits(String s) {
    if (s.isEmpty()) {
      return false;
    }
    for (int i = 0; i < s.length(); i++) {
      char c = s.charAt(i);
      if (c < '0' || c > '9') {
        return false;
      }
    }
    return true;
  }
}
