//! Turning `upload .. asm` words into a validated BVM1 module.
//!
//! This is a thin spelling layer. Label resolution and encoding belong to
//! `board-vm-asm`, and the rules a module must obey belong to
//! `board_vm_ir::validate`. The one thing computed here is the module's
//! declared stack depth, using the IR's own `stack_effect`.

use std::collections::HashMap;

use board_vm_asm::{AsmError, Assembler, Label};
use board_vm_ir::features::{FeatureSet, CALL_FEATURES};
use board_vm_ir::*;

use crate::response::{clip, Failure};
use crate::{MAX_ASM_WORDS, MAX_MODULE_BYTES};

/// Capability names a client may `call:`. Each name is the IR constant's name
/// without `CAP_`, in lower case; a test reads the IR source and holds this
/// table to exactly that, so a capability added there cannot be missed here.
pub const CAPABILITY_NAMES: &[(&str, u16)] = &[
    ("gpio_open", CAP_GPIO_OPEN),
    ("gpio_write", CAP_GPIO_WRITE),
    ("gpio_read", CAP_GPIO_READ),
    ("gpio_close", CAP_GPIO_CLOSE),
    ("time_sleep_ms", CAP_TIME_SLEEP_MS),
    ("time_now_ms", CAP_TIME_NOW_MS),
    ("pwm_write", CAP_PWM_WRITE),
    ("adc_read", CAP_ADC_READ),
    ("dac_write_u12", CAP_DAC_WRITE_U12),
    ("i2c_open", CAP_I2C_OPEN),
    ("i2c_write_u8", CAP_I2C_WRITE_U8),
    ("i2c_read_u8", CAP_I2C_READ_U8),
    ("i2c_write", CAP_I2C_WRITE),
    ("i2c_read", CAP_I2C_READ),
    ("i2c_transfer", CAP_I2C_TRANSFER),
    ("spi_open", CAP_SPI_OPEN),
    ("spi_transfer", CAP_SPI_TRANSFER),
    ("uart_open", CAP_UART_OPEN),
    ("uart_write", CAP_UART_WRITE),
    ("uart_read", CAP_UART_READ),
    ("led_matrix_frame", CAP_LED_MATRIX_FRAME),
    ("can_open", CAP_CAN_OPEN),
    ("can_write", CAP_CAN_WRITE),
    ("can_read", CAP_CAN_READ),
    ("rtc_now", CAP_RTC_NOW),
    ("rtc_set", CAP_RTC_SET),
    ("watchdog_configure", CAP_WATCHDOG_CONFIGURE),
    ("watchdog_kick", CAP_WATCHDOG_KICK),
    ("storage_write", CAP_STORAGE_WRITE),
    ("storage_read", CAP_STORAGE_READ),
    ("storage_size", CAP_STORAGE_SIZE),
    ("network_tcp_open", CAP_NETWORK_TCP_OPEN),
    ("network_tcp_write", CAP_NETWORK_TCP_WRITE),
    ("network_tcp_read", CAP_NETWORK_TCP_READ),
    ("network_tcp_close", CAP_NETWORK_TCP_CLOSE),
    ("network_udp_open", CAP_NETWORK_UDP_OPEN),
    ("network_udp_write", CAP_NETWORK_UDP_WRITE),
    ("network_udp_read", CAP_NETWORK_UDP_READ),
    ("network_udp_close", CAP_NETWORK_UDP_CLOSE),
    ("network_wifi_associate", CAP_NETWORK_WIFI_ASSOCIATE),
    ("network_wifi_disconnect", CAP_NETWORK_WIFI_DISCONNECT),
    ("network_wifi_status", CAP_NETWORK_WIFI_STATUS),
    ("network_dns_resolve", CAP_NETWORK_DNS_RESOLVE),
    ("network_tcp_connected", CAP_NETWORK_TCP_CONNECTED),
    ("network_udp_available", CAP_NETWORK_UDP_AVAILABLE),
    ("network_dns_set_server", CAP_NETWORK_DNS_SET_SERVER),
    ("network_tcp_available", CAP_NETWORK_TCP_AVAILABLE),
    ("network_dns_query", CAP_NETWORK_DNS_QUERY),
    ("network_dns_response_ipv4", CAP_NETWORK_DNS_RESPONSE_IPV4),
    ("network_udp_write_bytes", CAP_NETWORK_UDP_WRITE_BYTES),
    ("network_udp_read_bytes", CAP_NETWORK_UDP_READ_BYTES),
    ("network_dns_exchange_udp", CAP_NETWORK_DNS_EXCHANGE_UDP),
    (
        "network_dns_exchange_udp_retry",
        CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY,
    ),
    (
        "network_dns_exchange_udp_fallback",
        CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK,
    ),
];

/// Structural validation accepts every capability and the largest stack. What
/// a particular board offers is the board's decision, made when it receives
/// the module.
const ANY_BOARD: FeatureSet = every_call_feature();

/// Every feature some call needs, read from the registry's call table, so a
/// new call cannot be left out.
const fn every_call_feature() -> FeatureSet {
    let mut set = FeatureSet::EMPTY;
    let mut next = 0;
    while next < CALL_FEATURES.len() {
        set = set.with(CALL_FEATURES[next].feature);
        next += 1;
    }
    set
}

fn fail(kind: &'static str, message: impl Into<String>) -> Failure {
    Failure::new("upload", kind, message)
}

/// Check a ready-made module (`upload .. hex`) before sending it.
pub fn check_module(module: &[u8]) -> Result<(), Failure> {
    check_size(module.len())?;
    let parsed =
        parse_module(module).map_err(|error| fail("invalid_module", format!("{error:?}")))?;
    validate(&parsed, ANY_BOARD, u8::MAX)
        .map_err(|error| fail("invalid_module", format!("{error:?}")))
}

fn check_size(length: usize) -> Result<(), Failure> {
    if length > MAX_MODULE_BYTES {
        return Err(fail(
            "module_too_large",
            format!("{length} bytes; the limit is {MAX_MODULE_BYTES}"),
        ));
    }
    Ok(())
}

/// Assemble words such as `push_u8:1 label:top call:gpio_write jump:top`.
pub fn assemble(words: &[&str]) -> Result<Vec<u8>, Failure> {
    assemble_declaring(words, None)
}

/// [`assemble`], declaring at least `stack` values in the module header.
///
/// `board-vm-asm` programs name their own stack bound, which may be larger
/// than the program needs. A host that wants the same bytes passes the same
/// number. Declaring less than the program needs is refused.
pub fn assemble_declaring(words: &[&str], stack: Option<u8>) -> Result<Vec<u8>, Failure> {
    if words.is_empty() {
        return Err(fail("bad_arguments", "asm needs at least one word"));
    }
    if words.len() > MAX_ASM_WORDS {
        return Err(fail(
            "too_many_words",
            format!("{} words; the limit is {MAX_ASM_WORDS}", words.len()),
        ));
    }
    let mut assembler = Assembler::new();
    // name -> (label, has it been bound?)
    let mut labels: HashMap<&str, (Label, bool)> = HashMap::new();
    let mut depth: i32 = 0;
    let mut deepest: i32 = 0;
    for word in words {
        let (name, operand) = match word.split_once(':') {
            Some((name, operand)) => (name, Some(operand)),
            None => (*word, None),
        };
        let effect = match name {
            "label" | "jump" | "jump_if_true" | "jump_if_false" => {
                let target = label_name(word, operand)?;
                let (label, bound) = labels
                    .entry(target)
                    .or_insert_with(|| (assembler.label(), false));
                let label = *label;
                match name {
                    "label" => {
                        if *bound {
                            return Err(fail("duplicate_label", clip(target)));
                        }
                        *bound = true;
                        assembler.bind(label);
                        (0, 0)
                    }
                    "jump" => {
                        assembler.jump(label);
                        stack_effect(Op::JumpS8(0))
                    }
                    "jump_if_true" => {
                        assembler.jump_if_true(label);
                        stack_effect(Op::JumpIfTrueS8(0))
                    }
                    _ => {
                        assembler.jump_if_false(label);
                        stack_effect(Op::JumpIfFalseS8(0))
                    }
                }
            }
            _ => {
                let op = plain_op(word, name, operand)?;
                assembler.op(op);
                stack_effect(op)
            }
        };
        depth += i32::from(effect.1) - i32::from(effect.0);
        deepest = deepest.max(depth);
    }
    let unbound = labels.iter().filter(|(_, (_, bound))| !bound);
    // The smallest name, so the message does not depend on hash order.
    if let Some(name) = unbound.map(|(name, _)| *name).min() {
        return Err(fail("unknown_label", clip(name)));
    }
    let max_stack = u8::try_from(deepest.max(1))
        .map_err(|_| fail("invalid_module", "the stack would exceed 255 values"))?;
    let max_stack = match stack {
        None => max_stack,
        Some(declared) if declared >= max_stack => declared,
        Some(declared) => {
            return Err(fail(
                "invalid_module",
                format!("the program needs a stack of {max_stack}, not {declared}"),
            ))
        }
    };
    let module =
        assembler
            .finish(max_stack, 0, ANY_BOARD, u8::MAX)
            .map_err(|error| match error {
                AsmError::BranchOutOfRange { distance, .. } => fail(
                    "branch_out_of_range",
                    format!("a jump spans {distance} bytes; the range is -128..127"),
                ),
                other => fail("invalid_module", format!("{other:?}")),
            })?;
    check_size(module.len())?;
    Ok(module)
}

fn label_name<'a>(word: &str, operand: Option<&'a str>) -> Result<&'a str, Failure> {
    operand
        .filter(|name| {
            (1..=32).contains(&name.len())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
        .ok_or_else(|| {
            fail(
                "bad_label",
                format!("{} needs a label name of a-z 0-9 _ (1..32)", clip(word)),
            )
        })
}

/// Parse a decimal operand of exactly the type the instruction takes.
fn number<T: std::str::FromStr>(word: &str, operand: Option<&str>) -> Result<T, Failure> {
    operand
        // `str::parse` would accept a leading `+`; the protocol does not.
        .filter(|text| !text.starts_with('+'))
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| {
            fail(
                "bad_number",
                format!("{} needs a decimal operand in range", clip(word)),
            )
        })
}

fn plain_op(word: &str, name: &str, operand: Option<&str>) -> Result<Op, Failure> {
    let op = match name {
        "push_u8" => return Ok(Op::PushU8(number(word, operand)?)),
        "push_u16" => return Ok(Op::PushU16(number(word, operand)?)),
        "push_u32" => return Ok(Op::PushU32(number(word, operand)?)),
        "push_i16" => return Ok(Op::PushI16(number(word, operand)?)),
        "local_get" => return Ok(Op::LocalGet(number(word, operand)?)),
        "local_set" => return Ok(Op::LocalSet(number(word, operand)?)),
        "call" => {
            let wanted = operand.unwrap_or("");
            let (_, id) = CAPABILITY_NAMES
                .iter()
                .find(|(name, _)| *name == wanted)
                .ok_or_else(|| fail("unknown_capability", clip(word)))?;
            // Every named id fits the one-byte call; the test below checks it.
            return Ok(Op::CallU8(*id as u8));
        }
        "halt" => Op::Halt,
        "nop" => Op::Nop,
        "dup" => Op::Dup,
        "drop" => Op::Drop,
        "swap" => Op::Swap,
        "over" => Op::Over,
        "return_top" => Op::ReturnTop,
        "push_false" => Op::PushFalse,
        "push_true" => Op::PushTrue,
        "add_u32" => Op::AddU32,
        "sub_u32" => Op::SubU32,
        "mul_u32" => Op::MulU32,
        "and_u32" => Op::AndU32,
        "or_u32" => Op::OrU32,
        "xor_u32" => Op::XorU32,
        "shl_u32" => Op::ShlU32,
        "shr_u32" => Op::ShrU32,
        "eq_u32" => Op::EqU32,
        "lt_u32" => Op::LtU32,
        "nez_u32" => Op::NezU32,
        "bool_to_u32" => Op::BoolToU32,
        _ => return Err(fail("unknown_op", clip(word))),
    };
    if operand.is_some() {
        return Err(fail(
            "bad_arguments",
            format!("{} takes no operand", clip(word)),
        ));
    }
    Ok(op)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Control: build `ANY_BOARD` from the blink set alone.
    #[test]
    fn structural_validation_admits_every_call() {
        for call in CALL_FEATURES {
            assert!(ANY_BOARD.supports_call(call.id), "{}", call.name);
        }
        for (name, id) in CAPABILITY_NAMES {
            assert!(ANY_BOARD.supports_call(*id), "{name}");
        }
    }

    fn words(text: &str) -> Result<Vec<u8>, Failure> {
        assemble(&text.split_whitespace().collect::<Vec<_>>())
    }

    fn kind(text: &str) -> &'static str {
        words(text).unwrap_err().kind
    }

    fn code(module: &[u8]) -> Vec<Op> {
        let code = parse_module(module).unwrap().code;
        let mut ip = 0;
        let mut ops = Vec::new();
        while ip < code.len() {
            let (op, next) = decode_next(code, ip).unwrap();
            ops.push(op);
            ip = next;
        }
        ops
    }

    #[test]
    fn capability_table_matches_every_ir_constant() {
        let source = include_str!("../../board-vm-ir/src/lib.rs");
        let mut declared = Vec::new();
        for line in source.lines() {
            let Some(rest) = line.strip_prefix("pub const CAP_") else {
                continue;
            };
            let (name, value) = rest.split_once(": u16 = 0x").unwrap();
            let id = u16::from_str_radix(value.trim_end_matches(';'), 16).unwrap();
            declared.push((name.to_ascii_lowercase(), id));
        }
        let ours: Vec<(String, u16)> = CAPABILITY_NAMES
            .iter()
            .map(|(name, id)| ((*name).to_owned(), *id))
            .collect();
        // The IR does not declare them in numeric order.
        declared.sort_by_key(|(_, id)| *id);
        let mut sorted = ours.clone();
        sorted.sort_by_key(|(_, id)| *id);
        assert_eq!(sorted, declared);
        assert!(ours.iter().all(|(_, id)| *id <= 0xFF));
    }

    #[test]
    fn every_word_assembles_to_its_instruction() {
        let module = words(
            "push_u8:1 push_u16:2 add_u32 push_u32:3 sub_u32 push_i16:-4 drop \
             push_false drop push_true bool_to_u32 mul_u32 dup and_u32 dup or_u32 \
             dup xor_u32 dup shl_u32 dup shr_u32 dup eq_u32 drop push_u8:1 push_u8:2 \
             swap over lt_u32 drop nez_u32 local_set:0 local_get:0 nop \
             call:gpio_close halt local_get:0 return_top",
        )
        .unwrap();
        let ops = code(&module);
        assert_eq!(ops.len(), 39);
        assert_eq!(ops[0], Op::PushU8(1));
        assert_eq!(ops[5], Op::PushI16(-4));
        assert_eq!(ops[35], Op::CallU8(CAP_GPIO_CLOSE as u8));
    }

    #[test]
    fn labels_resolve_forwards_and_backwards_and_set_max_stack() {
        let module = words(
            "push_false jump_if_false:end label:top push_true jump_if_true:top \
             jump:top label:end halt",
        )
        .unwrap();
        assert_eq!(parse_module(&module).unwrap().max_stack, 1);
        assert_eq!(code(&module)[1], Op::JumpIfFalseS8(5));
        let deep = words("push_u8:1 push_u8:2 push_u8:3 halt").unwrap();
        assert_eq!(parse_module(&deep).unwrap().max_stack, 3);
    }

    #[test]
    fn each_mistake_has_its_own_kind() {
        assert_eq!(kind(""), "bad_arguments");
        assert_eq!(kind("push_u9:1"), "unknown_op");
        assert_eq!(kind("halt:1"), "bad_arguments");
        assert_eq!(kind("push_u8"), "bad_number");
        assert_eq!(kind("push_u8:256"), "bad_number");
        assert_eq!(kind("push_u8:+1"), "bad_number");
        assert_eq!(kind("call:fly"), "unknown_capability");
        assert_eq!(kind("call"), "unknown_capability");
        assert_eq!(kind("jump:Top"), "bad_label");
        assert_eq!(kind("label"), "bad_label");
        assert_eq!(kind("jump:nowhere"), "unknown_label");
        assert_eq!(kind("label:a label:a"), "duplicate_label");
        assert_eq!(kind("drop"), "invalid_module");
        assert_eq!(kind("local_get:8"), "invalid_module");
        let far = format!("jump:end {} label:end halt", "nop ".repeat(128));
        assert_eq!(kind(&far), "branch_out_of_range");
    }

    #[test]
    fn size_and_word_limits_are_exact() {
        assert_eq!(kind(&"nop ".repeat(257)), "too_many_words");
        assert!(words(&"nop ".repeat(256)).is_ok());
        assert_eq!(kind(&"dup ".repeat(256)), "invalid_module");
        assert_eq!(kind(&"push_u8:1 ".repeat(256)), "invalid_module");
        // 102 five-byte pushes, each dropped: 102 * 6 = 612 bytes.
        assert_eq!(kind(&"push_u32:1 drop ".repeat(102)), "module_too_large");
        // A module of exactly the limit: 11 bytes of framing around the code.
        let fits = |nops: usize| {
            let mut all = ["push_u32:1", "drop"].repeat(70);
            all.extend(std::iter::repeat_n("nop", nops));
            assemble(&all)
        };
        let base = fits(0).unwrap().len();
        let room = MAX_MODULE_BYTES - base;
        assert_eq!(fits(room).unwrap().len(), MAX_MODULE_BYTES);
        assert_eq!(fits(room + 1).unwrap_err().kind, "module_too_large");
    }

    #[test]
    fn ready_made_modules_are_parsed_and_validated() {
        let good = words("halt").unwrap();
        assert_eq!(check_module(&good), Ok(()));
        assert_eq!(check_module(b"BVM1").unwrap_err().kind, "invalid_module");
        let mut bad = good.clone();
        *bad.iter_mut().rev().nth(1).unwrap() = 0xEE;
        assert_eq!(check_module(&bad).unwrap_err().kind, "invalid_module");
        assert_eq!(
            check_module(&[0; MAX_MODULE_BYTES + 1]).unwrap_err().kind,
            "module_too_large"
        );
    }
}
