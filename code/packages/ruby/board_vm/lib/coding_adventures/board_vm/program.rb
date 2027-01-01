# frozen_string_literal: true

module CodingAdventures
  module BoardVM
    # Writing a board program in Ruby.
    #
    #   blink = Program.build do |p|
    #     led = p.gpio_open(13, :output)
    #     p.repeat(5) do
    #       p.write(led, true)
    #       p.sleep_ms(100)
    #       p.write(led, false)
    #       p.sleep_ms(100)
    #     end
    #     p.close(led)
    #   end
    #   session.upload(module_bytes: blink.to_module)
    #
    # The block does not run on the board.  It runs here, once, and each call
    # writes down the instructions it stands for.  `repeat` therefore writes its
    # body once, with a jump back; an ordinary Ruby `times` would write the body
    # out again for every turn.
    #
    #   Ruby                      words written
    #   ------------------------  --------------------------------------------
    #   led = p.gpio_open(2)      push_u8:2 push_u8:1 call:gpio_open local_set:0
    #   p.write(led, true)        local_get:0 push_true call:gpio_write
    #
    # The words are the ones of the session protocol's `upload .. asm`, and the
    # same Rust assembler turns them into a module and validates it.
    class Program
      PIN_MODES = {input: 0, output: 1, input_pullup: 2, input_pulldown: 3}.freeze
      COUNTER_MAX = {u8: 0xFF, u16: 0xFFFF}.freeze
      # The VM has eight local slots.
      MAX_LOCALS = 8

      # A value the board will compute: the words that leave it on the stack.
      class Value
        attr_reader :words

        def initialize(words)
          @words = words.freeze
        end

        {:+ => "add_u32", :- => "sub_u32", :* => "mul_u32", :& => "and_u32",
         :| => "or_u32", :^ => "xor_u32", :<< => "shl_u32", :>> => "shr_u32",
         :== => "eq_u32", :< => "lt_u32"}.each do |operator, word|
          define_method(operator) do |other|
            Value.new(words + Value.words_for(other) + [word])
          end
        end

        # True when the value is not zero.
        def nonzero
          Value.new(words + ["nez_u32"])
        end

        # A boolean (such as a pin level) as 0 or 1.
        def to_u32
          Value.new(words + ["bool_to_u32"])
        end

        # `value != other` would be a Ruby boolean about this object, not a
        # board value, so it is refused.
        def !=(_other)
          raise ArgumentError, "a board value has no !=; use (a ^ b).nonzero"
        end

        # A constant takes the narrowest push that holds it.
        def self.words_for(operand)
          case operand
          when Value then operand.words
          when true then ["push_true"]
          when false then ["push_false"]
          when 0..0xFF then ["push_u8:#{operand}"]
          when 0x100..0xFFFF then ["push_u16:#{operand}"]
          when 0x1_0000..0xFFFF_FFFF then ["push_u32:#{operand}"]
          else
            raise ArgumentError, "not a board value: #{operand.inspect}"
          end
        end
      end

      # A local slot: reading it is a value, `set` stores into it.
      class Local < Value
        attr_reader :slot

        def initialize(slot)
          @slot = slot
          super(["local_get:#{slot}"])
        end
      end

      def self.build(max_stack: nil)
        program = new(max_stack: max_stack)
        yield program
        program.finish
      end

      # `max_stack` declares more stack than the program needs; the assembler
      # computes what it needs when this is nil.
      def initialize(max_stack: nil)
        @max_stack = max_stack
        @words = []
        @locals = 0
        @labels = 0
        @finished = false
      end

      def gpio_open(pin, mode = :output)
        code = PIN_MODES.fetch(mode) { raise ArgumentError, "unknown pin mode #{mode.inspect}" }
        check_range!("pin", pin, 0..0xFF)
        emit("push_u8:#{pin}", "push_u8:#{code}", "call:gpio_open")
        store(new_local)
      end

      def write(pin, level)
        emit(*pin.words, *Value.words_for(level), "call:gpio_write")
      end

      # The pin's level, as a boolean value.
      def read(pin)
        Value.new(pin.words + ["call:gpio_read"])
      end

      def close(pin)
        emit(*pin.words, "call:gpio_close")
      end

      def sleep_ms(milliseconds)
        check_range!("sleep_ms", milliseconds, 0..0xFFFF)
        emit("push_u16:#{milliseconds}", "call:time_sleep_ms")
      end

      # A new local holding `initial`, a constant or a value.
      def var(initial, width: nil)
        if width
          check_range!("a #{width} constant", initial, 0..(1 << {u16: 16, u32: 32}.fetch(width)) - 1)
          emit("push_#{width}:#{initial}")
        else
          emit(*Value.words_for(initial))
        end
        store(new_local)
      end

      def set(local, value)
        emit(*Value.words_for(value))
        store(local)
      end

      # Run the block's instructions `times` times.  The block receives the
      # down-counter: `times` on the first turn, 1 on the last.  `counter` is
      # the width of the constant that loads it.
      def repeat(times, counter: :u16)
        maximum = COUNTER_MAX.fetch(counter) { raise ArgumentError, "counter must be :u8 or :u16" }
        check_range!("a repeat count", times, 1..maximum)
        emit("push_#{counter}:#{times}")
        count = store(new_local)
        label = "loop#{@labels += 1}"
        emit("label:#{label}")
        yield count
        emit(*count.words, "push_u8:1", "sub_u32")
        store(count)
        emit(*count.words, "nez_u32", "jump_if_true:#{label}")
      end

      # End the program and report `value` in the run report.
      def return_value(value)
        emit(*Value.words_for(value), "return_top")
        @finished = true
      end

      def finish
        unless @finished
          @words << "halt"
          @finished = true
        end
        self
      end

      # The assembly, as one line.
      def assembly
        @words.join(" ")
      end

      # The BVM1 module.  `assembler` is anything with `assemble(words,
      # max_stack)`; the native extension is Rust's `board-vm-asm`.
      def to_module(assembler: Native)
        finish
        assembler.assemble(assembly, @max_stack || 0)
      end

      private

      def emit(*words)
        raise ArgumentError, "the program has already ended" if @finished

        @words.concat(words)
        nil
      end

      def new_local
        raise ArgumentError, "a program has #{MAX_LOCALS} locals" if @locals >= MAX_LOCALS

        @locals += 1
        Local.new(@locals - 1)
      end

      def store(local)
        emit("local_set:#{local.slot}")
        local
      end

      def check_range!(name, value, range)
        return if value.is_a?(Integer) && range.cover?(value)

        raise ArgumentError, "#{name} must be an Integer in #{range.first}..#{range.last}, got #{value.inspect}"
      end
    end
  end
end
