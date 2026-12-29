#![allow(non_snake_case)]

#[macro_use]
mod net;

use std::ffi::{c_char, c_int, CString};
use std::ptr;

use board_vm_host::{
    BlinkProgram, BLINK_MODULE_LEN, DEFAULT_INSTRUCTION_BUDGET, DEFAULT_PROGRAM_ID,
    DEFAULT_RUN_FLAGS,
};
use board_vm_language_core::{
    bluetooth_backend_open_plan as core_bluetooth_backend_open_plan,
    bluetooth_endpoint_candidates_from_devices, bluetooth_transact_wire_frame, board_family_name,
    build_blink_module, build_caps_query_wire_frame, build_hello_wire_frame,
    build_program_begin_wire_frame, build_program_chunk_wire_frame, build_program_end_wire_frame,
    build_run_wire_frame, connection_options_for_target, connection_transport_name, detect_target,
    discover_bluetooth_devices as core_discover_bluetooth_devices, discover_devices,
    discover_devices_from_paths, esp_upload_options_for_target, host_endpoint_transport_name,
    known_targets, network_protocol_name, onboard_led_kind,
    parse_bluetooth_endpoint as core_parse_bluetooth_endpoint, pico_uf2_upload_options_for_target,
    wireless_transport_name, BoardVmLanguageSession, BuiltWireFrame,
    LanguageBluetoothBackendOpenPlan, LanguageBluetoothDiscoveredDevice, LanguageBluetoothEndpoint,
    LanguageBluetoothEndpointCandidate, LanguageConnectionOption, LanguageCoreError,
    LanguageDigitalPin, LanguageEspUploadOptions, LanguageHostDevice, LanguageI2cBus,
    LanguageNetworkInterface, LanguageOnboardLed, LanguagePicoUf2UploadOptions, LanguageSpiBus,
    LanguageTargetInfo, LanguageWirelessInterface,
};
use lua_bridge::{
    get_str, luaL_Reg, lua_Integer, lua_State, lua_createtable, lua_getmetatable, lua_gettop,
    lua_insert, lua_pop, lua_pushboolean, lua_pushinteger, lua_pushlstring, lua_pushnil,
    lua_pushstring, lua_rawgeti, lua_rawlen, lua_rawseti, lua_toboolean, lua_tointegerx,
    lua_tolstring, lua_type, push_str, register_lib, LUA_TNIL, LUA_TTABLE,
};
use net::Raise;

extern "C" {
    /// `t[k]` without metamethods: the key is popped and the value pushed.
    fn lua_rawget(L: *mut lua_State, index: c_int) -> c_int;
    /// `t[k] = v` without metamethods: the key and the value are popped.
    fn lua_rawset(L: *mut lua_State, index: c_int);
}

/// The argument at `index` as an integer (or a string that reads as one).
unsafe fn check_integer(L: *mut lua_State, index: c_int, name: &str) -> Result<lua_Integer, Raise> {
    let mut is_integer = 0;
    let value = lua_tointegerx(L, index, &mut is_integer);
    if is_integer == 0 {
        return Err(Raise(format!(
            "bad argument #{index}: {name} must be an integer"
        )));
    }
    Ok(value)
}

unsafe fn check_u8(L: *mut lua_State, index: c_int, name: &str) -> Result<u8, Raise> {
    u8::try_from(check_integer(L, index, name)?)
        .map_err(|_| Raise(format!("{name} must fit in u8")))
}

unsafe fn check_u16(L: *mut lua_State, index: c_int, name: &str) -> Result<u16, Raise> {
    u16::try_from(check_integer(L, index, name)?)
        .map_err(|_| Raise(format!("{name} must fit in u16")))
}

unsafe fn check_u32(L: *mut lua_State, index: c_int, name: &str) -> Result<u32, Raise> {
    u32::try_from(check_integer(L, index, name)?)
        .map_err(|_| Raise(format!("{name} must fit in u32")))
}

unsafe fn check_bytes(L: *mut lua_State, index: c_int, name: &str) -> Result<Vec<u8>, Raise> {
    let mut len = 0usize;
    let ptr = lua_tolstring(L, index, &mut len);
    if ptr.is_null() {
        return Err(Raise(format!("{name} must be a string")));
    }
    Ok(std::slice::from_raw_parts(ptr as *const u8, len).to_vec())
}

/// The argument at `index` as text; `message` if it is not.
unsafe fn check_text(L: *mut lua_State, index: c_int, message: &str) -> Result<String, Raise> {
    get_str(L, index).ok_or_else(|| Raise(message.to_owned()))
}

/// Refuse a table that has a metatable. Fields are read raw, so what
/// `__index` would supply would be silently missed.
unsafe fn check_plain(L: *mut lua_State, index: c_int, name: &str) -> Result<(), Raise> {
    if lua_getmetatable(L, index) == 0 {
        return Ok(());
    }
    lua_pop(L, 1);
    Err(Raise(format!(
        "{name}: a plain table is expected, not one with a metatable"
    )))
}

/// `t[key] = v` for the value on top of the stack and the table below it.
unsafe fn raw_set_field(L: *mut lua_State, key: *const c_char) {
    lua_pushstring(L, key);
    lua_insert(L, -2);
    lua_rawset(L, -3);
}

/// Push `table[key]`, for the table at the absolute `index`.
unsafe fn push_field(L: *mut lua_State, index: c_int, key: &str) {
    push_str(L, key);
    lua_rawget(L, index);
}

unsafe fn push_bytes(L: *mut lua_State, bytes: &[u8]) {
    lua_pushlstring(L, bytes.as_ptr() as *const c_char, bytes.len());
}

unsafe fn set_int(L: *mut lua_State, key: &str, value: u64) {
    let key = CString::new(key).unwrap();
    lua_pushinteger(L, value as lua_Integer);
    raw_set_field(L, key.as_ptr());
}

unsafe fn set_str(L: *mut lua_State, key: &str, value: &str) {
    let key = CString::new(key).unwrap();
    push_str(L, value);
    raw_set_field(L, key.as_ptr());
}

unsafe fn set_bool(L: *mut lua_State, key: &str, value: bool) {
    let key = CString::new(key).unwrap();
    lua_pushboolean(L, i32::from(value));
    raw_set_field(L, key.as_ptr());
}

unsafe fn set_bytes(L: *mut lua_State, key: &str, value: &[u8]) {
    let key = CString::new(key).unwrap();
    push_bytes(L, value);
    raw_set_field(L, key.as_ptr());
}

unsafe fn set_nil(L: *mut lua_State, key: &str) {
    let key = CString::new(key).unwrap();
    lua_pushnil(L);
    raw_set_field(L, key.as_ptr());
}

unsafe fn read_string_table(
    L: *mut lua_State,
    index: c_int,
    name: &str,
) -> Result<Vec<String>, Raise> {
    if lua_type(L, index) != LUA_TTABLE {
        return Err(Raise(format!("{name} must be a table of strings")));
    }
    let index = absolute_index(L, index);
    check_plain(L, index, name)?;
    // A border, not a count: a sparse table's can be 2^40 and more, so nothing
    // is sized from it. The first hole is refused.
    let len = lua_rawlen(L, index);
    let mut values = Vec::new();
    for i in 1..=len {
        lua_rawgeti(L, index, i);
        let value = get_str(L, -1).ok_or_else(|| Raise(format!("{name}[{i}] must be a string")))?;
        values.push(value);
        lua_pop(L, 1);
    }
    Ok(values)
}

unsafe fn absolute_index(L: *mut lua_State, index: c_int) -> c_int {
    if index < 0 {
        lua_gettop(L) + index + 1
    } else {
        index
    }
}

unsafe fn read_optional_string_field(
    L: *mut lua_State,
    table_index: c_int,
    key: &str,
) -> Result<Option<String>, Raise> {
    let table_index = absolute_index(L, table_index);
    push_field(L, table_index, key);
    let value = if lua_type(L, -1) == LUA_TNIL {
        None
    } else {
        Some(get_str(L, -1).ok_or_else(|| Raise(format!("{key} must be a string")))?)
    };
    lua_pop(L, 1);
    Ok(value)
}

unsafe fn read_bool_field(L: *mut lua_State, table_index: c_int, key: &str) -> bool {
    let table_index = absolute_index(L, table_index);
    push_field(L, table_index, key);
    let value = lua_type(L, -1) != LUA_TNIL && lua_toboolean(L, -1) != 0;
    lua_pop(L, 1);
    value
}

unsafe fn read_string_array_field(
    L: *mut lua_State,
    table_index: c_int,
    key: &str,
) -> Result<Vec<String>, Raise> {
    let table_index = absolute_index(L, table_index);
    push_field(L, table_index, key);
    let value = if lua_type(L, -1) == LUA_TNIL {
        Vec::new()
    } else {
        read_string_table(L, -1, key)?
    };
    lua_pop(L, 1);
    Ok(value)
}

unsafe fn read_u8_array_field(
    L: *mut lua_State,
    table_index: c_int,
    key: &str,
) -> Result<Vec<u8>, Raise> {
    let table_index = absolute_index(L, table_index);
    push_field(L, table_index, key);
    if lua_type(L, -1) == LUA_TNIL {
        lua_pop(L, 1);
        return Ok(Vec::new());
    }
    if lua_type(L, -1) != LUA_TTABLE {
        return Err(Raise(format!("{key} must be a table of integers")));
    }
    check_plain(L, -1, key)?;

    let len = lua_rawlen(L, -1);
    let mut values = Vec::new();
    for i in 1..=len {
        lua_rawgeti(L, -1, i);
        let mut isnum = 0;
        let value = lua_tointegerx(L, -1, &mut isnum);
        if isnum == 0 || !(0..=u8::MAX as lua_Integer).contains(&value) {
            return Err(Raise(format!("{key}[{i}] must fit in u8")));
        }
        values.push(value as u8);
        lua_pop(L, 1);
    }
    lua_pop(L, 1);
    Ok(values)
}

unsafe fn read_bluetooth_discovered_devices(
    L: *mut lua_State,
    index: c_int,
) -> Result<Vec<LanguageBluetoothDiscoveredDevice>, Raise> {
    if lua_type(L, index) != LUA_TTABLE {
        return Err(Raise("devices must be a table".to_owned()));
    }

    let table_index = absolute_index(L, index);
    check_plain(L, table_index, "devices")?;
    let len = lua_rawlen(L, table_index);
    let mut devices = Vec::new();
    for i in 1..=len {
        lua_rawgeti(L, table_index, i);
        if lua_type(L, -1) != LUA_TTABLE {
            return Err(Raise(format!("devices[{i}] must be a table")));
        }
        check_plain(L, -1, "a device")?;
        let id = read_optional_string_field(L, -1, "id")?
            .ok_or_else(|| Raise(format!("devices[{i}].id must be a string")))?;
        devices.push(LanguageBluetoothDiscoveredDevice {
            id,
            name: read_optional_string_field(L, -1, "name")?,
            address: read_optional_string_field(L, -1, "address")?,
            paired: read_bool_field(L, -1, "paired"),
            service_uuids: read_string_array_field(L, -1, "service_uuids")?,
            characteristic_uuids: read_string_array_field(L, -1, "characteristic_uuids")?,
            board_vm_rfcomm_channels: read_u8_array_field(L, -1, "board_vm_rfcomm_channels")?,
        });
        lua_pop(L, 1);
    }
    Ok(devices)
}

fn core_result<T>(result: Result<T, LanguageCoreError>) -> Result<T, Raise> {
    result.map_err(|error| Raise(format!("Board VM language core error: {error:?}")))
}

unsafe fn push_wire_result(
    L: *mut lua_State,
    session: &BoardVmLanguageSession,
    built: BuiltWireFrame,
    wire: &[u8],
) -> c_int {
    lua_bridge::lua_newtable(L);
    set_bytes(L, "frame", &wire[..built.len]);
    set_int(L, "request_id", built.request_id as u64);
    set_int(L, "next_request_id", session.next_request_id() as u64);
    1
}

unsafe fn push_string_array(L: *mut lua_State, values: &[String]) {
    lua_createtable(L, values.len() as c_int, 0);
    for (index, value) in values.iter().enumerate() {
        push_str(L, value);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_u8_array(L: *mut lua_State, values: &[u8]) {
    lua_createtable(L, values.len() as c_int, 0);
    for (index, value) in values.iter().enumerate() {
        lua_pushinteger(L, *value as lua_Integer);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_onboard_led(L: *mut lua_State, led: Option<LanguageOnboardLed>) {
    match led {
        Some(led) => {
            lua_bridge::lua_newtable(L);
            set_str(L, "kind", onboard_led_kind(led));
            let pin = match led {
                LanguageOnboardLed::Gpio(pin) | LanguageOnboardLed::WirelessChipGpio(pin) => pin,
            };
            set_int(L, "pin", pin as u64);
        }
        None => lua_pushnil(L),
    }
}

unsafe fn push_wireless_interface(L: *mut lua_State, interface: &LanguageWirelessInterface) {
    lua_bridge::lua_newtable(L);
    set_str(L, "transport", wireless_transport_name(interface.transport));
    set_str(L, "chip", &interface.chip);
    set_bool(L, "command_transport", interface.command_transport);
    set_bool(L, "ota_update", interface.ota_update);
}

unsafe fn push_wireless_interfaces(L: *mut lua_State, interfaces: &[LanguageWirelessInterface]) {
    lua_createtable(L, interfaces.len() as c_int, 0);
    for (index, interface) in interfaces.iter().enumerate() {
        push_wireless_interface(L, interface);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_network_interface(L: *mut lua_State, interface: &LanguageNetworkInterface) {
    lua_bridge::lua_newtable(L);
    set_int(L, "interface", interface.interface as u64);
    set_str(L, "name", &interface.name);
    set_str(L, "transport", wireless_transport_name(interface.transport));
    set_str(L, "chip", &interface.chip);

    let key = CString::new("protocols").unwrap();
    lua_createtable(L, interface.protocols.len() as c_int, 0);
    for (index, protocol) in interface.protocols.iter().enumerate() {
        push_str(L, network_protocol_name(*protocol));
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
    raw_set_field(L, key.as_ptr());

    set_int(L, "max_sockets", interface.max_sockets as u64);
    set_str(L, "notes", &interface.notes);
}

unsafe fn push_network_interfaces(L: *mut lua_State, interfaces: &[LanguageNetworkInterface]) {
    lua_createtable(L, interfaces.len() as c_int, 0);
    for (index, interface) in interfaces.iter().enumerate() {
        push_network_interface(L, interface);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_connection_option(L: *mut lua_State, option: &LanguageConnectionOption) {
    lua_bridge::lua_newtable(L);
    set_str(L, "transport", connection_transport_name(option.transport));
    set_str(L, "display_name", &option.display_name);
    set_bool(L, "command_transport", option.command_transport);
    set_bool(L, "ota_update", option.ota_update);
    set_str(L, "requires", &option.requires);
    set_str(
        L,
        "endpoint_transport",
        host_endpoint_transport_name(option.endpoint_transport),
    );
    set_str(L, "endpoint_scheme", &option.endpoint_scheme);
    set_str(L, "wire_protocol", &option.wire_protocol);
}

unsafe fn push_connection_options(L: *mut lua_State, options: &[LanguageConnectionOption]) {
    lua_createtable(L, options.len() as c_int, 0);
    for (index, option) in options.iter().enumerate() {
        push_connection_option(L, option);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_optional_str(L: *mut lua_State, key: &str, value: Option<&str>) {
    let key = CString::new(key).unwrap();
    match value {
        Some(value) => push_str(L, value),
        None => lua_pushnil(L),
    }
    raw_set_field(L, key.as_ptr());
}

unsafe fn push_optional_int(L: *mut lua_State, key: &str, value: Option<u8>) {
    let key = CString::new(key).unwrap();
    match value {
        Some(value) => lua_pushinteger(L, value as lua_Integer),
        None => lua_pushnil(L),
    }
    raw_set_field(L, key.as_ptr());
}

unsafe fn push_bluetooth_endpoint(L: *mut lua_State, endpoint: &LanguageBluetoothEndpoint) {
    lua_bridge::lua_newtable(L);
    set_str(L, "endpoint", &endpoint.endpoint);
    set_str(
        L,
        "transport",
        connection_transport_name(endpoint.transport),
    );
    set_str(
        L,
        "endpoint_transport",
        host_endpoint_transport_name(endpoint.endpoint_transport),
    );
    set_str(L, "endpoint_scheme", &endpoint.endpoint_scheme);
    set_str(L, "device", &endpoint.device);
    push_optional_str(L, "service_uuid", endpoint.service_uuid.as_deref());
    push_optional_str(
        L,
        "write_characteristic_uuid",
        endpoint.write_characteristic_uuid.as_deref(),
    );
    push_optional_str(
        L,
        "notify_characteristic_uuid",
        endpoint.notify_characteristic_uuid.as_deref(),
    );
    push_optional_int(L, "channel", endpoint.channel);
}

unsafe fn push_bluetooth_backend_open_plan(
    L: *mut lua_State,
    plan: &LanguageBluetoothBackendOpenPlan,
) {
    lua_bridge::lua_newtable(L);
    let key = CString::new("endpoint").unwrap();
    push_bluetooth_endpoint(L, &plan.endpoint);
    raw_set_field(L, key.as_ptr());
    set_str(L, "backend", &plan.backend);
    set_str(L, "status", &plan.status);
    push_optional_str(L, "stream_path", plan.stream_path.as_deref());
    set_bool(L, "native_transport", plan.native_transport);
    push_optional_str(L, "message", plan.message.as_deref());
}

unsafe fn push_bluetooth_endpoint_candidate(
    L: *mut lua_State,
    candidate: &LanguageBluetoothEndpointCandidate,
) {
    lua_bridge::lua_newtable(L);
    let key = CString::new("endpoint").unwrap();
    push_bluetooth_endpoint(L, &candidate.endpoint);
    raw_set_field(L, key.as_ptr());
    set_str(L, "device", &candidate.device);
    set_str(L, "display_name", &candidate.display_name);
    set_bool(L, "paired", candidate.paired);
    set_bool(L, "requires_pairing", candidate.requires_pairing);
}

unsafe fn push_bluetooth_endpoint_candidates(
    L: *mut lua_State,
    candidates: &[LanguageBluetoothEndpointCandidate],
) {
    lua_createtable(L, candidates.len() as c_int, 0);
    for (index, candidate) in candidates.iter().enumerate() {
        push_bluetooth_endpoint_candidate(L, candidate);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_bluetooth_discovered_device(
    L: *mut lua_State,
    device: &LanguageBluetoothDiscoveredDevice,
) {
    lua_bridge::lua_newtable(L);
    set_str(L, "id", &device.id);
    push_optional_str(L, "name", device.name.as_deref());
    push_optional_str(L, "address", device.address.as_deref());
    set_bool(L, "paired", device.paired);

    let key = CString::new("service_uuids").unwrap();
    push_string_array(L, &device.service_uuids);
    raw_set_field(L, key.as_ptr());

    let key = CString::new("characteristic_uuids").unwrap();
    push_string_array(L, &device.characteristic_uuids);
    raw_set_field(L, key.as_ptr());

    let key = CString::new("board_vm_rfcomm_channels").unwrap();
    push_u8_array(L, &device.board_vm_rfcomm_channels);
    raw_set_field(L, key.as_ptr());
}

unsafe fn push_bluetooth_discovered_devices(
    L: *mut lua_State,
    devices: &[LanguageBluetoothDiscoveredDevice],
) {
    lua_createtable(L, devices.len() as c_int, 0);
    for (index, device) in devices.iter().enumerate() {
        push_bluetooth_discovered_device(L, device);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_target(L: *mut lua_State, target: &LanguageTargetInfo) {
    lua_bridge::lua_newtable(L);
    set_str(L, "board_id", &target.board_id);
    set_str(L, "display_name", &target.display_name);
    set_str(L, "family", board_family_name(target.family));
    set_str(L, "runtime_id", &target.runtime_id);
    set_str(L, "mcu", &target.mcu);
    set_str(L, "core", &target.core);
    set_str(L, "rust_target", &target.rust_target);
    set_int(L, "clock_hz", target.clock_hz as u64);
    set_int(
        L,
        "operating_voltage_mv",
        target.operating_voltage_mv as u64,
    );
    set_int(L, "digital_pin_count", target.digital_pin_count as u64);

    let key = CString::new("digital_pins").unwrap();
    push_digital_pins(L, &target.digital_pins);
    raw_set_field(L, key.as_ptr());

    let key = CString::new("i2c_buses").unwrap();
    push_i2c_buses(L, &target.i2c_buses);
    raw_set_field(L, key.as_ptr());

    let key = CString::new("spi_buses").unwrap();
    push_spi_buses(L, &target.spi_buses);
    raw_set_field(L, key.as_ptr());

    let key = CString::new("onboard_led").unwrap();
    push_onboard_led(L, target.onboard_led);
    raw_set_field(L, key.as_ptr());

    let key = CString::new("led_matrix").unwrap();
    push_led_matrix(L, target.led_matrix);
    raw_set_field(L, key.as_ptr());

    let key = CString::new("wireless").unwrap();
    push_wireless_interfaces(L, &target.wireless);
    raw_set_field(L, key.as_ptr());

    let key = CString::new("network_interfaces").unwrap();
    push_network_interfaces(L, &target.network_interfaces);
    raw_set_field(L, key.as_ptr());

    let key = CString::new("connection_options").unwrap();
    push_connection_options(L, &target.connection_options);
    raw_set_field(L, key.as_ptr());

    let key = CString::new("capabilities").unwrap();
    push_string_array(L, &target.capabilities);
    raw_set_field(L, key.as_ptr());
}

unsafe fn push_digital_pins(L: *mut lua_State, pins: &[LanguageDigitalPin]) {
    lua_createtable(L, pins.len() as c_int, 0);
    for (index, pin) in pins.iter().enumerate() {
        lua_bridge::lua_newtable(L);
        set_int(L, "pin", pin.pin as u64);
        set_str(L, "label", &pin.label);
        set_bool(L, "supports_input", pin.supports_input);
        set_bool(L, "supports_output", pin.supports_output);
        set_bool(L, "supports_pullup", pin.supports_pullup);
        set_bool(L, "supports_pulldown", pin.supports_pulldown);
        set_bool(L, "supports_adc", pin.supports_adc);
        set_bool(L, "supports_pwm", pin.supports_pwm);
        set_bool(L, "supports_touch", pin.supports_touch);
        set_bool(L, "supports_interrupt", pin.supports_interrupt);
        set_bool(L, "boot_strap", pin.boot_strap);
        set_str(L, "notes", &pin.notes);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_i2c_buses(L: *mut lua_State, buses: &[LanguageI2cBus]) {
    lua_createtable(L, buses.len() as c_int, 0);
    for (index, bus) in buses.iter().enumerate() {
        lua_bridge::lua_newtable(L);
        set_int(L, "bus", bus.bus as u64);
        set_str(L, "name", &bus.name);
        set_int(L, "sda_pin", bus.sda_pin as u64);
        set_int(L, "scl_pin", bus.scl_pin as u64);
        set_bool(L, "qwiic", bus.qwiic);
        set_str(L, "notes", &bus.notes);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_spi_buses(L: *mut lua_State, buses: &[LanguageSpiBus]) {
    lua_createtable(L, buses.len() as c_int, 0);
    for (index, bus) in buses.iter().enumerate() {
        lua_bridge::lua_newtable(L);
        set_int(L, "bus", bus.bus as u64);
        set_str(L, "name", &bus.name);
        set_int(L, "copi_pin", bus.copi_pin as u64);
        set_int(L, "cipo_pin", bus.cipo_pin as u64);
        set_int(L, "sck_pin", bus.sck_pin as u64);
        set_int(L, "default_cs_pin", bus.default_cs_pin as u64);
        set_str(L, "notes", &bus.notes);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_led_matrix(
    L: *mut lua_State,
    matrix: Option<board_vm_language_core::LanguageLedMatrix>,
) {
    let Some(matrix) = matrix else {
        lua_pushnil(L);
        return;
    };

    lua_bridge::lua_newtable(L);
    set_int(L, "rows", matrix.rows as u64);
    set_int(L, "columns", matrix.columns as u64);
}

unsafe fn push_targets(L: *mut lua_State, targets: &[LanguageTargetInfo]) {
    lua_createtable(L, targets.len() as c_int, 0);
    for (index, target) in targets.iter().enumerate() {
        push_target(L, target);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn push_esp_upload_options(L: *mut lua_State, options: &LanguageEspUploadOptions) {
    lua_bridge::lua_newtable(L);
    set_str(L, "board_id", &options.board_id);
    set_int(L, "baud_rate", options.baud_rate as u64);
    set_int(L, "timeout_ms", options.timeout_ms);
    set_bool(L, "reset_into_bootloader", options.reset_into_bootloader);
    set_int(L, "offset", options.offset as u64);
    set_int(L, "block_size", options.block_size as u64);
    match options.flash_size {
        Some(size) => set_int(L, "flash_size", size as u64),
        None => set_nil(L, "flash_size"),
    }
    set_bool(L, "verify_md5", options.verify_md5);
    set_bool(L, "stay_in_bootloader", options.stay_in_bootloader);
}

unsafe fn push_pico_uf2_upload_options(L: *mut lua_State, options: &LanguagePicoUf2UploadOptions) {
    lua_bridge::lua_newtable(L);
    set_str(L, "board_id", &options.board_id);
    set_str(L, "command", &options.command);
    set_str(L, "volume_label", &options.volume_label);
    set_str(L, "image_extension", &options.image_extension);
    set_bool(L, "auto_detect_mount", options.auto_detect_mount);
}

unsafe fn push_device(L: *mut lua_State, device: &LanguageHostDevice) {
    lua_bridge::lua_newtable(L);
    set_str(L, "id", &device.id);
    set_str(L, "port", &device.port);
    set_str(L, "transport", &device.transport);
    set_str(L, "display_name", &device.display_name);
    set_int(L, "target_confidence", device.target_confidence as u64);
    set_bool(L, "bootloader", device.bootloader);

    let key = CString::new("target").unwrap();
    if let Some(target) = &device.target {
        push_target(L, target);
    } else {
        lua_pushnil(L);
    }
    raw_set_field(L, key.as_ptr());

    let key = CString::new("tags").unwrap();
    push_string_array(L, &device.tags);
    raw_set_field(L, key.as_ptr());
}

unsafe fn push_devices(L: *mut lua_State, devices: &[LanguageHostDevice]) {
    lua_createtable(L, devices.len() as c_int, 0);
    for (index, device) in devices.iter().enumerate() {
        push_device(L, device);
        lua_rawseti(L, -2, (index + 1) as lua_Integer);
    }
}

unsafe fn lua_known_targets(L: *mut lua_State) -> c_int {
    let targets = known_targets();
    push_targets(L, &targets);
    1
}

unsafe fn lua_detect_target(L: *mut lua_State) -> Result<c_int, Raise> {
    let selector = check_text(L, 1, "selector must be a string")?;
    match detect_target(&selector) {
        Some(target) => push_target(L, &target),
        None => lua_pushnil(L),
    }
    Ok(1)
}

unsafe fn lua_connection_options(L: *mut lua_State) -> Result<c_int, Raise> {
    let selector = check_text(L, 1, "selector must be a string")?;
    match connection_options_for_target(&selector) {
        Some(options) => push_connection_options(L, &options),
        None => return Err(Raise(format!("unsupported board: {selector}"))),
    }
    Ok(1)
}

unsafe fn lua_bluetooth_endpoint(L: *mut lua_State) -> Result<c_int, Raise> {
    let endpoint = check_text(L, 1, "endpoint must be a string")?;
    match core_parse_bluetooth_endpoint(&endpoint) {
        Some(endpoint) => push_bluetooth_endpoint(L, &endpoint),
        None => lua_pushnil(L),
    }
    Ok(1)
}

unsafe fn lua_bluetooth_backend(L: *mut lua_State) -> Result<c_int, Raise> {
    let endpoint = check_text(L, 1, "endpoint must be a string")?;
    match core_bluetooth_backend_open_plan(&endpoint) {
        Some(plan) => push_bluetooth_backend_open_plan(L, &plan),
        None => lua_pushnil(L),
    }
    Ok(1)
}

unsafe fn lua_bluetooth_transact(L: *mut lua_State) -> Result<c_int, Raise> {
    let endpoint = check_text(L, 1, "endpoint must be a string")?;
    let wire = check_bytes(L, 2, "wire_frame")?;
    let mut response = vec![0u8; wire.len().saturating_add(4096).max(4096)];
    let len = core_result(bluetooth_transact_wire_frame(
        &endpoint,
        &wire,
        &mut response,
    ))?;
    push_bytes(L, &response[..len]);
    Ok(1)
}

unsafe fn lua_bluetooth_endpoint_candidates(L: *mut lua_State) -> Result<c_int, Raise> {
    let devices = read_bluetooth_discovered_devices(L, 1)?;
    let candidates = bluetooth_endpoint_candidates_from_devices(&devices);
    push_bluetooth_endpoint_candidates(L, &candidates);
    Ok(1)
}

unsafe fn lua_bluetooth_devices(L: *mut lua_State) -> c_int {
    let _ = lua_gettop(L);
    let devices = core_discover_bluetooth_devices();
    push_bluetooth_discovered_devices(L, &devices);
    1
}

unsafe fn lua_esp_upload_options(L: *mut lua_State) -> Result<c_int, Raise> {
    let selector = check_text(L, 1, "selector must be a string")?;
    match esp_upload_options_for_target(&selector) {
        Some(options) => push_esp_upload_options(L, &options),
        None => lua_pushnil(L),
    }
    Ok(1)
}

unsafe fn lua_pico_uf2_upload_options(L: *mut lua_State) -> Result<c_int, Raise> {
    let selector = check_text(L, 1, "selector must be a string")?;
    match pico_uf2_upload_options_for_target(&selector) {
        Some(options) => push_pico_uf2_upload_options(L, &options),
        None => lua_pushnil(L),
    }
    Ok(1)
}

unsafe fn lua_devices(L: *mut lua_State) -> c_int {
    let _ = lua_gettop(L);
    let devices = discover_devices();
    push_devices(L, &devices);
    1
}

unsafe fn lua_classify_devices(L: *mut lua_State) -> Result<c_int, Raise> {
    let paths = read_string_table(L, 1, "paths")?;
    let devices = discover_devices_from_paths(paths);
    push_devices(L, &devices);
    Ok(1)
}

unsafe fn lua_hello_wire(L: *mut lua_State) -> Result<c_int, Raise> {
    let next_request_id = check_u16(L, 1, "next_request_id")?;
    let host_name = check_text(L, 2, "host_name must be a string")?;
    let host_nonce = check_u32(L, 3, "host_nonce")?;
    let mut session = BoardVmLanguageSession::with_next_request_id(next_request_id);
    let mut wire = vec![0; host_name.len().saturating_add(96)];
    let built = core_result(build_hello_wire_frame(
        &mut session,
        &host_name,
        host_nonce,
        &mut wire,
    ))?;
    Ok(push_wire_result(L, &session, built, &wire))
}

unsafe fn lua_caps_query_wire(L: *mut lua_State) -> Result<c_int, Raise> {
    let next_request_id = check_u16(L, 1, "next_request_id")?;
    let mut session = BoardVmLanguageSession::with_next_request_id(next_request_id);
    let mut wire = [0u8; 64];
    let built = core_result(build_caps_query_wire_frame(&mut session, &mut wire))?;
    Ok(push_wire_result(L, &session, built, &wire))
}

unsafe fn lua_blink_module(L: *mut lua_State) -> Result<c_int, Raise> {
    let pin = check_u8(L, 1, "pin")?;
    let high_ms = check_u16(L, 2, "high_ms")?;
    let low_ms = check_u16(L, 3, "low_ms")?;
    let max_stack = check_u8(L, 4, "max_stack")?;
    let mut module = vec![0; BLINK_MODULE_LEN];
    let len = core_result(build_blink_module(
        BlinkProgram {
            pin,
            high_ms,
            low_ms,
            max_stack,
        },
        &mut module,
    ))?;
    push_bytes(L, &module[..len]);
    Ok(1)
}

unsafe fn lua_program_begin_wire(L: *mut lua_State) -> Result<c_int, Raise> {
    let next_request_id = check_u16(L, 1, "next_request_id")?;
    let program_id = check_u16(L, 2, "program_id")?;
    let module = check_bytes(L, 3, "module")?;
    let mut session = BoardVmLanguageSession::with_next_request_id(next_request_id);
    let mut wire = [0u8; 96];
    let built = core_result(build_program_begin_wire_frame(
        &mut session,
        program_id,
        &module,
        &mut wire,
    ))?;
    Ok(push_wire_result(L, &session, built, &wire))
}

unsafe fn lua_program_chunk_wire(L: *mut lua_State) -> Result<c_int, Raise> {
    let next_request_id = check_u16(L, 1, "next_request_id")?;
    let program_id = check_u16(L, 2, "program_id")?;
    let offset = check_u32(L, 3, "offset")?;
    let chunk = check_bytes(L, 4, "chunk")?;
    let mut session = BoardVmLanguageSession::with_next_request_id(next_request_id);
    let mut wire = vec![0; chunk.len().saturating_add(96)];
    let built = core_result(build_program_chunk_wire_frame(
        &mut session,
        program_id,
        offset,
        &chunk,
        &mut wire,
    ))?;
    Ok(push_wire_result(L, &session, built, &wire))
}

unsafe fn lua_program_end_wire(L: *mut lua_State) -> Result<c_int, Raise> {
    let next_request_id = check_u16(L, 1, "next_request_id")?;
    let program_id = check_u16(L, 2, "program_id")?;
    let mut session = BoardVmLanguageSession::with_next_request_id(next_request_id);
    let mut wire = [0u8; 64];
    let built = core_result(build_program_end_wire_frame(
        &mut session,
        program_id,
        &mut wire,
    ))?;
    Ok(push_wire_result(L, &session, built, &wire))
}

unsafe fn lua_run_wire(L: *mut lua_State) -> Result<c_int, Raise> {
    let next_request_id = check_u16(L, 1, "next_request_id")?;
    let program_id = check_u16(L, 2, "program_id")?;
    let flags = check_u8(L, 3, "flags")?;
    let instruction_budget = check_u32(L, 4, "instruction_budget")?;
    let time_budget_ms = check_u32(L, 5, "time_budget_ms")?;
    let mut session = BoardVmLanguageSession::with_next_request_id(next_request_id);
    let mut wire = [0u8; 96];
    let built = core_result(build_run_wire_frame(
        &mut session,
        program_id,
        flags,
        instruction_budget,
        time_budget_ms,
        &mut wire,
    ))?;
    Ok(push_wire_result(L, &session, built, &wire))
}

unsafe fn lua_defaults(L: *mut lua_State) -> c_int {
    let _ = lua_gettop(L);
    lua_bridge::lua_newtable(L);
    set_int(L, "program_id", DEFAULT_PROGRAM_ID as u64);
    set_int(L, "run_flags", DEFAULT_RUN_FLAGS as u64);
    set_int(L, "instruction_budget", DEFAULT_INSTRUCTION_BUDGET as u64);
    1
}

/// `panic_probe_arm(name)`: make the next call of the function `name` panic,
/// so the tests can prove the net. Built only for tests (the `panic-probe`
/// feature).
#[cfg(feature = "panic-probe")]
unsafe fn lua_panic_probe_arm(L: *mut lua_State) -> Result<c_int, Raise> {
    let name = check_text(L, 1, "name must be a string")?;
    net::probe::arm(&name);
    Ok(0)
}

/// The function table Lua gets. Every row is made by `entry!`, which nets it.
struct FuncTable(&'static [luaL_Reg]);
unsafe impl Sync for FuncTable {}

static FUNCS: FuncTable = FuncTable(&[
    entry!("known_targets", lua_known_targets),
    entry!("detect_target", lua_detect_target),
    entry!("connection_options", lua_connection_options),
    entry!("bluetooth_endpoint", lua_bluetooth_endpoint),
    entry!("bluetooth_backend", lua_bluetooth_backend),
    entry!("bluetooth_transact", lua_bluetooth_transact),
    entry!(
        "bluetooth_endpoint_candidates",
        lua_bluetooth_endpoint_candidates
    ),
    entry!("bluetooth_devices", lua_bluetooth_devices),
    entry!("esp_upload_options", lua_esp_upload_options),
    entry!("pico_uf2_upload_options", lua_pico_uf2_upload_options),
    entry!("devices", lua_devices),
    entry!("classify_devices", lua_classify_devices),
    entry!("hello_wire", lua_hello_wire),
    entry!("caps_query_wire", lua_caps_query_wire),
    entry!("blink_module", lua_blink_module),
    entry!("program_begin_wire", lua_program_begin_wire),
    entry!("program_chunk_wire", lua_program_chunk_wire),
    entry!("program_end_wire", lua_program_end_wire),
    entry!("run_wire", lua_run_wire),
    entry!("defaults", lua_defaults),
    #[cfg(feature = "panic-probe")]
    entry!("panic_probe_arm", lua_panic_probe_arm),
    luaL_Reg {
        name: ptr::null(),
        func: None,
    },
]);

/// The one `extern "C"` function outside `net`: what `require` calls. It is
/// netted here.
///
/// # Safety
///
/// Only Lua's `require` may call it, with its own state.
#[no_mangle]
pub unsafe extern "C" fn luaopen_board_vm_native(L: *mut lua_State) -> c_int {
    net::run(L, "luaopen_board_vm_native", || {
        register_lib(L, FUNCS.0);
        1
    })
}
