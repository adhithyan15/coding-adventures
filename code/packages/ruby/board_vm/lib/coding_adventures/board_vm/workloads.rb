# frozen_string_literal: true

module CodingAdventures
  module BoardVM
    # The BVM20 benchmark programs, written in Ruby.
    #
    # They mirror `code/fixtures/board-vm/esp32-bench/host/src/workloads.rs`
    # instruction for instruction; `experiments/check_workloads.rb` proves the
    # modules are the same bytes.  GPIO2 is an output (the ESP32 DevKit's LED);
    # GPIO4 is an input with the pull-up and nothing attached, so it reads HIGH.
    module Workloads
      LED = 2
      INPUT = 4
      MIX_SEED = 0x1234_5678
      MIX_MULTIPLIER = 1_664_525
      MIX_INCREMENT = 1_013_904_223
      MIX_SHIFT = 13
      MIX_ITERATIONS = 256
      TOGGLE_WRITES = 500
      PULSES = 5

      module_function

      # 256 turns of a 32-bit generator that reads the input each turn and
      # drives the LED with its top bit.  Returns the final state.
      def mix
        Program.build(max_stack: 4) do |p|
          led = p.gpio_open(LED, :output)
          input = p.gpio_open(INPUT, :input_pullup)
          state = p.var(MIX_SEED, width: :u32)
          p.repeat(MIX_ITERATIONS) do
            p.set(state, state * MIX_MULTIPLIER + MIX_INCREMENT + p.read(input).to_u32)
            p.set(state, state ^ (state >> MIX_SHIFT))
            p.write(led, (state >> 31).nonzero)
          end
          p.write(led, false)
          p.close(led)
          p.close(input)
          p.return_value(state)
        end
      end

      # Write the LED `writes` times, HIGH when the down-counter is even.
      def toggle(writes = TOGGLE_WRITES)
        Program.build do |p|
          led = p.gpio_open(LED, :output)
          p.repeat(writes) do |remaining|
            p.write(led, (remaining & 1) == 0)
          end
          p.close(led)
        end
      end

      # Five 100 ms on, 200 ms off flashes.
      def pulse
        Program.build do |p|
          led = p.gpio_open(LED, :output)
          p.repeat(PULSES, counter: :u8) do
            p.write(led, true)
            p.sleep_ms(100)
            p.write(led, false)
            p.sleep_ms(200)
          end
          p.close(led)
        end
      end

      # The program the iteration-latency runs edit: every edit is a change.
      def edit_count(edit)
        10 + 2 * edit
      end
    end
  end
end
