# frozen_string_literal: true

require_relative "test_helper"

# The builder, and the benchmark programs against the bytes the Rust bench
# host emits (`bvm-bench emit`; experiments/check_workloads.rb regenerates
# them from the Rust source).
class ProgramTest < Minitest::Test
  BoardVM = CodingAdventures::BoardVM
  Program = BoardVM::Program
  Workloads = BoardVM::Workloads

  RUST_MODULES = {
    mix: "42564d310100040062120212014001250012041202400125011478563412250213000125032402140d66190062145f" \
         "f36e3c60240140036b60250224022402120d6765250224002402121f676a40022403120161250324036a32ca240010" \
         "4002240040042401400424025000",
    toggle: "42564d31010003002a120212014001250013f40125012400240112016312006840022401120161250124016a32e824" \
            "0040040000",
    pulse: "42564d31010002003112021201400125001205250124001140021364004010240010400213c80040102401120161250124" \
           "016a32e0240040040000",
    edit0: "42564d31010003002a1202120140012500130a0025012400240112016312006840022401120161250124016a32e82400" \
           "40040000"
  }.freeze

  def hex(bytes)
    bytes.unpack1("H*")
  end

  def test_the_workloads_are_the_rust_hosts_bytes
    ours = {
      mix: Workloads.mix,
      toggle: Workloads.toggle,
      pulse: Workloads.pulse,
      edit0: Workloads.toggle(Workloads.edit_count(0))
    }
    ours.each { |name, program| assert_equal RUST_MODULES.fetch(name), hex(program.to_module), name.to_s }
    # Control: one more write is a different module.
    refute_equal RUST_MODULES.fetch(:edit0), hex(Workloads.toggle(11).to_module)
  end

  def test_each_statement_writes_its_words
    program = Program.build do |p|
      pin = p.gpio_open(13, :input_pulldown)
      x = p.var(3)
      y = p.var(70_000)
      p.set(x, (x - 1 | y ^ 2) << 1)
      p.set(x, x + (y < 300).to_u32)
      p.write(pin, p.read(pin))
    end
    assert_equal "push_u8:13 push_u8:3 call:gpio_open local_set:0 push_u8:3 local_set:1 " \
      "push_u32:70000 local_set:2 " \
      "local_get:1 push_u8:1 sub_u32 local_get:2 or_u32 push_u8:2 xor_u32 push_u8:1 shl_u32 local_set:1 " \
      "local_get:1 local_get:2 push_u16:300 lt_u32 bool_to_u32 add_u32 local_set:1 " \
      "local_get:0 local_get:0 call:gpio_read call:gpio_write halt", program.assembly
    assert_equal "push_u16:5 local_set:0 halt", Program.build { |p| p.var(5, width: :u16) }.assembly
    assert_equal "push_true return_top", Program.build { |p| p.return_value(true) }.assembly
    assert_equal "push_false return_top", Program.build { |p| p.return_value(false) }.assembly
  end

  def test_nothing_follows_a_return
    assert_raises(ArgumentError) do
      Program.build do |p|
        p.return_value(1)
        p.sleep_ms(1)
      end
    end
  end

  def test_mistakes_are_refused_where_they_are_made
    [
      ->(p) { p.gpio_open(256) },
      ->(p) { p.gpio_open(1, :sideways) },
      ->(p) { p.sleep_ms(-1) },
      ->(p) { p.sleep_ms(1.5) },
      ->(p) { p.repeat(0) {} },
      ->(p) { p.repeat(256, counter: :u8) {} },
      ->(p) { p.repeat(1, counter: :u64) {} },
      ->(p) { p.var(-1) },
      ->(p) { p.var(1 << 16, width: :u16) },
      ->(p) { p.var(1) != 1 },
      ->(p) { 9.times { p.var(0) } }
    ].each_with_index do |mistake, index|
      assert_raises(ArgumentError, "mistake #{index}") { Program.build(&mistake) }
    end
  end

  def test_the_assembler_is_injected_and_rust_refuses_too_little_stack
    assembler = Object.new
    def assembler.assemble(words, stack)
      [words, stack]
    end
    assert_equal ["halt", 0], Program.build {}.to_module(assembler: assembler)
    short = Program.build(max_stack: 1) { |p| p.write(p.gpio_open(1), true) }
    assert_raises(RuntimeError) { short.to_module }
    assert_raises(ArgumentError) { BoardVM::Native.assemble("halt", 256) }
    assert_raises(RuntimeError) { BoardVM::Native.assemble("bogus", 0) }
  end
end
