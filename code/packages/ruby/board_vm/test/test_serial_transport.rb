# frozen_string_literal: true

require_relative "test_helper"
# PTYs are a Unix facility.
require_relative "pty_board" unless Gem.win_platform?

# The serial transport over the real native link, with a fake board behind a
# pseudo-terminal.  Every fault is followed by a good exchange, and each has a
# control showing the same request succeeding without it.
class SerialTransportOnAPtyTest < Minitest::Test
  BoardVM = CodingAdventures::BoardVM

  def setup
    skip "no PTY on this platform" if Gem.win_platform?
    @board = PtyBoard.new
    @transport = BoardVM::SerialTransport.new(
      port: @board.path,
      timeout_ms: 600,
      console_prefix: "#BVM",
      settle_ms: 0,
      pseudo_terminal: true
    )
    @session = BoardVM::Connection.new(
      board: :pico, port: @board.path, cargo_workspace: ".", runner: FakeRunner.new,
      transport: @transport, connection_option: nil, endpoint: nil,
      baud_rate: 115_200, timeout_ms: 600
    ).session
  end

  def teardown
    @transport&.close
    @board&.close
  end

  # Arm one native entry point and call it: it must raise, not abort.
  def assert_native_panic(entry, error_class = RuntimeError)
    BoardVM::Native.serial_panic_arm(entry)
    error = assert_raises(error_class, entry) { yield }
    assert_includes error.message, "native_panic", entry
  end

  def test_a_native_panic_at_each_serial_entry_raises_and_closes_the_link
    open_link = lambda do |link = BoardVM::Native::SerialLink.new|
      link.open(@board.path, 115_200, 600, "", 0, true)
      link
    end
    assert_native_panic("open") { open_link.call }
    assert_native_panic("assemble") { BoardVM::Native.assemble("halt", 0) }
    calls = {
      "transact" => ->(link) { link.transact("\x00".b, 600) },
      "ping" => ->(link) { link.ping(600) },
      "is_open" => ->(link) { link.open? },
      "close" => ->(link) { link.close }
    }
    calls.each do |entry, call|
      link = open_link.call
      assert link.open?, entry
      assert_native_panic(entry) { call.call(link) }
      refute link.open?, "#{entry}: still open"
      error = assert_raises(RuntimeError) { link.ping(600) }
      assert_includes error.message, "closed", entry
      # The same object opens again, and the process is fine.
      open_link.call(link).ping(600)
      link.close
    end
  end

  def test_a_native_panic_through_the_transport_reads_as_closed
    @session.hello
    BoardVM::Native.serial_panic_arm("transact")
    error = assert_raises(BoardVM::TransportError) { @session.hello }
    assert_includes error.message, "native_panic"
    refute @transport.open?
    assert_equal "hello_ack", @session.hello.kind
  end

  def test_a_session_runs_and_ping_drains_the_line
    refute @transport.open?
    assert_equal "hello_ack", @session.hello.kind
    assert @transport.open?
    assert_equal "caps_report", @session.capabilities.kind
    @session.upload(module_bytes: BoardVM::Workloads.toggle(10).to_module)
    assert_equal "run_report", @session.run(background: false).kind
    assert @transport.ping
    @transport.close
    refute @transport.open?
    @transport.close
    # A closed transport opens, in step, again.
    assert_equal "hello_ack", @session.hello.kind
  end

  def test_a_dirty_line_at_start_is_ignored
    @board.inject(:dirty, type: PtyBoard::HELLO)
    assert_equal "hello_ack", @session.hello.kind
    assert_dirt_was_sent(:dirty)
  end

  def test_console_text_between_frames_is_dropped
    assert_equal "caps_report", @session.capabilities.kind
    @board.inject(:chatter)
    assert_equal "caps_report", @session.capabilities.kind
    assert_dirt_was_sent(:chatter)
  end

  def assert_dirt_was_sent(fault)
    refute @board.faults_pending?, "the fault was never used"
    assert_equal [fault], @board.emitted.map(&:first)
    assert_operator @board.emitted.sum(&:last), :>, 0
  end

  # Bad arguments are refused before anything owned exists (rb_raise would
  # jump over it), with the classes Ruby callers expect.
  def test_native_arguments_are_checked
    link = BoardVM::Native::SerialLink.new
    assert_raises(TypeError) { link.open(1, 115_200, 10, "", 0, false) }
    assert_raises(TypeError) { link.open("p", 115_200, 10, 1, 0, false) }
    assert_raises(ArgumentError) { link.open("p\0q", 115_200, 10, "", 0, false) }
    assert_raises(ArgumentError) { link.open("p", -1, 10, "", 0, false) }
    assert_raises(ArgumentError) { link.open("p", 1 << 40, 10, "", 0, false) }
    assert_raises(ArgumentError) { link.open("p", 1, 1.5, "", 0, false) }
    assert_raises(ArgumentError) { link.open("\xff".b, 1, 10, "", 0, false) }
    assert_raises(TypeError) { link.transact(nil, 10) }
    assert_raises(ArgumentError) { link.ping(-1) }
    error = assert_raises(RuntimeError) { link.ping(10) }
    assert_match(/closed/, error.message)
    assert_raises(TypeError) { BoardVM::Native.assemble(nil, 0) }
    assert_raises(ArgumentError) { BoardVM::Native.assemble("halt", 300) }
    assert_raises(RuntimeError) { BoardVM::Native.assemble("bogus", 0) }
  end

  def test_an_interrupt_during_a_wait_is_raised_and_the_link_survives
    @session.capabilities
    @board.inject(:silent)
    waiting = Thread.new do
      @session.capabilities
      :answered
    rescue Interrupt
      :interrupted
    end
    sleep 0.2
    waiting.raise(Interrupt)
    assert_equal :interrupted, waiting.value
    assert_equal "caps_report", @session.capabilities.kind
  end

  # The collector runs with Ruby's lock held, so a link nobody closed is shut
  # at once; only `close` waits for the line to go quiet.
  def test_collecting_an_unclosed_link_does_not_wait_for_quiet
    boards = Array.new(3) { PtyBoard.new }
    open_link = lambda do |board|
      link = BoardVM::Native::SerialLink.new
      link.open(board.path, 115_200, 600, "#BVM", 0, true)
      board.noise!
      link
    end
    clock = -> { Process.clock_gettime(Process::CLOCK_MONOTONIC) }

    # Control: closing by hand waits out the noise (up to 1 s). The line counts
    # as quiet after 50 ms, and a busy machine can hold the noise process back
    # that long, so it has three tries.
    waits = Array.new(3).lazy.map do
      link = open_link.call(boards[0])
      started = clock.call
      link.close
      waited = clock.call - started
      boards[0].hush!
      waited
    end
    assert waits.any? { |waited| waited >= 0.9 }, "close never waited for the noisy line"

    Thread.new { boards.drop(1).each { |board| open_link.call(board) } }.join
    started = clock.call
    GC.start
    # Finalisers of native objects run just after the collection.
    100.times { Object.new }
    assert_operator clock.call - started, :<, 0.9

    # The ports really were closed: an open port is held exclusively.
    reopened = boards.drop(1).count do |board|
      board.hush!
      link = BoardVM::Native::SerialLink.new
      link.open(board.path, 115_200, 600, "#BVM", 0, true)
      link.close
      true
    rescue RuntimeError
      false
    end
    assert_operator reopened, :>=, 1, "nothing was collected, so nothing was measured"
  ensure
    boards&.each(&:close)
  end

  def test_a_stale_answer_is_refused_and_the_next_exchange_is_clean
    @session.capabilities
    @board.inject(:stale)
    error = assert_raises(BoardVM::TransportError) { @session.capabilities }
    assert_match(/answers request \d+, not \d+/, error.message)
    refute @transport.open?
    assert_equal "caps_report", @session.capabilities.kind
  end

  def test_a_flood_of_console_text_cannot_hold_a_request
    @session.capabilities
    @board.inject(:flood)
    assert_raises(BoardVM::TransportError) { @session.capabilities }
    assert_equal "caps_report", @session.capabilities.kind
  end

  def test_a_silent_board_times_out
    @session.capabilities
    @board.inject(:silent)
    started = Process.clock_gettime(Process::CLOCK_MONOTONIC)
    error = assert_raises(BoardVM::TransportError) { @session.run(background: false) }
    assert_match(/timed out waiting for Board VM response/, error.message)
    assert_operator Process.clock_gettime(Process::CLOCK_MONOTONIC) - started, :<, 5.0
    assert_equal "run_report", @session.run(background: false).kind
  end

  def test_bytes_that_are_no_frame_are_refused
    @session.capabilities
    @board.inject(:garbage)
    assert_raises(BoardVM::TransportError) { @session.capabilities }
    assert_equal "caps_report", @session.capabilities.kind
  end

  def test_a_write_to_an_unplugged_board_fails
    @session.capabilities
    @board.unplug
    assert_raises(BoardVM::TransportError) { @session.capabilities }
  end

  def test_a_board_that_never_answers_says_so_at_start
    @board.mute!
    error = assert_raises(BoardVM::TransportError) { @transport.open }
    assert_match(/the board sent nothing/, error.message)
    refute @transport.open?
  end

  def test_a_missing_port_is_an_open_error
    missing = BoardVM::SerialTransport.new(port: "/nonexistent/tty", settle_ms: 0)
    error = assert_raises(BoardVM::TransportError) { missing.transact("\x01\x00".b) }
    assert_match(/nonexistent/, error.message)
  end

  def test_other_threads_run_while_the_board_is_waited_for
    @session.capabilities
    @board.inject(:silent)
    ticks = 0
    ticker = Thread.new do
      loop do
        ticks += 1
        sleep 0.01
      end
    end
    assert_raises(BoardVM::TransportError) { @session.capabilities }
    ticker.kill.join
    assert_operator ticks, :>, 10
  end
end

# The transport's own rules, with a fake link.
class SerialTransportWithAFakeLinkTest < Minitest::Test
  BoardVM = CodingAdventures::BoardVM

  class FakeLink
    attr_reader :calls

    def initialize(fail_on: nil)
      @fail_on = fail_on
      @calls = []
      @open = false
    end

    def open(*arguments)
      record(:open, arguments)
      @open = true
    end

    def transact(frame, timeout_ms)
      record(:transact, [frame, timeout_ms])
      "reply".b
    end

    def ping(timeout_ms)
      record(:ping, [timeout_ms])
      true
    end

    def open?
      @open
    end

    def close
      @open = false
      record(:close, [])
    end

    private

    def record(name, arguments)
      @calls << [name, *arguments]
      raise "#{name} broke" if @fail_on == name
    end
  end

  def test_it_opens_once_and_passes_its_settings
    link = FakeLink.new
    transport = BoardVM::SerialTransport.new(port: "p", baud_rate: 9600, timeout_ms: 7, link: link)
    assert_equal "reply", transport.transact("a")
    assert_equal "reply", transport.transact("b", timeout_ms: 8.5)
    assert transport.ping(timeout_ms: 3)
    assert_equal [:open, "p", 9600, 7, "", 2000, false], link.calls.first
    assert_equal [[:transact, "a", 7], [:transact, "b", 9], [:ping, 3]], link.calls.drop(1)
  end

  def test_every_link_failure_is_a_transport_error
    %i[open transact ping].each do |name|
      transport = BoardVM::SerialTransport.new(port: "p", link: FakeLink.new(fail_on: name))
      error = assert_raises(BoardVM::TransportError) do
        (name == :ping) ? transport.ping : transport.transact("a")
      end
      assert_match(/#{name} broke/, error.message)
    end
  end

  def test_the_default_connection_builds_this_transport
    connection = BoardVM::Connection.new(
      board: :pico, port: "/nonexistent/tty", cargo_workspace: ".", runner: FakeRunner.new,
      transport: nil, connection_option: nil, endpoint: nil,
      baud_rate: 115_200, timeout_ms: 100, settle_ms: 0, console_prefix: "#BVM"
    )
    error = assert_raises(BoardVM::TransportError) { connection.session.hello }
    assert_match(/Board VM serial port \/nonexistent\/tty/, error.message)
    assert_kind_of BoardVM::SerialTransport, connection.transport
  end
end
