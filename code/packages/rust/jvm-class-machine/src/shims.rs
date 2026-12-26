//! The library members the machine knows (LANG110 SM25 to SM27).
//!
//! A call or field access outside these tables is `Unmodelled` at load. There
//! is no catch-all and no default result.
//!
//! Not modelled yet, on purpose:
//!
//! * `java/math/*`: the float-digit writers need arbitrary-precision decimals.
//! * `Math.sin`, `cos`, `tan`, `atan`, `exp`, `log`, `pow`: Java allows these a
//!   unit in the last place of error, so the host's `libm` is not evidence.
//! * `env/BasicRuntime` input (`readLine`, `readLong`, `inputMore`).
//!
//! **Line endings.** The `println` helper calls `System.out.println`, which ends
//! a line with the platform separator: `\r\n` on Windows. The shim models the
//! Unix `\n` only, as the conformance columns' expected bytes do. What the
//! real `java` column would print on Windows is out of scope for this machine.

use crate::types::{PRINT_STREAM, RUNTIME_EXCEPTION, STRING};

/// What a shim row models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShimSource {
    /// A class of the Java platform, as documented for this release.
    Jdk(&'static str),
    /// A helper compiled from a repository source file, pinned by digest
    /// (SM26a). The path is relative to this crate.
    Helper { path: &'static str, sha256: &'static str },
}

/// One row of the shim table.
#[derive(Debug, Clone, Copy)]
pub struct ShimRow {
    pub owner: &'static str,
    pub name: &'static str,
    pub descriptor: &'static str,
    pub semantics: &'static str,
    pub source: ShimSource,
}

/// The behaviour behind a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shim {
    SystemOut,
    SystemErr,
    Tape,
    PrintLong,
    Write,
    Flush,
    Charat,
    CompareTo,
    Concat,
    Equals,
    GetBytes,
    Length,
    Substring,
    IntegerSignum,
    IntegerValueOf,
    IntValue,
    Abs,
    Floor,
    Sqrt,
    FloorDiv,
    FloorMod,
    RawLongBits,
    ExceptionInit,
    Println,
    Putchar,
    Getchar,
}

/// How a member is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Field,
    Static,
    Virtual,
    Special,
}

const JDK: ShimSource = ShimSource::Jdk("JDK 21");
const BASIC: ShimSource = ShimSource::Helper {
    path: "helpers/env/BasicRuntime.java",
    sha256: "25e869b604fe4d37df5f512c221ec7fac1691376b30ef14e7633ce230aae1f7d",
};
const BF: ShimSource = ShimSource::Helper {
    path: "helpers/env/BFRuntime.java",
    sha256: "896aab1e7a243a9269c6c5c8a954c154bd6d1c4ea2ac8835ac48f1cc944e2932",
};

macro_rules! rows {
    ($($shim:ident $access:ident $owner:expr, $name:literal $descriptor:literal $source:ident: $semantics:literal;)*) => {
        const TABLE: &[(Shim, Access, ShimRow)] = &[$((
            Shim::$shim,
            Access::$access,
            ShimRow { owner: $owner, name: $name, descriptor: $descriptor, semantics: $semantics, source: $source },
        )),*];
    };
}

rows! {
    SystemOut Field "java/lang/System", "out" "Ljava/io/PrintStream;" JDK: "standard output";
    SystemErr Field "java/lang/System", "err" "Ljava/io/PrintStream;" JDK: "standard error";
    Tape Field "env/BFRuntime", "__tape" "[B" BF: "one 30000-byte array, zero at start";
    PrintLong Virtual PRINT_STREAM, "print" "(J)V" JDK: "signed decimal in ASCII, no newline";
    Write Virtual PRINT_STREAM, "write" "([BII)V" JDK: "len raw bytes from off; IndexOutOfBoundsException if the range is outside the array";
    Flush Virtual PRINT_STREAM, "flush" "()V" JDK: "no effect: the machine does not buffer";
    Charat Virtual STRING, "charAt" "(I)C" JDK: "the UTF-16 code unit; StringIndexOutOfBoundsException outside 0..length-1";
    CompareTo Virtual STRING, "compareTo" "(Ljava/lang/String;)I" JDK: "difference of the first unequal units, else of the lengths";
    Concat Virtual STRING, "concat" "(Ljava/lang/String;)Ljava/lang/String;" JDK: "this then the argument; NullPointerException on null";
    Equals Virtual STRING, "equals" "(Ljava/lang/Object;)Z" JDK: "1 if the argument is a String with the same units, else 0";
    GetBytes Virtual STRING, "getBytes" "(Ljava/lang/String;)[B" JDK: "ISO-8859-1 only (else unmodelled at run); a unit above 255 is one '?'";
    Length Virtual STRING, "length" "()I" JDK: "number of UTF-16 code units";
    Substring Virtual STRING, "substring" "(II)Ljava/lang/String;" JDK: "units [begin, end); StringIndexOutOfBoundsException if not 0<=begin<=end<=length";
    IntegerSignum Static "java/lang/Integer", "signum" "(I)I" JDK: "-1, 0 or 1";
    IntegerValueOf Static "java/lang/Integer", "valueOf" "(I)Ljava/lang/Integer;" JDK: "a boxed int; identity is not modelled";
    IntValue Virtual "java/lang/Integer", "intValue" "()I" JDK: "the boxed int";
    Abs Static "java/lang/Math", "abs" "(D)D" JDK: "clears the sign bit";
    Floor Static "java/lang/Math", "floor" "(D)D" JDK: "IEEE round toward negative infinity; keeps NaN, infinities and -0.0";
    Sqrt Static "java/lang/Math", "sqrt" "(D)D" JDK: "IEEE 754 squareRoot";
    FloorDiv Static "java/lang/Math", "floorDiv" "(JJ)J" JDK: "quotient toward negative infinity; MIN/-1 is MIN; ArithmeticException on 0";
    FloorMod Static "java/lang/Math", "floorMod" "(JJ)J" JDK: "remainder with the divisor's sign; ArithmeticException on 0";
    RawLongBits Static "java/lang/Double", "doubleToRawLongBits" "(D)J" JDK: "the IEEE bits, NaN payload kept";
    ExceptionInit Special RUNTIME_EXCEPTION, "<init>" "(Ljava/lang/String;)V" JDK: "stores the message";
    Println Static "env/BasicRuntime", "println" "(J)V" BASIC: "signed decimal then one 0x0A byte (Unix println)";
    Putchar Static "env/BFRuntime", "putchar" "(I)V" BF: "the low byte of the argument";
    Getchar Static "env/BFRuntime", "getchar" "()I" BF: "the next input byte 0..255, or 0 at end of input or on a read error";
}

/// The committed table, for review and for the digest test.
pub fn shim_rows() -> Vec<ShimRow> {
    TABLE.iter().map(|(_, _, row)| *row).collect()
}

/// The row for a member reached this way, if there is one.
pub(crate) fn lookup(access: Access, owner: &str, name: &str, descriptor: &str) -> Option<Shim> {
    TABLE
        .iter()
        .find(|(_, a, r)| *a == access && r.owner == owner && r.name == name && r.descriptor == descriptor)
        .map(|(shim, _, _)| *shim)
}

/// The only classes `new` may name: those with a constructor row.
pub(crate) fn constructible(class: &str) -> bool {
    class == RUNTIME_EXCEPTION
}
