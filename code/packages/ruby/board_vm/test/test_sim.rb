# frozen_string_literal: true

require_relative "test_helper"

# `sim://`: the Rust virtual board, driven by this SDK (issue #24254).
#
# Every test names its board with an explicit sim:// endpoint.  Nothing here
# may look for, list or open a serial port: every connect is handed a device
# discovery that fails the test if it is ever called.
class SimEndpointTest < Minitest::Test
  BoardVM = CodingAdventures::BoardVM

  BME280 = "sim://board uno-r4-wifi\n" \
    "i2c 0 0x76 bme280 seed=7 temperature_centi_c=2400..2500"

  # Listing the host's devices is a failure.  It is not a StandardError, so no
  # rescue on the way can swallow it.
  class Discovered < Exception; end # rubocop:disable Lint/InheritException

  NO_DISCOVERY = -> { raise Discovered, "a sim:// connection looked for a device" }

  def connect(endpoint, runner: FakeRunner.new, **options, &block)
    BoardVM.connect(
      endpoint: endpoint, runner: runner, device_discovery: NO_DISCOVERY, **options, &block
    )
  end

  RESET_ROWS = File.expand_path("../../../../fixtures/board-vm/reset-vm/sim.tsv", __dir__)

  # gpio.open(13, output), then return the handle.  Unlike upload_gpio_open it
  # leaves nothing on the VM stack, so it can be run again.
  OPEN_D13 = [0x12, 13, 0x12, 1, 0x40, 1, 0x50].pack("C*").freeze

  def open_and_keep(session)
    session.upload(module_bytes: session.raw_module(code: OPEN_D13, max_stack: 2))
    run_keeping(session)
  end

  def run_keeping(session)
    session.run(reset_vm: false, keep_handles: true, background: false)
  end

  # The control: what RESET_VM is being asked to undo.
  def test_without_a_reset_the_kept_pin_is_in_the_way
    connection = connect("sim://board esp32")
    open_and_keep(connection.session)
    error = assert_raises(BoardVM::BoardError) { run_keeping(connection.session) }
    assert_includes error.message, "resource busy while kept handles"
    connection.close
  end

  # upload_gpio_open leaves the handle on the stack as well as returning it.
  def test_a_run_refused_for_its_stack_depth_says_so
    connection = connect("sim://board esp32")
    connection.session.upload_gpio_open(pin: 13, mode: :output)
    run_keeping(connection.session)
    error = assert_raises(BoardVM::BoardError) { run_keeping(connection.session) }
    assert_includes error.message, "entry stack depth 1, expected 0"
    connection.close
  end

  # RESET_VM end to end (#24250), the rows every SDK runs.
  def test_a_reset_releases_what_a_program_kept_open
    lines = File.readlines(RESET_ROWS, chomp: true)
    assert_equal "# bvm-reset-vm-v2", lines.first
    rows = lines.grep_v(/\A(#|id\t)/).map { |line| line.split("\t") }
    assert_equal 3, rows.length

    rows.each do |name, scenario, closes, reply|
      connection = connect("sim://#{scenario.tr("|", "\n")}")
      session = connection.session
      open_and_keep(session)
      assert_equal ["gpio_open:13:output"], connection.transport.events.listed, name

      if reply == "ok"
        session.reset_vm
      else
        error = assert_raises(BoardVM::BoardError, name) { session.reset_vm }
        assert_includes error.message, reply
      end
      events = connection.transport.events.listed
      assert_equal closes, events.grep(/\Agpio_close/).join(";"), "#{name}: #{events}"

      # A new program can open it, whatever the reset had to report.
      open_and_keep(session)
      assert_includes connection.transport.events.listed, "gpio_open:13:output", name
      connection.close
    end
  end

  # The control for the tests above: without sim://, this discovery is used.
  def test_the_injected_discovery_is_the_one_a_hardware_connection_uses
    assert_raises(Discovered) do
      BoardVM.connect(board: :pico, runner: FakeRunner.new, device_discovery: NO_DISCOVERY)
    end
  end

  # A hardware connection given a `device:` name looks it up in what the
  # injected discovery lists, and takes its port.
  def test_a_device_named_by_id_is_resolved_through_the_injected_discovery
    listed = [{"id" => "bench", "port" => "/dev/never-opened"}]

    connection = BoardVM.connect(
      board: :pico, device: "bench", runner: FakeRunner.new, device_discovery: -> { listed }
    )

    assert_equal "/dev/never-opened", connection.port
  end

  def test_the_default_board_is_esp32_and_says_it_is_unqualified
    connection = connect("sim://")

    assert_equal :esp32_devkit_v1, connection.board
    assert_nil connection.port
    assert_equal "sim", connection.connection_transport
    refute connection.serial_connection?
    refute connection.wireless_connection?
    assert_includes connection.transport.label, "unqualified profile"
    assert_equal [:hello, :capabilities], connection.smoke!.results.map(&:command)
  end

  def test_the_uno_profile_mirrors_a_firmware_and_refuses_as_it_does
    # Issue #24245: the capability reply does not fit this firmware's frame,
    # so a smoke test fails here as it does on the board. Both assertions of
    # the refusal flip when that is fixed.
    assert_raises(BoardVM::BoardError) { connect("sim://uno-r4-wifi", smoke: true) }
    connection = connect("sim://uno-r4-wifi")

    assert_equal :uno_r4_wifi, connection.board
    assert_includes connection.transport.label, "mirrors a firmware"
    assert_equal "hello_ack", connection.smoke!(query_caps: false).results.first.decoded_response["kind"]
    assert_raises(BoardVM::BoardError) { connection.session.capabilities }
  end

  def test_the_other_profiles_are_unqualified_too
    {"pico" => :raspberry_pi_pico, "pico-w" => :raspberry_pi_pico_w}.each do |profile, board|
      connection = connect("sim://#{profile}")

      assert_equal board, connection.board
      assert_includes connection.transport.label, "unqualified profile"
    end
  end

  def test_a_block_gets_the_connection
    seen = nil
    connect("sim://") { |connection| seen = connection.board }

    assert_equal :esp32_devkit_v1, seen
  end

  def test_a_named_board_must_match_the_endpoint
    assert_equal :uno_r4_wifi, connect("sim://uno-r4-wifi", board: :uno_r4_wifi).board
    assert_raises(ArgumentError) { connect("sim://", board: :uno_r4_wifi) }
    assert_raises(BoardVM::UnsupportedBoardError) { connect("sim://", board: :no_such_board) }
  end

  def test_options_that_name_hardware_are_refused
    [
      {port: "/dev/never-opened"}, {via: :serial}, {pick: true}, {flash: true},
      {devices: []}, {transport: Object.new}, {firmware_image: "firmware.bin"}
    ].each do |options|
      assert_raises(ArgumentError, options.keys.join) { connect("sim://", **options) }
    end
  end

  def test_a_simulated_board_cannot_be_flashed
    runner = FakeRunner.new
    connection = connect("sim://", runner: runner)

    assert_raises(BoardVM::UnsupportedBoardError) { connection.flash! }
    assert_empty runner.calls
  end

  def test_a_connection_built_directly_opens_the_sim
    connection = BoardVM::Connection.new(
      board: :esp32_devkit_v1, port: nil, cargo_workspace: ".", runner: FakeRunner.new,
      transport: nil, connection_option: nil, endpoint: "sim://",
      baud_rate: 115_200, timeout_ms: 600
    )

    assert_equal "hello_ack", connection.smoke!(query_caps: false).results.first.decoded_response["kind"]
    assert_instance_of BoardVM::SimTransport, connection.transport
  end

  def test_a_blink_runs_between_requests_until_it_is_stopped
    connection = connect("sim://uno-r4-wifi")
    board = connection.transport
    session = connection.session
    report = session.blink(pin: 13, high_ms: 250, low_ms: 250).results.last
    assert_equal "running", report.decoded_response.dig("payload", "status")
    board.events

    # The board goes on a few slices before each later request.
    seen = []
    6.times do
      session.hello
      seen.concat(board.events.listed)
    end
    assert_includes seen, "gpio_write:13:high"
    assert_includes seen, "gpio_write:13:low"

    session.stop
    board.events
    2.times { session.hello }
    assert_empty board.events.listed
  end

  def test_a_scenario_bme280_is_read_by_the_rust_driver
    connection = connect(BME280)
    reading = connection.transport.read_bme280(bus: 0, address: 0x76)

    assert_equal %w[humidity pressure temperature], reading.keys.sort
    temperature = reading.fetch("temperature")
    assert_equal ["degC", 100], [temperature.unit, temperature.scale]
    assert_includes 2400..2500, temperature.value
    refute_empty connection.transport.events.listed
  end

  def test_sensor_failures_keep_the_drivers_names
    kind = lambda do |endpoint, bus: 0|
      BoardVM::SimTransport.new(endpoint).read_bme280(bus: bus)
      flunk "the read succeeded"
    rescue BoardVM::SimDeviceError => e
      e.kind
    end

    assert_equal :board_refused, kind.call("sim://uno-r4-wifi")
    assert_equal :unsupported_board, kind.call("sim://esp32")
    assert_equal :config, kind.call(BME280, bus: 5)
    assert_raises(ArgumentError) { BoardVM::SimTransport.new(BME280).read_bme280(bus: 256) }
    assert_raises(ArgumentError) { BoardVM::SimTransport.new(BME280).read_bme280(address: -1) }
  end

  def test_a_read_ends_a_background_run_and_closes_its_pin
    session = connect(BME280).session
    board = session.connection.transport
    session.blink(pin: 13, high_ms: 250, low_ms: 250)
    session.hello
    assert(board.events.listed.any? { |word| word.start_with?("gpio_write:13") })

    board.read_bme280
    assert_includes board.events.listed, "gpio_close:13"
    2.times { session.hello }
    assert_empty board.events.listed
  end

  def test_a_native_panic_raises_and_closes_the_board
    link = BoardVM::Native::SimLink.new
    link.open("sim://")
    error = assert_raises(RuntimeError) { link.panic_probe }
    assert_includes error.message, "native_panic"
    assert_raises(RuntimeError) { link.events }
    link.close
    # The process and other boards are fine.
    assert_empty BoardVM::SimTransport.new.events.listed
  end

  def test_an_endpoint_is_bounded_text_and_never_a_path
    [
      "sim:///etc/hosts", "sim://./BUILD", "sim://board nowhere",
      "sim://#{"x" * 20_000}", "uno-r4-wifi", 7
    ].each do |endpoint|
      assert_raises(ArgumentError) { BoardVM::SimTransport.new(endpoint) }
    end
  end

  def test_a_closed_board_and_a_bad_frame_are_transport_errors
    board = BoardVM::SimTransport.new
    assert board.open?
    assert_raises(BoardVM::TransportError) { board.transact("\x05\x01\x00") }
    assert_raises(BoardVM::TransportError) { board.transact("\x01" * 2000) }
    board.close
    board.close
    refute board.open?
    assert_raises(BoardVM::TransportError) { board.events }
    assert_raises(BoardVM::TransportError) { board.read_bme280 }
  end
end
