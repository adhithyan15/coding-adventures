# frozen_string_literal: true

require "socket"
require "test_helper"

module CodingAdventures
  module BoardVM
    # A transport in front of a FakeBoard that records every byte and can be
    # told to break.  `fault` maps a request number (1-based) to what happens.
    class FaultyTransport
      attr_reader :board, :sent

      def initialize(board: FakeBoard.new, fault: {})
        @board = board
        @fault = fault
        @sent = []
        @closed = false
      end

      def transact(frame, timeout_ms:)
        @sent << frame
        action = @fault[@sent.length]
        return @board.reply(frame) unless action

        action.call(frame, @board)
      end

      def read(timeout_ms:)
        raise TransportError, "timed out waiting for Board VM response on faulty transport"
      end

      def close
        @closed = true
      end

      def closed?
        @closed
      end
    end

    # Answers every RUN (foreground 0x08, background 0x0A) the way a board
    # answers a request it could not decode: an error with request id 0.
    class UndecodableRunTransport < FaultyTransport
      RUN_TYPES = [0x08, 0x0A].freeze

      def transact(frame, timeout_ms:)
        type, = FakeWire.parse(frame)
        return super unless RUN_TYPES.include?(type)

        @sent << frame
        error = [3, 0, 0xFFFF, 0xFFFF_FFFF].pack("vvvV") + FakeWire.string("frame CRC mismatch")
        FakeWire.frame(type: 0x13, request_id: 0, payload: error,
          flags: FakeWire::IS_RESPONSE | FakeWire::IS_ERROR)
      end
    end

    module Harness
      def connect(transport, board: :uno_r4_wifi)
        BoardVM.connect(board: board, port: "/dev/fake", transport: transport, timeout_ms: 100)
      end
    end

    class TestUserMistakes < Minitest::Test
      include Harness

      def setup
        @transport = FaultyTransport.new
        @board = connect(@transport)
      end

      # The call must fail with a message naming the mistake, and the board must
      # not have heard a single byte.
      def refuse(error_class = ArgumentError, matching = nil, &call)
        error = assert_raises(error_class, &call)
        assert_match(matching, error.message) if matching
        assert_empty @transport.sent, "bytes reached the board before: #{error.message}"
        error
      end

      def test_misspelled_methods_are_plain_no_method_errors
        [
          -> { @board.gpio.wirte(pin: 13, value: :high) },
          -> { @board.gipo },
          -> { @board.led.blnk },
          -> { @board.session.gpio_wrte(pin: 13, value: :high) },
          -> { @board.capabilitys }
        ].each { |call| refuse(NoMethodError) { call.call } }
      end

      def test_respond_to_is_honest_and_nothing_defines_method_missing
        session = @board.session
        [@board, session, @board.gpio, @board.led].each do |object|
          refute object.respond_to?(:wirte)
          assert_raises(NameError) { object.method(:wirte) }
          # No Board VM class (or module mixed into it) defines either hook.
          assert_equal BasicObject, object.class.instance_method(:method_missing).owner
          assert_equal Kernel, object.class.instance_method(:respond_to_missing?).owner
        end
        assert @board.gpio.respond_to?(:write)
        assert_raises(NoMethodError) { session.send(:anything_at_all) }
      end

      def test_wrong_argument_types_and_ranges
        gpio = @board.gpio
        ["13", nil, 13.0, -1, 256, 2**80, :thirteen, [13]].each do |pin|
          refuse(ArgumentError, /pin must/) { gpio.write(pin: pin, value: :high) }
          refuse(ArgumentError, /pin must/) { gpio.read(pin: pin) }
          refuse(ArgumentError, /pin must/) { @board.session.gpio_high(pin: pin, handshake: true) }
        end
        [nil, 2, 255, -1, 1.5, "hgih"].each do |value|
          refuse(ArgumentError, /GPIO write value/) { gpio.write(pin: 13, value: value) }
        end
        [nil, 99, "outpt"].each do |mode|
          refuse(ArgumentError, /GPIO/) { gpio.open(pin: 13, mode: mode) }
        end
        refuse(ArgumentError, /duty must/) { @board.pwm.write(pin: 3, duty: 70_000) }
        refuse(ArgumentError, /duty must/) { @board.pwm.write(pin: 3, duty: "1") }
        refuse(ArgumentError, /sample must/) { @board.dac.write(pin: 14, sample: 4096) }
        refuse(ArgumentError, /high_ms must/) { @board.led.blink(high_ms: -1) }
        refuse(ArgumentError, /budget must/) { @board.led.blink(budget: "fast") }
        refuse(ArgumentError, /program_id must/) { gpio.write(pin: 13, value: 1, program_id: 70_000) }
        refuse(ArgumentError, /duration_ms must/) { @board.time.sleep_ms(0.5) }
        refuse(ArgumentError, /address must/) { @board.i2c.write_u8(address: "0x40", byte: 1) }
        refuse(ArgumentError, /bytes must/) { @board.i2c.write(address: 64, bytes: [1, 300]) }
        refuse(ArgumentError, /timeout_ms must/) { @board.session.stop(timeout_ms: -5) }
        refuse(ArgumentError, /flag/) { @board.session.run(flags: :bakground) }
        refuse(ArgumentError, /boot policy/) { @board.session.store_program(boot_policy: 9) }
        refuse(ArgumentError, /preset/) { @board.led_matrix.frame(preset: :hart) }
        refuse(ArgumentError, /command line/) { @board.session.run_command(nil) }
        refuse(ArgumentError, /handshake must/) { @board.session.gpio_high(pin: 13, handshake: "yes") }
      end

      def test_limits_known_only_to_the_rust_core_are_checked_before_the_handshake
        session = @board.session
        too_long = "x".b * 300
        refuse { session.i2c_write(address: 64, bytes: too_long, handshake: true) }
        refuse { session.storage_write(region: 0, offset: 0, bytes: too_long, query_caps: true) }
      end

      def test_wrong_arity_keywords_and_stray_blocks
        refuse(ArgumentError, /Gpio#write: wrong number/) { @board.gpio.write(13, :high) }
        refuse(ArgumentError, /Gpio#write: missing keyword: :value/) { @board.gpio.write(pin: 13) }
        refuse(ArgumentError, /Gpio#write: unknown keyword: :pinn/) { @board.gpio.write(pin: 13, value: 1, pinn: 2) }
        refuse(ArgumentError, /sleep_ms: wrong number/) { @board.time.sleep_ms }
        refuse(ArgumentError, /Led#blink does not take a block/) { @board.led.blink {} }
        refuse(ArgumentError, /does not take a block/) { @board.session.hello {} }
        refuse(ArgumentError, /does not take a block/) { @board.gpio {} }
        # **options forwarding must not smuggle a typo through.
        refuse(ArgumentError, /unknown keyword: :pim/) { @board.gpio.high(pin: 13, pim: 1) }
      end

      def test_text_commands_with_typos
        session = @board.session
        refuse(UnknownSessionCommandError, /gpio-wrote/) { session.run_command("gpio-wrote 13 high") }
        refuse(ArgumentError, /pin must/) { session.run_command("gpio-write 999 high") }
        refuse(ArgumentError) { session.run_command("gpio-write 13 hgih") }
        refuse(ArgumentError, /unexpected argument/) { session.run_command("hello there") }
      end

      def test_capability_the_board_does_not_advertise
        pico = connect(@transport, board: :pico)
        refuse(UnsupportedCapabilityError, /raspberry_pi_pico does not advertise pwm.write/) do
          pico.session.pwm_write(pin: 3, duty: 10, handshake: true, query_caps: true)
        end
        refuse(UnsupportedCapabilityError, /can.open/) { pico.session.run_command("can-open 0") }
        refuse(UnsupportedBoardError) { pico.pwm.write(pin: 3, duty: 1) }
      end

      def test_the_boards_own_report_overrides_the_registry
        transport = FaultyTransport.new(board: FakeBoard.new(capabilities: %w[gpio.write]))
        session = connect(transport).session
        error = assert_raises(UnsupportedCapabilityError) do
          session.pwm_write(pin: 3, duty: 10, handshake: true, query_caps: true)
        end
        assert_match(/pwm.write/, error.message)
        # HELLO and CAPS_QUERY only: nothing was uploaded or run.
        assert_equal [1, 3], transport.board.request_types
      end

      def test_closed_session_and_connection
        session = @board.session
        session.close
        refuse(SessionClosedError, /Session#hello/) { session.hello }
        refuse(SessionClosedError) { session.gpio_high(pin: 13) }
        @board.session.hello # a new session is fine
        @transport.sent.clear
        live = @board.session
        gpio = @board.gpio
        @board.close
        @board.close
        refute @transport.closed?, "a transport passed in is the caller's"
        refuse(SessionClosedError) { live.hello }
        refuse(SessionClosedError) { @board.session }
        refuse(SessionClosedError) { @board.led }
        refuse(SessionClosedError) { gpio.write(pin: 13, value: 1) }
        refuse(SessionClosedError) { @board.flash! }
      end
    end

    class TestTransportFaults < Minitest::Test
      include Harness

      OPERATION = ->(board) { board.gpio.write(pin: 13, value: :high) }
      # hello, caps, begin, chunk, end, run
      EXCHANGES = 6

      FAULTS = {
        write_raises_io_error: ->(_f, _b) { raise IOError, "stream closed" },
        unplugged: ->(_f, _b) { raise Errno::ENXIO },
        timeout: ->(_f, _b) { raise TransportError, "timed out waiting for Board VM response on fake" },
        closed_mid_exchange: ->(_f, _b) { raise TransportError, "Board VM serial port closed" },
        no_response: ->(_f, _b) {},
        empty: ->(_f, _b) { "".b },
        not_a_string: ->(_f, _b) { 42 },
        garbage: ->(_f, _b) { "\x05\x01garbage\x00".b },
        delimiter_only: ->(_f, _b) { "\x00".b },
        truncated: ->(f, b) { b.reply(f).byteslice(0, 4) + "\x00".b },
        missing_delimiter: ->(f, b) { b.reply(f).chop },
        bit_flip: lambda { |f, b|
          bytes = b.reply(f).dup
          bytes.setbyte(3, bytes.getbyte(3) ^ 0x40)
          bytes
        },
        echo_of_request: ->(f, _b) { f.dup },
        stale_reply_only: ->(_f, b) { b.reply(FakeWire.frame(type: 1, request_id: 999, payload: "".b)) }
      }.freeze

      def test_every_fault_at_every_exchange_raises_and_a_new_session_works
        FAULTS.each do |name, fault|
          (1..EXCHANGES).each do |step|
            # A run-report fault on a blink is tolerated by design; this uses
            # gpio.write, which has no such allowance.
            transport = FaultyTransport.new(fault: {step => fault})
            board = connect(transport)
            assert_raises(TransportError, "#{name} at exchange #{step}") { OPERATION.call(board) }
            assert_equal step, transport.sent.length, "#{name}: kept talking after the fault"

            result = OPERATION.call(board)
            assert_equal "run_report", result.kind, "#{name}: no recovery after exchange #{step}"
          end
        end
      end

      # Regression: this error used to be skipped as a reply to some other
      # request, and Led#blink, which tolerates a run timeout, then returned
      # as if the board had run the program.
      def test_an_undecodable_request_error_is_the_answer_not_a_stale_reply
        {"gpio.write" => OPERATION, "blink" => ->(board) { board.led.blink }}.each do |name, operation|
          transport = UndecodableRunTransport.new
          error = assert_raises(BoardError, "#{name} accepted a refused RUN") { operation.call(connect(transport)) }
          assert_match(/frame CRC mismatch/, error.message, name)
        end
      end

      # The bytes the firmware's own encoder sends for a stored program, which a
      # Rust test in board-vm-device holds to this file (#24275).
      FIRMWARE_REPLIES = File.expand_path(
        "../../../../fixtures/board-vm/protocol/v1/store-program-reply.tsv", __dir__
      )

      def recorded_reply(id)
        row = File.readlines(FIRMWARE_REPLIES, chomp: true).find { |line| line.start_with?("#{id}\t") }
        [row.split("\t").last].pack("H*")
      end

      def test_the_firmwares_store_program_reply_is_accepted
        transport = FakeTransactTransport.new([recorded_reply("STORE_PROGRAM_OK_V1")])

        result = connect(transport).session.store_program(program_id: 1, slot: 2, boot_policy: :run_at_boot)

        assert_equal "store_program", result.decoded_response["message_type"]
        assert_equal 1, result.decoded_response["request_id"]
        assert_equal 1, transport.frames.length
      end

      # Serial transports that are never opened: they note what happens.
      def serial_ports(events)
        lambda do |port:, **|
          board = FakeTransactTransport.new
          board.define_singleton_method(:close) { events << "close #{port}" }
          events << "open #{port}"
          board
        end
      end

      def tool_runner(events)
        runner = FakeRunner.new
        lambda_runner = Object.new
        lambda_runner.define_singleton_method(:call) do |argv, chdir: nil|
          events << "tool"
          runner.call(argv, chdir: chdir)
        end
        lambda_runner
      end

      def test_flash_closes_the_port_first_and_the_next_call_reopens_it
        events = []
        connection = BoardVM.connect(board: :uno_r4_wifi, port: "/dev/fake",
          serial_transport: serial_ports(events), runner: tool_runner(events))
        session = connection.session
        session.hello
        connection.flash!
        session.hello
        connection.close
        connection.close

        assert_equal ["open /dev/fake", "close /dev/fake", "tool", "open /dev/fake", "close /dev/fake"], events
        assert_raises(SessionClosedError) { connection.flash! }
      end

      def test_a_connect_whose_smoke_step_is_refused_closes_the_port_it_opened
        events = []
        ports = serial_ports(events)
        refusing = lambda do |**options|
          board = ports.call(**options)
          board.define_singleton_method(:transact) do |frame, timeout_ms: nil|
            error = [3, 0, 0, 0].pack("vvvV") + FakeWire.string("refused")
            FakeWire.frame(type: 0x13, request_id: 0, payload: error,
              flags: FakeWire::IS_RESPONSE | FakeWire::IS_ERROR)
          end
          board
        end

        assert_raises(BoardError) do
          BoardVM.connect(board: :uno_r4_wifi, port: "/dev/fake", serial_transport: refusing, smoke: true)
        end
        assert_equal ["open /dev/fake", "close /dev/fake"], events
      end

      def test_a_connect_to_a_simulated_board_whose_smoke_is_refused_closes_it
        # The uno-r4-wifi profile cannot answer CAPS_QUERY, so smoke fails.
        GC.disable
        before = ObjectSpace.each_object(SimTransport).to_a
        assert_raises(BoardError) { BoardVM.connect(endpoint: "sim://uno-r4-wifi", smoke: true) }
        built = ObjectSpace.each_object(SimTransport).to_a - before

        assert_equal [false], built.map(&:open?)
      ensure
        GC.enable
      end

      def test_close_leaves_an_injected_transport_open
        closes = []
        board = FakeTransactTransport.new
        board.define_singleton_method(:close) { closes << true }
        connection = BoardVM.connect(board: :uno_r4_wifi, port: "/dev/fake", transport: board)
        connection.session.hello
        connection.close

        assert_empty closes
        assert_raises(SessionClosedError) { connection.session.hello }
      end

      def test_close_closes_a_simulated_board_the_connection_built
        connection = BoardVM.connect(endpoint: "sim://uno-r4-wifi")
        transport = connection.transport
        connection.close

        assert_raises(TransportError) { transport.transact("\x00".b, timeout_ms: 10) }
      end

      def test_flash_leaves_an_injected_transport_open
        events = []
        board = FakeTransactTransport.new
        board.define_singleton_method(:close) { events << "close" }
        connection = BoardVM.connect(board: :uno_r4_wifi, port: "/dev/fake",
          transport: board, runner: tool_runner(events))
        connection.session.hello
        connection.flash!

        assert_equal ["tool"], events
      end

      def test_a_failed_upload_tool_is_not_a_flash
        failed = CommandResult.new(["board-vm"], nil, "New upload port: /dev/elsewhere", "no", 2)
        connection = BoardVM.connect(board: :uno_r4_wifi, port: "/dev/fake", runner: FakeRunner.new([failed]))

        assert_raises(CommandError) { connection.flash! }
        assert_equal "/dev/fake", connection.port
      end

      def test_a_write_only_transport_is_refused_before_anything_is_written
        written = []
        transport = Object.new
        transport.define_singleton_method(:write) { |frame| written << frame }

        [->(b) { b.session.hello }, ->(b) { b.session.store_program }, ->(b) { b.led.blink },
          OPERATION].each do |call|
          error = assert_raises(TransportError) { call.call(connect(transport)) }
          assert_match(/must respond to #transact/, error.message)
        end
        assert_raises(TransportError) do
          BoardVM.connect(board: :uno_r4_wifi, port: "/dev/fake", transport: transport, smoke: true)
        end
        assert_empty written
      end

      def test_an_echoed_store_program_is_not_the_boards_reply
        transport = FaultyTransport.new(fault: {1 => ->(frame, _board) { frame.dup }})
        error = assert_raises(ProtocolError) { connect(transport).session.store_program }
        assert_match(/echoed a request/, error.message)
      end

      def test_an_error_with_request_id_0_is_the_answer_and_another_id_is_not
        error = [3, 0, 0, 0].pack("vvvV") + FakeWire.string("frame CRC mismatch")
        reply = lambda do |id|
          FakeWire.frame(type: 0x13, request_id: id, payload: error,
            flags: FakeWire::IS_RESPONSE | FakeWire::IS_ERROR)
        end

        transport = FaultyTransport.new(fault: {1 => ->(_f, _b) { reply.call(0) }})
        refused = assert_raises(BoardError) { connect(transport).session.hello }
        assert_match(/frame CRC mismatch/, refused.message)

        transport = FaultyTransport.new(fault: {1 => ->(_f, _b) { reply.call(6) }})
        assert_raises(TransportError) { connect(transport).session.hello }
      end

      def test_board_error_response_stops_the_operation
        {program_begin: 5, program_chunk: 6, program_end: 7, run: 8}.each do |command, type|
          transport = FaultyTransport.new(board: FakeBoard.new(reject: type))
          error = assert_raises(BoardError) { OPERATION.call(connect(transport)) }
          assert_equal command, error.command
          assert_match(/no thanks/, error.message)
          assert_equal type, transport.board.request_types.last
          assert error.result.error?
        end
      end

      def test_a_board_cannot_write_to_the_terminal_through_an_exception
        hostile = "a\e[2J\r\nforged\u{9b}31m\u{202e}reversed\u{2066}"
        reply = {"kind" => "error", "payload" => {"code" => 7, "message" => hostile}}
        error = BoardError.new(:run, reply, nil)
        assert_equal hostile, error.decoded_response["payload"]["message"]
        assert_equal "Board VM board rejected run: 7 " \
          'a\u{1B}[2J\u{D}\u{A}forged\u{9B}31m\u{202E}reversed\u{2066}', error.message

        long = {"kind" => "error", "payload" => {"code" => 7, "message" => "x" * 201}}
        assert error = BoardError.new(:run, long, nil)
        assert error.message.end_with?("7 #{"x" * 200}...")
      end

      def test_faulted_program_is_not_success
        board = connect(FaultyTransport.new(board: FakeBoard.new(run_status: 4)))
        error = assert_raises(BoardError) { OPERATION.call(board) }
        assert_match(/faulted/, error.message)
      end

      def test_late_reply_from_an_earlier_session_is_not_accepted
        held = nil
        transport = FaultyTransport.new(fault: {
          1 => lambda { |f, b|
            held = b.reply(f)
            raise TransportError, "timed out waiting for Board VM response on fake"
          },
          2 => ->(_f, _b) { held }
        })
        board = connect(transport)
        assert_raises(TransportError) { board.session.hello }
        assert_raises(TransportError) { board.session.hello }
        assert_equal "hello_ack", board.session.hello.kind
      end

      def test_request_ids_keep_matching_across_the_u16_wrap
        board = connect(FaultyTransport.new)
        session = board.session
        # 65535 is the last id before the counter skips 0 and restarts at 1.
        65_540.times { session.stop }
      end

      def test_random_bytes_never_crash_or_succeed
        random = Random.new(1234)
        2_000.times do |n|
          junk = random.bytes(random.rand(1..80)).delete("\x00") + "\x00".b
          transport = FaultyTransport.new(fault: {1 => ->(_f, _b) { junk }})
          assert_raises(TransportError, "case #{n}: #{junk.inspect}") { connect(transport).session.hello }
        end
      end

      def test_any_single_byte_corruption_is_detected
        clean = FaultyTransport.new
        length = connect(clean).session.hello.response.bytesize
        (0...length).each do |index|
          [0x01, 0x80, 0xFF].each do |mask|
            fault = lambda { |f, b|
              bytes = b.reply(f).dup
              bytes.setbyte(index, bytes.getbyte(index) ^ mask)
              bytes
            }
            board = connect(FaultyTransport.new(fault: {1 => fault}))
            assert_raises(TransportError, "byte #{index} xor #{mask}") { board.session.hello }
          end
        end
      end

      def test_transport_without_transact_or_write
        error = assert_raises(TransportError) { connect(Object.new).session.hello }
        assert_match(/must respond to/, error.message)
      end
    end

    class TestBluetoothFaults < Minitest::Test
      BACKEND = {"status" => "ready", "native_transport" => true}.freeze

      def connect(radio)
        transport = BluetoothTransport.new(
          endpoint: "ble://fake/1/2/3", timeout_ms: 100, backend: BACKEND, native_exchange: radio
        )
        BoardVM.uno_r4_wifi(via: :ble, endpoint: "ble://fake/1/2/3", transport: transport)
      end

      def test_radio_faults_raise_and_the_next_exchange_recovers
        faults = {
          link_lost: -> { raise "bluetooth_transact failed: disconnected" },
          io_error: -> { raise IOError, "adapter removed" },
          nothing: -> {},
          garbage: -> { "junk\x00".b }
        }
        faults.each do |name, fault|
          board = FakeBoard.new
          calls = 0
          connection = connect(lambda do |_endpoint, frame|
            calls += 1
            (calls == 1) ? fault.call : board.reply(frame)
          end)
          assert_raises(TransportError, name.to_s) { connection.session.stop }
          assert_equal "run_report", connection.session.stop.kind, name.to_s
        end
      end
    end

    # The real TCP transport against a loopback server that misbehaves.
    class TestTcpFaults < Minitest::Test
      def serve(*behaviours)
        server = TCPServer.new("127.0.0.1", 0)
        board = FakeBoard.new
        thread = Thread.new do
          behaviours.each do |behaviour|
            client = server.accept
            behaviour.call(client, board)
          rescue IOError, SystemCallError
            nil
          end
        end
        yield "tcp://127.0.0.1:#{server.addr[1]}"
      ensure
        thread&.kill
        thread&.join
        server&.close
      end

      def healthy
        lambda do |client, board|
          while (wire = client.gets("\x00".b))
            client.write(board.reply(wire.b))
          end
        end
      end

      def after_request(reply)
        lambda do |client, _board|
          client.gets("\x00".b)
          client.write(reply) if reply
          client.close
        end
      end

      def connect(endpoint, timeout_ms: 200)
        BoardVM.uno_r4_wifi(via: :wifi, endpoint: endpoint, timeout_ms: timeout_ms)
      end

      def test_close_garbage_short_and_oversized_replies_then_recovery
        faults = {
          closed: after_request(nil),
          short: after_request("\x05\x01\x02".b),
          garbage: after_request("junk\x00".b),
          oversized: after_request("a".b * 70_000),
          silent: ->(client, _b) { client.read }
        }
        faults.each do |name, fault|
          serve(fault, healthy) do |endpoint|
            board = connect(endpoint)
            assert_raises(TransportError, name.to_s) { board.session.stop }
            assert_equal "run_report", board.session.stop.kind, name.to_s
            board.close
          end
        end
      end

      def test_peer_that_stops_reading_times_out_the_write
        serve(->(_client, _board) { sleep }) do |endpoint|
          transport = TcpTransport.new(endpoint: endpoint, timeout_ms: 200)
          error = assert_raises(TransportError) { transport.write("x".b * (64 * 1024 * 1024)) }
          assert_match(/timed out writing/, error.message)
          transport.close
        end
      end

      def test_refused_connection_and_unresolvable_host
        server = TCPServer.new("127.0.0.1", 0)
        port = server.addr[1]
        server.close
        ["tcp://127.0.0.1:#{port}", "tcp://no-such-host.invalid:1"].each do |endpoint|
          assert_raises(TransportError) { connect(endpoint).session.hello }
        end
      end
    end
  end
end
