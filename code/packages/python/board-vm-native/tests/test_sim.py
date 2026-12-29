"""``sim://``: the Rust virtual board, driven by this SDK (issue #24254).

Every test names its board with an explicit ``sim://`` endpoint.  Nothing here
may look for, list or open a serial port: the connect tests hand in device
candidates that fail if anything reads them.
"""

from checks import check
from coding_adventures_test_bootstrap import Suite, raises, register_namespace, run_main

import board_vm_native as sdk
from board_vm_native import (
    Session,
    SimDeviceError,
    SimTransport,
    SimTransportError,
)

BME280 = (
    "sim://board uno-r4-wifi\n"
    "i2c 0 0x76 bme280 seed=7 temperature_centi_c=2400..2500"
)


def _discovery_is_a_failure():
    """Device candidates that must never be read."""
    raise AssertionError("a sim:// connection looked for a device")
    yield


def _connect(endpoint: str, selector: str = "auto", **options):
    return sdk.connect(
        selector,
        endpoint=endpoint,
        device_candidates=_discovery_is_a_failure(),
        **options,
    )


class TestSimSmoke:
    def test_the_default_board_is_esp32_and_says_it_is_unqualified(self):
        connection = _connect("sim://")
        check(connection.board_id == "esp32-devkit-v1")
        check(connection.port is None)
        check(connection.connection_transport == "sim")
        check(not connection.serial_connection)
        check(not connection.wireless_connection)
        check("unqualified profile" in connection.transport.label)
        result = connection.smoke()
        check([r.kind for r in result.results] == ["hello_ack", "caps_report"])

    def test_the_uno_profile_mirrors_a_firmware_and_refuses_as_it_does(self):
        # Issue #24245: the capability reply does not fit this firmware's
        # frame, so the smoke test fails.  This flips when that is fixed.
        try:
            _connect("sim://uno-r4-wifi", smoke=True)
        except sdk.BoardError as error:
            check(error.command == "capabilities")
            check(error.code is not None)
            check(
                str(error).startswith(
                f"Board VM board rejected capabilities: {error.code} "
            ), str(error)
            )
            check(error.board_message in str(error))
        else:
            raise AssertionError("a refused smoke test passed")
        connection = _connect("sim://uno-r4-wifi")
        check(connection.board_id == "arduino-uno-r4-wifi")
        check("mirrors a firmware" in connection.transport.label)
        kinds = [r.kind for r in connection.smoke(query_caps=False).results]
        check(kinds == ["hello_ack"])

    def test_the_other_profiles_are_unqualified_too(self):
        for profile in ("pico", "pico-w"):
            connection = _connect(f"sim://{profile}")
            check(
                connection.board_id == {
                    "pico": "raspberry-pi-pico",
                    "pico-w": "raspberry-pi-pico-w",
                }[profile]
            )
            check("unqualified profile" in connection.transport.label)

    def test_a_named_board_must_match_the_endpoint(self):
        check(_connect("sim://uno-r4-wifi", "uno-r4-wifi").board_id == "arduino-uno-r4-wifi")
        with raises(ValueError):
            _connect("sim://", "uno-r4-wifi")
        with raises(ValueError):
            _connect("sim://", "no-such-board")

    def test_options_that_name_hardware_are_refused(self):
        for options in (
            {"port": "/dev/never-opened"},
            {"via": "serial"},
            {"pick": True},
            {"flash": True},
            {"firmware_image": "firmware.bin"},
            {"transport": object()},
        ):
            with raises(ValueError):
                _connect("sim://", **options)

    def test_a_simulated_board_cannot_be_flashed(self):
        with raises(ValueError):
            _connect("sim://").flash()

    def test_a_connection_built_directly_opens_the_sim(self):
        connection = sdk.Connection(
            target=sdk.find_target("esp32-devkit-v1"), port=None, endpoint="sim://"
        )
        check(isinstance(connection.session().transport, SimTransport))


class TestSimBackgroundRun:
    def test_a_blink_runs_between_requests_until_it_is_stopped(self):
        with SimTransport("sim://uno-r4-wifi") as board:
            session = Session(transport=board)
            report = session.blink(pin=13, high_ms=250, low_ms=250).results[-1]
            check(report.kind == "run_report")
            check(report.payload["status"] == "running")
            board.events()

            # The board goes on a few slices before each later request.
            seen = []
            for _ in range(6):
                check(session.hello().kind == "hello_ack")
                seen.extend(board.events().listed)
            check("gpio_write:13:high" in seen)
            check("gpio_write:13:low" in seen)

            check(session.stop().kind == "run_report")
            board.events()
            session.hello()
            session.hello()
            check(board.events().listed == ())


class TestSimSensor:
    def test_a_scenario_bme280_is_read_by_the_rust_driver(self):
        connection = _connect(BME280)
        reading = connection.transport.read_bme280(bus=0, address=0x76)
        check(sorted(reading) == ["humidity", "pressure", "temperature"])
        temperature = reading["temperature"]
        check((temperature.unit, temperature.scale) == ("degC", 100))
        check(2400 <= temperature.value <= 2500)
        check(connection.transport.events().listed)

    def test_failures_keep_the_drivers_names(self):
        def kind(endpoint: str, bus: int = 0) -> str:
            with SimTransport(endpoint) as board:
                try:
                    board.read_bme280(bus=bus)
                except SimDeviceError as error:
                    return error.kind
            raise AssertionError("the read succeeded")

        check(kind("sim://uno-r4-wifi") == "board_refused")
        check(kind("sim://esp32") == "unsupported_board")
        check(kind(BME280, bus=5) == "config")
        with raises(ValueError):
            SimTransport(BME280).read_bme280(bus=256)
        with raises(ValueError):
            SimTransport(BME280).read_bme280(address=-1)


class TestSimSensorEffects:
    def test_a_read_ends_a_background_run_and_closes_its_pin(self):
        with SimTransport(BME280) as board:
            session = Session(transport=board)
            session.blink(pin=13, high_ms=250, low_ms=250)
            session.hello()
            check(any(w.startswith("gpio_write:13") for w in board.events().listed))

            board.read_bme280()
            check("gpio_close:13" in board.events().listed)
            session.hello()
            session.hello()
            check(board.events().listed == ())

    def test_a_native_panic_raises_and_closes_the_board(self):
        board = SimTransport("sim://")
        with raises(RuntimeError, match="native_panic"):
            sdk.board_vm_native.sim_panic_probe(board._handle)
        with raises(SimTransportError):
            board.events()
        board.close()
        # The interpreter and the other boards are fine.
        check(SimTransport("sim://").events().listed == ())


class TestSimEndpoint:
    def test_an_endpoint_is_bounded_text_and_never_a_path(self):
        for endpoint in (
            "sim:///etc/hosts",
            "sim://./BUILD",
            "sim://board nowhere",
            "sim://" + "x" * 20_000,
            "uno-r4-wifi",
            7,
        ):
            with raises(ValueError):
                SimTransport(endpoint)

    def test_a_closed_board_and_a_bad_frame_are_transport_errors(self):
        board = SimTransport("sim://")
        check(board.is_open())
        with raises(SimTransportError):
            board.transact(b"\x05\x01\x00")
        with raises(SimTransportError):
            board.transact(b"\x01" * 2000)
        board.close()
        board.close()
        check(not board.is_open())
        with raises(SimTransportError):
            board.events()
        with raises(SimTransportError):
            board.read_bme280()


if __name__ == "__main__":
    _suite = Suite()
    register_namespace(_suite, "board-vm-sim", globals())
    raise SystemExit(run_main(_suite))
