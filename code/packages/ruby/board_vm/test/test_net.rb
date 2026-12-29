# frozen_string_literal: true

require_relative "test_helper"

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

  def sources
    Dir[File.join(SOURCES, "*.rs")].to_h { |path| [File.basename(path), File.read(path)] }
  end

  # Source that makes a method Ruby can call without net.rs.
  def around_the_net(sources)
    sources.sort.reject { |name, _| name == "net.rs" }.flat_map do |name, text|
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
