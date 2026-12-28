use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

use board_vm_eject::{admit_native_gpio_write, NativeGpioLevel};
use board_vm_esp32::{digital_pin, ESP32_DEVKIT_V1};
use board_vm_host::GPIO_WRITE_MODULE_LEN;
use board_vm_runtime::GpioMode;

pub(crate) fn write_sketch(input: &Path, output: &Path) -> Result<(), String> {
    // One extra byte is enough to reject an oversized input without reading
    // an arbitrarily large file into memory.
    let mut bytes = Vec::with_capacity(GPIO_WRITE_MODULE_LEN + 1);
    fs::File::open(input)
        .and_then(|file| {
            file.take((GPIO_WRITE_MODULE_LEN + 1) as u64)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| format!("read {}: {error}", input.display()))?;
    let effect = admit_native_gpio_write(&bytes).map_err(|error| {
        format!(
            "{} is not an admitted native GPIO module: {error:?}",
            input.display()
        )
    })?;

    let pin = effect.pin();
    if pin != 2
        || ESP32_DEVKIT_V1.onboard_led_pin != Some(pin)
        || !digital_pin(&ESP32_DEVKIT_V1, u16::from(pin))
            .is_some_and(|descriptor| descriptor.supports_mode(GpioMode::Output))
    {
        return Err(format!(
            "{} native Arduino output only supports onboard GPIO2, got GPIO{pin}",
            ESP32_DEVKIT_V1.display_name
        ));
    }
    let level = match effect.level() {
        NativeGpioLevel::Low => "LOW",
        NativeGpioLevel::High => "HIGH",
    };

    // The admitted program terminates after its one GPIO write. Arduino still
    // schedules loop(), which yields without performing any more GPIO actions.
    let sketch = format!(
        "#include <Arduino.h>\n\n\
         void setup() {{\n    pinMode({pin}, OUTPUT);\n    digitalWrite({pin}, {level});\n}}\n\n\
         void loop() {{\n    delay(1000);\n}}\n"
    );
    fs::File::create_new(output)
        .and_then(|mut file| file.write_all(sketch.as_bytes()))
        .map_err(|error| format!("write new sketch {}: {error}", output.display()))
}
