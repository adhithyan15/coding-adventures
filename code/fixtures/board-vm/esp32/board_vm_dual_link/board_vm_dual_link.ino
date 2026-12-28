#include <Arduino.h>
#include <BLE2902.h>
#include <BLEDevice.h>
#include <BLEServer.h>
#include <atomic>
#include <esp_mac.h>

SET_LOOP_TASK_STACK_SIZE(24 * 1024);

extern "C" {
void bench_vm_init(const uint8_t *runtime_id, size_t len, uint32_t nonce);
void bench_vm_poll(bool reset_ble);
}

namespace {
constexpr char kService[] = "6e400001-b5a3-f393-e0a9-e50e24dcca9e";
constexpr char kWrite[] = "6e400002-b5a3-f393-e0a9-e50e24dcca9e";
constexpr char kNotify[] = "6e400003-b5a3-f393-e0a9-e50e24dcca9e";
constexpr uint8_t kLed = 2;

struct BleWrite {
    uint16_t length;
    uint8_t bytes[512];
};

QueueHandle_t writes;
BLECharacteristic *notify_characteristic;
std::atomic<bool> ble_connected{false};
std::atomic<bool> ble_reset{false};
BleWrite received{};
size_t position = 0;
char runtime_id[40];

class Incoming final : public BLECharacteristicCallbacks {
    void onWrite(BLECharacteristic *characteristic) override {
        BleWrite message;
        const size_t length = characteristic->getLength();
        if (length == 0 || length > sizeof(message.bytes)) {
            return;
        }
        message.length = length;
        memcpy(message.bytes, characteristic->getData(), length);
        if (xQueueSend(writes, &message, 0) != pdTRUE) {
            xQueueReset(writes);
            ble_reset.store(true);
        }
    }
};

class Connection final : public BLEServerCallbacks {
    void onConnect(BLEServer *) override {
        ble_connected.store(true);
    }

    void onDisconnect(BLEServer *) override {
        ble_connected.store(false);
        xQueueReset(writes);
        ble_reset.store(true);
        BLEDevice::startAdvertising();
    }
};

Incoming incoming;
Connection connection;
}

extern "C" int32_t bench_read(uint8_t route) {
    if (route == 0) {
        return Serial.read();
    }
    if (position == received.length) {
        if (xQueueReceive(writes, &received, 0) != pdTRUE) {
            return -1;
        }
        position = 0;
    }
    return received.bytes[position++];
}

extern "C" bool bench_write(uint8_t route, const uint8_t *bytes, size_t len) {
    if (route == 0) {
        return Serial.write(bytes, len) == len;
    }
    // Twenty bytes fit a default ATT MTU. The host reassembles notifications.
    while (len != 0) {
        if (!ble_connected.load()) {
            return false;
        }
        const size_t count = len < 20 ? len : 20;
        notify_characteristic->setValue(bytes, count);
        notify_characteristic->notify();
        bytes += count;
        len -= count;
    }
    return true;
}

extern "C" void bench_gpio_configure(uint8_t pin, uint8_t mode) {
    const uint8_t modes[] = {INPUT, OUTPUT, INPUT_PULLUP, INPUT_PULLDOWN};
    pinMode(pin, modes[mode]);
}

extern "C" void bench_gpio_write(uint8_t pin, bool high) {
    digitalWrite(pin, high ? HIGH : LOW);
}

extern "C" bool bench_gpio_read(uint8_t pin) {
    return digitalRead(pin) == HIGH;
}

extern "C" uint32_t bench_millis() {
    return millis();
}

extern "C" void bench_delay(uint16_t ms) {
    delay(ms);
}

void setup() {
    Serial.setRxBufferSize(1024);
    Serial.begin(115200);
    pinMode(kLed, OUTPUT);
    digitalWrite(kLed, LOW);
    writes = xQueueCreate(6, sizeof(BleWrite));
    uint8_t mac[6];
    if (writes == nullptr || esp_read_mac(mac, ESP_MAC_WIFI_STA) != ESP_OK) {
        abort();
    }
    const int length = snprintf(
        runtime_id, sizeof(runtime_id), "bvm32-%02x%02x%02x%02x%02x%02x",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    );
    bench_vm_init(reinterpret_cast<const uint8_t *>(runtime_id), length, esp_random());

    BLEDevice::init(runtime_id);
    BLEServer *server = BLEDevice::createServer();
    server->setCallbacks(&connection);
    BLEService *service = server->createService(kService);
    BLECharacteristic *input = service->createCharacteristic(
        kWrite, BLECharacteristic::PROPERTY_WRITE | BLECharacteristic::PROPERTY_WRITE_NR
    );
    input->setCallbacks(&incoming);
    notify_characteristic = service->createCharacteristic(kNotify, BLECharacteristic::PROPERTY_NOTIFY);
    notify_characteristic->addDescriptor(new BLE2902());
    service->start();
    BLEAdvertising *advertising = BLEDevice::getAdvertising();
    advertising->addServiceUUID(kService);
    advertising->setScanResponse(true);
    advertising->start();
}

void loop() {
    const bool reset = ble_reset.exchange(false);
    if (reset) {
        position = 0;
        received.length = 0;
    }
    bench_vm_poll(reset);
    delay(1);
}
