use board_vm_host::{
    write_gpio_write_module, GpioWriteProgram, HostError, GPIO_MODE_OUTPUT, GPIO_WRITE_MODULE_LEN,
};
use board_vm_ir::{
    decode_next, parse_module, validate, CapabilitySet, ModuleError, Op, ValidateError,
    CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_WRITE,
};

const GPIO_WRITE_MAX_STACK: u8 = 3;
const GPIO_OPEN: u8 = CAP_GPIO_OPEN as u8;
const GPIO_WRITE: u8 = CAP_GPIO_WRITE as u8;
const GPIO_CLOSE: u8 = CAP_GPIO_CLOSE as u8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeGpioLevel {
    Low,
    High,
}

/// A finite GPIO output write admitted from exact canonical BVM1 bytes.
///
/// Pin numbers are logical operands. A target must independently check that
/// the pin exists, supports output, and is available before lowering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeGpioWrite {
    pin: u8,
    level: NativeGpioLevel,
}

impl NativeGpioWrite {
    pub const fn pin(self) -> u8 {
        self.pin
    }

    pub const fn level(self) -> NativeGpioLevel {
        self.level
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeGpioAdmissionError {
    MalformedModule(ModuleError),
    InvalidModule(ValidateError),
    UnsupportedEncoding,
    Rebuild(HostError),
}

/// Admit exactly the HIGH and LOW modules emitted by `write_gpio_write_module`.
///
/// The IR validator checks the module, and the decoded instruction shape limits
/// effects to opening one output, performing one literal write, and closing it
/// at the end of the code. Rebuilding pins the accepted encoding, including its
/// flags, stack declaration, and empty constant pool.
pub fn admit_native_gpio_write(bytes: &[u8]) -> Result<NativeGpioWrite, NativeGpioAdmissionError> {
    use NativeGpioAdmissionError as Error;

    let module = parse_module(bytes).map_err(Error::MalformedModule)?;
    if bytes.len() != GPIO_WRITE_MODULE_LEN {
        return Err(Error::UnsupportedEncoding);
    }
    let capabilities = CapabilitySet {
        gpio_digital: true,
        ..CapabilitySet::empty()
    };
    validate(&module, capabilities, GPIO_WRITE_MAX_STACK).map_err(Error::InvalidModule)?;

    let mut instructions = [Op::Halt; 7];
    let mut offset = 0;
    for instruction in &mut instructions {
        (*instruction, offset) = decode_next(module.code, offset)
            .map_err(|error| Error::InvalidModule(ValidateError::Decode(error)))?;
    }
    let [Op::PushU8(pin), Op::PushU8(GPIO_MODE_OUTPUT), Op::CallU8(GPIO_OPEN), Op::Dup, level, Op::CallU8(GPIO_WRITE), Op::CallU8(GPIO_CLOSE)] =
        instructions
    else {
        return Err(Error::UnsupportedEncoding);
    };
    if offset != module.code.len() {
        return Err(Error::UnsupportedEncoding);
    }
    let (level, program) = match level {
        Op::PushFalse => (NativeGpioLevel::Low, GpioWriteProgram::low(pin)),
        Op::PushTrue => (NativeGpioLevel::High, GpioWriteProgram::high(pin)),
        _ => return Err(Error::UnsupportedEncoding),
    };

    let mut canonical = [0; GPIO_WRITE_MODULE_LEN];
    let len = write_gpio_write_module(program, &mut canonical).map_err(Error::Rebuild)?;
    if bytes != &canonical[..len] {
        return Err(Error::UnsupportedEncoding);
    }
    Ok(NativeGpioWrite { pin, level })
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_vm_host::{write_blink_module, BlinkProgram, BLINK_MODULE_LEN};

    // Independent BVM1 layout: header, 12 bytes of code, empty constant pool.
    // Only the pin operand at 10 and the Boolean opcode at 16 are variable.
    const HIGH: [u8; 22] = [
        0x42, 0x56, 0x4D, 0x31, 0x01, 0x00, 0x03, 0x00, 0x0C, // header and code length
        0x12, 0x0D, 0x12, 0x01, 0x40, 0x01, 0x20, 0x11, 0x40, 0x02, 0x40, 0x04, // code
        0x00, // constant pool length
    ];
    const PIN_OFFSET: usize = 10;
    const LEVEL_OFFSET: usize = 16;

    #[test]
    fn admits_the_full_canonical_pin_and_level_domain() {
        for pin in u8::MIN..=u8::MAX {
            for (opcode, level, program) in [
                (0x10, NativeGpioLevel::Low, GpioWriteProgram::low(pin)),
                (0x11, NativeGpioLevel::High, GpioWriteProgram::high(pin)),
            ] {
                let mut expected = HIGH;
                expected[PIN_OFFSET] = pin;
                expected[LEVEL_OFFSET] = opcode;

                let mut generated = [0; GPIO_WRITE_MODULE_LEN];
                assert_eq!(
                    write_gpio_write_module(program, &mut generated),
                    Ok(expected.len())
                );
                assert_eq!(generated, expected);
                let admitted = admit_native_gpio_write(&expected).unwrap();
                assert_eq!((admitted.pin(), admitted.level()), (pin, level));
            }
        }
    }

    #[test]
    fn every_single_byte_mutation_changes_only_the_pin_or_level_or_is_refused() {
        for (original_opcode, original_level) in
            [(0x10, NativeGpioLevel::Low), (0x11, NativeGpioLevel::High)]
        {
            let mut original = HIGH;
            original[LEVEL_OFFSET] = original_opcode;
            let mut admitted = 0;
            let mut refused = 0;
            for (offset, original_byte) in original.into_iter().enumerate() {
                for replacement in u8::MIN..=u8::MAX {
                    if replacement == original_byte {
                        continue;
                    }
                    let mut changed = original;
                    changed[offset] = replacement;
                    let expected = match (offset, replacement) {
                        (PIN_OFFSET, pin) => Some((pin, original_level)),
                        (LEVEL_OFFSET, 0x10) => Some((13, NativeGpioLevel::Low)),
                        (LEVEL_OFFSET, 0x11) => Some((13, NativeGpioLevel::High)),
                        _ => None,
                    };
                    let result = admit_native_gpio_write(&changed);
                    match expected {
                        Some(effect) => {
                            let actual = result.unwrap_or_else(|error| {
                                panic!("mutation {offset} -> {replacement:#04x}: {error:?}")
                            });
                            assert_eq!((actual.pin(), actual.level()), effect);
                            admitted += 1;
                        }
                        None => {
                            assert!(
                                result.is_err(),
                                "mutation {offset} -> {replacement:#04x}: {result:?}"
                            );
                            refused += 1;
                        }
                    }
                }
            }
            assert_eq!((admitted, refused), (256, 5354));
        }
    }

    #[test]
    fn rejects_truncated_extended_and_valid_noncanonical_modules() {
        use NativeGpioAdmissionError as Error;

        for len in 0..HIGH.len() {
            assert!(matches!(
                admit_native_gpio_write(&HIGH[..len]),
                Err(Error::MalformedModule(_))
            ));
        }

        let mut trailing = [0; 23];
        trailing[..22].copy_from_slice(&HIGH);
        assert_eq!(
            admit_native_gpio_write(&trailing),
            Err(Error::MalformedModule(ModuleError::TrailingBytes))
        );

        // A non-minimal ULEB encodes the same 12-byte code length.
        let mut wide_length = [0; 23];
        wide_length[..8].copy_from_slice(&HIGH[..8]);
        wide_length[8..10].copy_from_slice(&[0x8C, 0x00]);
        wide_length[10..].copy_from_slice(&HIGH[9..]);
        assert_eq!(parse_module(&wide_length), parse_module(&HIGH));
        assert_eq!(
            admit_native_gpio_write(&wide_length),
            Err(Error::UnsupportedEncoding)
        );

        let mut event_flag = HIGH;
        event_flag[5] = 0x02;
        assert!(validate(
            &parse_module(&event_flag).unwrap(),
            CapabilitySet::blink_mvp(),
            3
        )
        .is_ok());
        assert_eq!(
            admit_native_gpio_write(&event_flag),
            Err(Error::UnsupportedEncoding)
        );

        let mut blink = [0; BLINK_MODULE_LEN];
        let len = write_blink_module(BlinkProgram::onboard_led(), &mut blink).unwrap();
        assert_eq!(
            admit_native_gpio_write(&blink[..len]),
            Err(Error::UnsupportedEncoding)
        );
    }
}
