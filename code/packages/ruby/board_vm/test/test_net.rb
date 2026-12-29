# frozen_string_literal: true

require_relative "test_helper"
require "open3"
require "rbconfig"

# The panic net: every method the extension defines raises, and none aborts
# (#24263).
#
# A panic that unwinds into Ruby's C frames kills the process.  The extension
# wraps every method where it is defined (ext/board_vm_native/src/net.rs).
# Each wrapper trips the panic probe under the method's own label, so arming
# that label makes exactly that method panic.  The tests here go through
# *every* method defined in C under +Native+, so a new one that is not netted
# fails them: it does not raise +native_panic+ when armed.
#
# The probe exists only in a panic-probe build, which is what +rake test+
# compiles; +rake release_check+ shows a release library has none.
class TestPanicNet < Minitest::Test
  Native = CodingAdventures::BoardVM::Native
  SOURCES = File.expand_path("../ext/board_vm_native/src", __dir__)
  # The C functions that are not methods: the extension's entry point, and the
  # two callbacks that run work with the global lock released.
  ALLOWED_C_FUNCTIONS = %w[Init_board_vm_native run released].freeze

  def classes
    Native.constants.map { |name| Native.const_get(name) }.grep(Class).sort_by(&:name)
  end

  # [label, call] for every method that Rust defines.
  def exported
    functions = Native.singleton_methods(false)
      .select { |name| Native.method(name).source_location.nil? }
      .map { |name| entry("Native.#{name}", Native.method(name)) }
    functions + classes.flat_map do |klass|
      owner = klass.name.split("::").last
      names = klass.instance_methods(false) + klass.private_instance_methods(false)
      object = klass.allocate
      methods = names.map { |name| object.method(name) }
        .select { |method| method.source_location.nil? }
        .map { |method| entry("#{owner}##{method.name}", method) }
      methods + [["#{owner}.allocate", -> { klass.allocate }]]
    end
  end

  # A call with as many nils as the method takes: a netted method panics
  # before it looks at them.
  def entry(label, method)
    [label, -> { method.call(*Array.new([method.arity, 0].max)) }]
  end

  # Arm and call each method; the labels of those that did not raise the panic.
  def unnetted(entries, arm_as: ->(label) { label })
    entries.reject do |label, call|
      Native.serial_panic_arm(arm_as.call(label))
      begin
        call.call
        false
      rescue RuntimeError => e
        e.message.start_with?("native_panic: #{label} panicked: panic probe at")
      rescue ArgumentError, TypeError
        false
      end
    end.map(&:first)
  ensure
    Native.serial_panic_arm("")
  end

  def assert_raises_panic(probe)
    Native.serial_panic_arm(probe)
    error = assert_raises(RuntimeError) { yield }
    assert_match(/\Anative_panic: /, error.message, probe)
    assert_match(/\A[[:print:]]*\z/, error.message, "the message is not escaped")
  end

  def test_every_method_turns_a_panic_into_an_error
    entries = exported
    labels = entries.map(&:first)
    # The controls: the enumeration sees each family of method.
    %w[
      Native.bluetooth_transact Native.discover_devices Native.assemble
      Session#initialize Session#hello_wire Session#decode_response
      Session#blink_upload_run_frames Session.allocate
      SerialLink#open SerialLink.allocate SimLink#open SimLink.allocate
    ].each { |label| assert_includes labels, label }
    assert_operator labels.size, :>=, 75

    assert_empty unnetted(entries)
    # The process lives and the extension works.
    refute_nil Native::Session.new.caps_query_wire
  end

  # The negative control: with the probe armed under another name the method
  # returns normally, as one outside the net would.
  def test_the_enumeration_refuses_a_method_that_does_not_panic
    entries = [entry("Native.known_targets", Native.method(:known_targets))]
    assert_equal ["Native.known_targets"], unnetted(entries, arm_as: ->(_) { "nothing" })
  end

  def test_framing_and_decode_response_raise_and_then_work
    link = Native::SimLink.new
    link.open("sim://")
    session = Native::Session.new
    request = Native::Session.new.hello_wire("net-test", 7)
    response = link.transact(request)
    assert_raises_panic("Session#hello_wire") { session.hello_wire("net-test", 7) }
    assert_raises_panic("Session#decode_response") { session.decode_response(response) }
    assert_equal request, session.hello_wire("net-test", 7)
    assert_equal "hello_ack", session.decode_response(response).fetch("kind")
    link.close
  end

  def test_a_panic_while_the_global_lock_is_released_raises_on_the_ruby_side
    link = Native::SimLink.new
    assert_raises_panic("without_gvl") { link.open("sim://") }
    # The lock is held again: Ruby and its other threads still run.
    worker = Thread.new { link.open("sim://") }
    assert worker.join(30), "another thread did not run"
    link.close
  end

  # Run +script+ in a Ruby of its own, with the extension loaded: what would
  # abort the process must not abort the test run.
  def in_a_child(script)
    lib = File.expand_path("../lib", __dir__)
    preamble = 'require "coding_adventures_board_vm"; native = CodingAdventures::BoardVM::Native; '
    Open3.capture3(RbConfig.ruby, "-I", lib, "-e", preamble + script)
  end

  def test_a_panic_at_open_is_not_reported_as_a_bad_argument
    bvm = CodingAdventures::BoardVM
    bvm::Native.serial_panic_arm("SimLink#open")
    error = assert_raises(RuntimeError) { bvm::SimTransport.new("sim://") }
    assert_match(/\Anative_panic: SimLink#open panicked/, error.message)
    # The control: a refused endpoint is still a bad argument.
    assert_raises(ArgumentError) { bvm::SimTransport.new("sim://board nowhere") }
  end

  # A finaliser is called by the collector, from C: ruby-bridge's free
  # function must net it.
  def test_a_panic_while_a_session_is_collected_does_not_abort
    out, err, status = in_a_child(<<~RUBY)
      native.serial_panic_arm("Session.drop")
      1000.times { native::Session.new }
      3.times { GC.start }
      puts "alive"
    RUBY
    assert status.success?, "#{status}: #{err}"
    assert_equal "alive\n", out
    # The control: a session really was dropped, and its drop panicked.
    assert_includes err, "panic probe at Session.drop"
  end

  # An interrupt that arrives while the lock is released is served in place of
  # whatever the work gave, a panic included: the panic must still be said.
  def test_a_panic_under_a_pending_interrupt_is_reported
    skip "no PTY on this platform" if Gem.win_platform?
    out, err, status = in_a_child(<<~RUBY)
      require "pty"
      Interrupted = Class.new(StandardError)
      board, line = PTY.open # nothing answers, so opening waits its timeout
      native.serial_panic_arm("after_without_gvl")
      caller = Thread.current
      # What the board reads was sent from inside the open, with Ruby's lock
      # released: the interrupt cannot land before the call, however late
      # either thread runs. The long timeout keeps it from landing after.
      interrupter = Thread.new do
        board.readpartial(1)
        caller.raise(Interrupted, "stop")
      end
      begin
        native::SerialLink.new.open(line.path, 115_200, 5_000, "", 0, true)
      rescue Interrupted
        puts "interrupted"
      end
      interrupter.join
    RUBY
    assert status.success?, "#{status}: #{err}"
    assert_equal "interrupted\n", out
    assert_includes err, "native_panic while an interrupt was served, not raised: panic probe at after_without_gvl"
  end

  # `rb_raise` is a longjmp: one made while a body holds a Vec or a String
  # leaks it, and the caller chooses its size. So only net.rs raises, or calls
  # what raises from inside (ruby-bridge's conversions among them).
  RAISING = /\b(rb_raise|rb_exc_raise|rb_jump_tag|rb_num2\w+|rb_string_value\w*|
    rb_funcall\w*|rb_check_\w+|rb_convert_\w+|rb_hash_aref|rb_hash_lookup\w*|
    rb_ary_\w+|str_from_rb|bytes_from_rb|vec_str_from_rb|f64_from_rb|array_len|
    raise_\w+)\b/x

  def raising_calls(code)
    code.gsub(%r{//[^\n]*}, "").scan(RAISING).flatten.uniq
  end

  def test_only_the_net_raises
    sources.each do |path, code|
      next if path.end_with?("net.rs")

      assert_equal [], raising_calls(code), path
    end
    # Controls: it sees them where they are, and in a new place.
    assert_includes raising_calls(sources.find { |path, _| path.end_with?("net.rs") }.last),
      "rb_exc_raise"
    assert_equal %w[raise_arg_error], raising_calls('ruby_bridge::raise_arg_error("no");')
  end

  # Each call is refused while the body holds a copy of 64 KiB the caller
  # chose. A jump over it would lose it every time: 2000 calls, 128 MiB each.
  REJECTED = {
    "a later argument out of range" => "s.spi_transfer_module(1, big, 999, 8)",
    "a later argument of another kind" => "s.raw_module(0, 8, big, 1)",
    "the library's own refusal" => "s.spi_transfer_module(1, big, 1, 8)",
    "a later element of another kind" => "native.classify_devices([big, 5])",
    "a later hash value of another kind" => 'native.bluetooth_endpoint_candidates([{"id" => big, "name" => 5}])'
  }.freeze

  def test_a_rejected_call_leaks_nothing
    skip "needs ps" if Gem.win_platform?
    REJECTED.each do |name, call|
      out, err, status = in_a_child(<<~RUBY)
        s = native::Session.new
        big = ("x" * 65_536).b
        rss = -> { `ps -o rss= -p \#{Process.pid}`.to_i }
        refused = lambda do |_|
          #{call}
          abort "accepted"
        rescue ArgumentError, TypeError, RuntimeError
          nil
        end
        200.times(&refused)
        GC.start
        before = rss.call
        2000.times(&refused)
        GC.start
        puts rss.call - before
      RUBY
      assert status.success?, "#{name}: #{status}: #{err}"
      assert_operator Integer(out), :<, 40 * 1024, "#{name}: KiB grown"
    end
  end

  # An Array is asked for where one is needed, and nothing else is read as one.
  def test_what_is_no_array_is_refused
    assert_raises(ArgumentError) { CodingAdventures::BoardVM::Native.classify_devices("abc") }
  end

  # An element's `to_str` is Ruby code: it may empty the Array being read,
  # collect, and fill the freed slots. What is still to be converted must
  # survive that. A child, since what went wrong here crashed.
  def test_an_array_emptied_while_it_is_read_is_still_read_whole
    out, err, status = in_a_child(<<~'RUBY')
      paths = []
      emptying = Object.new
      emptying.define_singleton_method(:to_str) do
        paths.clear
        GC.start
        10_000.times { |i| "junk#{i}" * 8 }
        GC.start
        "/dev/cu.usbmodem0"
      end
      paths << emptying
      1.upto(80) { |i| paths << +"/dev/cu.usbmodem#{i}#{"2" * 40}" }
      found = native.classify_devices(paths).inspect
      missing = (1..80).reject { |i| found.include?("/dev/cu.usbmodem#{i}#{"2" * 40}") }
      puts "#{paths.size} #{missing.size}"
    RUBY
    assert status.success?, "#{status}: #{err}"
    assert_equal "0 0\n", out # emptied, and nothing lost
  end

  # `length` and `bytesize` are methods an Array's or String's owner can
  # override. Neither is asked: a lie changes nothing.
  def test_a_lying_length_or_bytesize_is_not_believed
    out, err, status = in_a_child(<<~'RUBY')
      plain = ["/dev/cu.usbmodem1"]
      session = native::Session.new
      expected = native.classify_devices(plain)
      written = session.spi_write_module(1, "A".b, 8)
      [-1, 0, 32, 1 << 42, 1 << 62].each do |lie|
        paths = plain.dup
        paths.define_singleton_method(:length) { lie }
        paths.define_singleton_method(:size) { lie }
        abort "length #{lie}" unless native.classify_devices(paths) == expected
        byte = "A".b
        byte.define_singleton_method(:bytesize) { lie }
        abort "bytesize #{lie}" unless session.spi_write_module(1, byte, 8) == written
      end
      puts "ok"
    RUBY
    assert status.success?, "#{status}: #{err}"
    assert_equal "ok\n", out
  end

  # ruby-bridge's C functions are entered by Ruby too. It has one.
  def test_the_bridge_nets_its_finaliser
    bridge = File.read(File.expand_path("../../../rust/ruby-bridge/src/lib.rs", __dir__), encoding: "UTF-8")
    code = bridge.gsub(%r{//[^\n]*}, "")
    assert_equal ["free_data"], code.scan(/extern\s+"C"\s+fn\s+(\w+)/).flatten
    body = code[/extern "C" fn free_data.*?^}/m]
    assert_includes body, "catch_unwind"
    assert_includes body, "mem::forget"
  end

  def sources
    Dir[File.join(SOURCES, "*.rs")].to_h { |path| [File.basename(path), File.read(path, encoding: "UTF-8")] }
  end

  # Source that makes a method Ruby can call without net.rs.
  def around_the_net(sources)
    sources.except("net.rs").sort.flat_map do |name, text|
      code = text.gsub(%r{//[^\n]*}, "")
      functions = code.scan(/extern\s+"[^"]*"\s+fn\s+(\w+)/).flatten - ALLOWED_C_FUNCTIONS
      defines = code.scan(
        /\bruby_bridge::define_(?:method|module_function|singleton_method|alloc_func)\w*|\brb_define_\w+/
      )
      functions.map { |f| "#{name}: extern fn #{f}" } + defines.map { |d| "#{name}: #{d}" }
    end
  end

  def test_no_method_is_defined_outside_the_net
    # The control: there is source to read.
    assert_empty %w[lib.rs net.rs serial_link.rs sim_link.rs] - sources.keys
    assert_empty around_the_net(sources)
  end

  def test_the_source_check_sees_a_method_defined_outside_the_net
    rogue = sources
    rogue["lib.rs"] += "\nextern \"C\" fn rogue() { ruby_bridge::define_method_raw(); }\n"
    assert_equal(
      ["lib.rs: extern fn rogue", "lib.rs: ruby_bridge::define_method_raw"],
      around_the_net(rogue)
    )
  end
end
