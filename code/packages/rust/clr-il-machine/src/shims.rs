//! The library surface (LANG110 SM25): every external method the artifact may
//! call, with its exact signature. The semantics live in `interp::shim`.
//!
//! A call that does not match a row, in owner, name, static/instance, return
//! type and parameter types, is `Unmodelled` at load. There is no catch-all.
//!
//! Host dependence, stated: `Math.Sin/Cos/Tan/Atan/Log/Exp/Pow` use the host's
//! libm, as CoreCLR does on the same host; their last bit is not pinned.

use crate::ast::{Class, Ty};

macro_rules! shims {
    ($($variant:ident : $text:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Shim { $($variant),* }

        /// `(variant, signature)`; the signature is
        /// `[instance ]ret owner::name(params)` in this module's short spelling.
        pub(crate) const SHIMS: &[(Shim, &str)] = &[$((Shim::$variant, $text)),*];
    };
}

shims! {
    ConsoleGetOut: "class:TextWriter System.Console::get_Out()",
    ConsoleGetError: "class:TextWriter System.Console::get_Error()",
    ConsoleGetIn: "class:TextReader System.Console::get_In()",
    ConsoleOpenStdout: "class:Stream System.Console::OpenStandardOutput()",
    ConsoleSetInputEncoding: "void System.Console::set_InputEncoding(class:Encoding)",
    ConsoleWriteI64: "void System.Console::Write(int64)",
    ConsoleWriteLineI32: "void System.Console::WriteLine(int32)",
    ConsoleWriteLineI64: "void System.Console::WriteLine(int64)",
    ConsoleRead: "int32 System.Console::Read()",
    ConsoleReadLine: "string System.Console::ReadLine()",
    ReaderPeek: "instance int32 System.IO.TextReader::Peek()",
    WriterFlush: "instance void System.IO.TextWriter::Flush()",
    WriterWriteString: "instance void System.IO.TextWriter::Write(string)",
    WriterWriteI32: "instance void System.IO.TextWriter::Write(int32)",
    StreamWrite: "instance void System.IO.Stream::Write(uint8[],int32,int32)",
    StreamFlush: "instance void System.IO.Stream::Flush()",
    StringLength: "instance int32 System.String::get_Length()",
    StringChars: "instance char System.String::get_Chars(int32)",
    StringSubstring1: "instance string System.String::Substring(int32)",
    StringSubstring2: "instance string System.String::Substring(int32,int32)",
    StringIndexOf: "instance int32 System.String::IndexOf(char)",
    StringRemove: "instance string System.String::Remove(int32,int32)",
    StringTrimStart: "instance string System.String::TrimStart(char)",
    StringTrimEnd: "instance string System.String::TrimEnd(char)",
    StringConcat: "string System.String::Concat(string,string)",
    StringEquals: "bool System.String::Equals(string,string)",
    StringCompareOrdinal: "int32 System.String::CompareOrdinal(string,string)",
    CharToString: "string System.Char::ToString(char)",
    DoubleToString: "instance string System.Double::ToString(string,class:FormatProvider)",
    InvariantCulture: "class:CultureInfo System.Globalization.CultureInfo::get_InvariantCulture()",
    Latin1: "class:Encoding System.Text.Encoding::get_Latin1()",
    Int32Parse: "int32 System.Int32::Parse(string,class:FormatProvider)",
    Int64Parse: "int64 System.Int64::Parse(string,class:FormatProvider)",
    Int32TryParse: "bool System.Int32::TryParse(string,int32&)",
    Int64TryParse: "bool System.Int64::TryParse(string,int64&)",
    DoubleToBits: "int64 System.BitConverter::DoubleToInt64Bits(float64)",
    MathSign: "int32 System.Math::Sign(int32)",
    MathFloor: "float64 System.Math::Floor(float64)",
    MathAbs: "float64 System.Math::Abs(float64)",
    MathSqrt: "float64 System.Math::Sqrt(float64)",
    MathSin: "float64 System.Math::Sin(float64)",
    MathCos: "float64 System.Math::Cos(float64)",
    MathTan: "float64 System.Math::Tan(float64)",
    MathAtan: "float64 System.Math::Atan(float64)",
    MathLog: "float64 System.Math::Log(float64)",
    MathExp: "float64 System.Math::Exp(float64)",
    MathPow: "float64 System.Math::Pow(float64,float64)",
}

/// Every modelled library signature, for reports and tests.
pub fn shim_names() -> impl Iterator<Item = &'static str> {
    SHIMS.iter().map(|(_, text)| *text)
}

/// The short spelling of a type used in the table.
pub(crate) fn spell(ty: &Ty) -> String {
    match ty {
        Ty::Void => "void".into(),
        Ty::Bool => "bool".into(),
        Ty::Char => "char".into(),
        Ty::UInt8 => "uint8".into(),
        Ty::Int32 => "int32".into(),
        Ty::Int64 => "int64".into(),
        Ty::Float32 => "float32".into(),
        Ty::Float64 => "float64".into(),
        Ty::String => "string".into(),
        Ty::Object => "object".into(),
        Ty::Array(e) => format!("{}[]", spell(e)),
        Ty::ByRef(e) => format!("{}&", spell(e)),
        Ty::Class(Class::TextWriter) => "class:TextWriter".into(),
        Ty::Class(Class::TextReader) => "class:TextReader".into(),
        Ty::Class(Class::Stream) => "class:Stream".into(),
        Ty::Class(Class::CultureInfo) => "class:CultureInfo".into(),
        Ty::Class(Class::FormatProvider) => "class:FormatProvider".into(),
        Ty::Class(Class::Encoding) => "class:Encoding".into(),
        Ty::Class(Class::Exception) => "class:Exception".into(),
    }
}
