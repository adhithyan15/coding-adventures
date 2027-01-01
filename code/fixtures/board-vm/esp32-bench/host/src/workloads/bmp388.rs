//! One forced BMP388 conversion on logical bus 0. The port chooses physical
//! pins. Every pointer write ends with STOP (BMP388 data sheet, section 5.2).
//! The 21 calibration bytes come from this part, never from the fixture.
use super::call;
use board_vm_asm::{AsmError, Assembler};
use board_vm_ir::{
    parse_module, validate, Feature, FeatureSet, Op::*, CAP_I2C_OPEN, CAP_I2C_READ_U8,
    CAP_I2C_WRITE, CAP_I2C_WRITE_U8, CAP_TIME_SLEEP_MS, MODULE_MAGIC, MODULE_VERSION,
};

const ADDR: u8 = 0x76;
const CONFIG: [u8; 6] = [0x1b, 0, 0x1c, 0, 0x1b, 0x13];
const BUS: u8 = 0;
const RAW: u8 = 1;
const DT: u8 = 2;
const SLOPE: u8 = 3;
const T: u8 = 4;
const SQUARE: u8 = 5;
const CUBE: u8 = 6;
const SENS: u8 = 7;
// DT and SLOPE die before pressure and curvature are computed.
const P: u8 = DT;
const CURVE: u8 = SLOPE;

fn read(a: &mut Assembler, reg: u8, n: u8, signed: bool) {
    for i in 0..n {
        a.op(LocalGet(BUS))
            .op(PushU8(ADDR))
            .op(PushU8(reg + i))
            .op(call(CAP_I2C_WRITE_U8))
            .op(LocalGet(BUS))
            .op(PushU8(ADDR))
            .op(call(CAP_I2C_READ_U8));
        if i != 0 {
            a.op(PushU8(i * 8)).op(ShlU32).op(OrU32);
        }
    }
    if signed {
        bias(a, 8 * n - 1);
    }
}
// Sign-extend low (bit+1) bits without a signed shift opcode.
fn bias(a: &mut Assembler, bit: u8) {
    a.op(PushU32(1 << bit))
        .op(XorU32)
        .op(PushU32(1 << bit))
        .op(SubU32);
}
fn require(a: &mut Assembler) {
    let ok = a.label();
    a.jump_if_true(ok).op(PushU32(0)).op(ReturnTop).bind(ok);
}

macro_rules! emit {
    ($a:ident, u8reg($r:literal)) => {
        read(&mut $a, $r, 1, false)
    };
    ($a:ident, u16reg($r:literal)) => {
        read(&mut $a, $r, 2, false)
    };
    ($a:ident, u24reg($r:literal)) => {
        read(&mut $a, $r, 3, false)
    };
    ($a:ident, i8reg($r:literal)) => {
        read(&mut $a, $r, 1, true)
    };
    ($a:ident, i16reg($r:literal)) => {
        read(&mut $a, $r, 2, true)
    };
    ($a:ident, sar($n:literal)) => {{
        $a.op(PushU8($n)).op(ShrU32);
        bias(&mut $a, 31 - $n);
    }};
    ($a:ident, require) => {
        require(&mut $a)
    };
    ($a:ident, $op:expr) => {{
        $a.op($op);
    }};
}
macro_rules! ops {
    ($a:ident; $($op:ident $(($arg:tt))?),+ $(,)?) => {$(emit!($a,$op $(($arg))?);)+};
}

pub fn sensor_loop() -> Result<Vec<u8>, AsmError> {
    sensor_edit(10)
}

pub fn sensor_edit(delay_ms: u8) -> Result<Vec<u8>, AsmError> {
    let mut a = Assembler::new();
    a.op(PushU8(0)).op(call(CAP_I2C_OPEN)).op(LocalSet(BUS));
    ops!(a;u8reg(0),PushU8(0x50),EqU32,require);
    for offset in [0, 2, 4] {
        a.op(LocalGet(BUS))
            .op(PushU8(ADDR))
            .op(PushBytes { offset, len: 2 })
            .op(call(CAP_I2C_WRITE));
    }
    a.op(PushU8(delay_ms)).op(call(CAP_TIME_SLEEP_MS));
    ops!(a;u8reg(3),PushU8(0x60),AndU32,PushU8(0x60),EqU32,require);
    ops!(a;u24reg(4),LocalSet(RAW),u24reg(7),u16reg(0x31),PushU8(8),ShlU32,SubU32,LocalSet(DT));
    ops!(a;u16reg(0x33),LocalSet(SLOPE),LocalGet(SLOPE),NezU32,require,LocalGet(SLOPE),PushU16(65535),LtU32,require);
    // Temperature Q8. Split the first product at bit 12.
    ops!(a;LocalGet(DT),sar(12),LocalGet(SLOPE),MulU32,sar(6),
        LocalGet(DT),PushU16(4095),AndU32,LocalGet(SLOPE),MulU32,sar(18),AddU32,
        LocalGet(DT),sar(9),Dup,MulU32,sar(8),i8reg(0x35),MulU32,sar(10),AddU32,
        PushU8(8),AddU32,sar(4),LocalSet(T));
    ops!(a;LocalGet(T),PushU16(10240),AddU32,PushU16(32001),LtU32,require);
    ops!(a;LocalGet(T),Dup,MulU32,sar(12),LocalSet(SQUARE),
        LocalGet(SQUARE),sar(2),LocalGet(T),MulU32,sar(10),LocalSet(CUBE));
    // Sensitivity Q8, offset Q4.
    ops!(a;i16reg(0x36),PushU16(16384),SubU32,PushU8(8),ShlU32,
        i16reg(0x38),PushU16(16384),SubU32,LocalGet(T),MulU32,sar(9),AddU32,
        i8reg(0x3a),LocalGet(SQUARE),MulU32,sar(8),AddU32,
        i8reg(0x3b),LocalGet(CUBE),MulU32,sar(9),AddU32,LocalSet(SENS));
    ops!(a;u16reg(0x3c),PushU8(7),ShlU32,
        u16reg(0x3e),LocalGet(T),MulU32,sar(10),AddU32,
        i8reg(0x40),LocalGet(SQUARE),MulU32,sar(8),AddU32,
        i8reg(0x41),LocalGet(CUBE),MulU32,sar(11),AddU32);
    // High and cross terms of the 24-bit product.
    ops!(a;LocalGet(SENS),sar(12),LocalGet(RAW),PushU8(12),ShrU32,MulU32,AddU32,
        LocalGet(SENS),sar(12),LocalGet(RAW),PushU16(4095),AndU32,MulU32,
        LocalGet(SENS),PushU16(4095),AndU32,LocalGet(RAW),PushU8(12),ShrU32,MulU32,
        AddU32,sar(12),AddU32,LocalSet(P));
    ops!(a;i16reg(0x42),i8reg(0x44),LocalGet(T),MulU32,sar(8),AddU32,
        i8reg(0x45),LocalGet(RAW),MulU32,sar(17),AddU32,LocalSet(CURVE));
    ops!(a;LocalGet(P),LocalGet(RAW),PushU8(9),ShrU32,Dup,MulU32,sar(15),LocalGet(CURVE),
        MulU32,sar(11),AddU32,PushU8(8),AddU32,sar(4),LocalSet(P));
    ops!(a;LocalGet(P),PushU16(30000),SubU32,PushU32(95001),LtU32,require,
        LocalGet(P),PushU8(14),ShlU32,LocalGet(T),PushU8(100),MulU32,PushU8(128),
        AddU32,sar(8),PushU16(4000),AddU32,OrU32,ReturnTop);
    // Assembler::finish currently writes an empty pool. Encode this module's
    // two-byte ULEB length and six immutable configuration bytes explicitly.
    let code = a.assemble_code()?;
    assert!((128..16384).contains(&code.len()));
    let mut bytes = MODULE_MAGIC.to_vec();
    bytes.extend([
        MODULE_VERSION,
        0,
        8,
        0,
        (code.len() as u8) | 128,
        (code.len() >> 7) as u8,
    ]);
    bytes.extend(code);
    bytes.push(CONFIG.len() as u8);
    bytes.extend(CONFIG);
    let module = parse_module(&bytes).map_err(AsmError::Module)?;
    validate(&module, FeatureSet::blink_mvp().with(Feature::I2c), 16)
        .map_err(AsmError::Validate)?;
    Ok(bytes)
}
