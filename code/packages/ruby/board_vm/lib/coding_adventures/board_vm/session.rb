# frozen_string_literal: true

module CodingAdventures
  module BoardVM
    class UnknownSessionCommandError < ArgumentError; end

    class Session
      DEFAULT_HOST_NAME = "ruby-board-vm"
      GPIO_READ_MODES = {
        input: 0,
        input_pullup: 2,
        pullup: 2,
        input_pulldown: 3,
        pulldown: 3
      }.freeze
      GPIO_MODES = GPIO_READ_MODES.merge(output: 1).freeze
      GPIO_WRITE_VALUES = {
        high: true,
        on: true,
        :"true" => true,
        low: false,
        off: false,
        :"false" => false
      }.freeze
      BOOT_POLICIES = {
        store_only: 0,
        run_at_boot: 1,
        run_if_no_host: 2
      }.freeze
      RUN_FLAG_RESET_VM_BEFORE_RUN = 0x01
      RUN_FLAG_KEEP_HANDLES_AFTER_RUN = 0x02
      RUN_FLAG_BACKGROUND_RUN = 0x04
      DEFAULT_RUN_FLAGS = RUN_FLAG_RESET_VM_BEFORE_RUN | RUN_FLAG_BACKGROUND_RUN
      RUN_FLAGS = {
        reset_vm_before_run: RUN_FLAG_RESET_VM_BEFORE_RUN,
        reset_vm: RUN_FLAG_RESET_VM_BEFORE_RUN,
        keep_handles_after_run: RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
        keep_handles: RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
        background_run: RUN_FLAG_BACKGROUND_RUN,
        background: RUN_FLAG_BACKGROUND_RUN
      }.freeze
      LED_MATRIX_ROWS = 8
      LED_MATRIX_COLUMNS = 12
      LED_MATRIX_PRESETS = {
        clear: [0x0000_0000, 0x0000_0000, 0x0000_0000],
        heart: [0x3184_A444, 0x4404_2081, 0x100A_0040],
        happy: [0x0198_0019, 0x8000_0001, 0x081F_8000],
        danger: [0x0400_A015, 0x1502_0820, 0x4840_47FC]
      }.freeze

      def self.led_matrix_words(words: nil, pattern: nil, preset: nil)
        return normalize_led_matrix_words(words) unless words.nil?
        return led_matrix_preset_words(preset) unless preset.nil?
        return pack_led_matrix_pattern(pattern) unless pattern.nil?

        raise ArgumentError, "led_matrix_frame requires words:, pattern:, or preset:"
      end

      def self.normalize_led_matrix_words(words)
        values = Array(words)
        raise ArgumentError, "led_matrix words must contain exactly 3 integers" unless values.length == 3

        values.map.with_index do |word, index|
          value = word.is_a?(Integer) ? word : Integer(word, 0)
          if value.negative? || value > 0xFFFF_FFFF
            raise ArgumentError, "led_matrix word#{index} must fit in u32"
          end
          value
        end
      end
      private_class_method :normalize_led_matrix_words

      def self.led_matrix_preset_words(preset)
        LED_MATRIX_PRESETS.fetch(preset.to_s.tr("-", "_").to_sym) do
          raise ArgumentError, "unknown LED matrix preset: #{preset.inspect}"
        end
      end
      private_class_method :led_matrix_preset_words

      def self.pack_led_matrix_pattern(pattern)
        rows = if pattern.is_a?(String)
          pattern.lines.map(&:chomp).reject { |row| row.strip.empty? }
        else
          Array(pattern)
        end
        unless rows.length == LED_MATRIX_ROWS
          raise ArgumentError, "led_matrix pattern must have #{LED_MATRIX_ROWS} rows"
        end

        words = [0, 0, 0]
        rows.each_with_index do |row, y|
          pixels = row.is_a?(String) ? row.gsub(/\s+/, "").chars : Array(row)
          unless pixels.length == LED_MATRIX_COLUMNS
            raise ArgumentError, "led_matrix pattern row #{y} must have #{LED_MATRIX_COLUMNS} columns"
          end

          pixels.each_with_index do |pixel, x|
            next unless led_matrix_pixel_on?(pixel)

            index = y * LED_MATRIX_COLUMNS + x
            words[index / 32] |= 1 << (31 - (index % 32))
          end
        end
        words
      end
      private_class_method :pack_led_matrix_pattern

      def self.led_matrix_pixel_on?(pixel)
        return pixel if pixel == true || pixel == false
        return !pixel.zero? if pixel.is_a?(Integer)

        case pixel.to_s
        when "", ".", "0", "_", "-"
          false
        else
          true
        end
      end
      private_class_method :led_matrix_pixel_on?

      attr_reader :connection, :native_session, :host_name, :host_nonce, :program_id,
        :instruction_budget

      def initialize(
        connection,
        native_session: Native::Session.new,
        host_name: DEFAULT_HOST_NAME,
        host_nonce: DEFAULT_HOST_NONCE,
        program_id: DEFAULT_PROGRAM_ID,
        instruction_budget: DEFAULT_INSTRUCTION_BUDGET
      )
        @connection = connection
        @native_session = native_session
        @host_name = host_name
        @host_nonce = host_nonce
        @program_id = program_id
        @instruction_budget = instruction_budget
        @closed = false
      end

      def closed?
        @closed || connection.closed?
      end

      # End this Session only; the Connection stays usable.
      def close
        @closed = true
      end

      def hello(host_name: @host_name, host_nonce: @host_nonce)
        dispatch(:hello, native_session.hello_wire(host_name, host_nonce))
      end

      def capabilities(timeout_ms: nil)
        dispatch(
          :capabilities,
          native_session.caps_query_wire,
          timeout_ms: timeout_ms || default_capabilities_timeout_ms
        )
      end
      alias caps capabilities

      def board_descriptor(timeout_ms: nil)
        capabilities(timeout_ms: timeout_ms).board_descriptor
      end
      alias describe board_descriptor

      def smoke(host_name: @host_name, host_nonce: @host_nonce, query_caps: true)
        results = [hello(host_name: host_name, host_nonce: host_nonce)]
        results << capabilities if query_caps
        SessionResult.new(results: results)
      end

      def upload(program_id: @program_id, module_bytes:)
        SessionResult.new(results: [
          dispatch(:program_begin, native_session.program_begin_wire(program_id, module_bytes)),
          dispatch(:program_chunk, native_session.program_chunk_wire(program_id, 0, module_bytes)),
          dispatch(:program_end, native_session.program_end_wire(program_id))
        ])
      end

      def store_program(program_id: @program_id, slot: 0, boot_policy: DEFAULT_BOOT_POLICY)
        dispatch(
          :store_program,
          native_session.store_program_wire(program_id, slot, boot_policy_value(boot_policy))
        )
      end

      def upload_blink(
        program_id: @program_id,
        pin: 13,
        high_ms: 250,
        low_ms: 250,
        max_stack: 4
      )
        upload(
          program_id: program_id,
          module_bytes: native_session.blink_module(pin, high_ms, low_ms, max_stack)
        )
      end

      def gpio_read_module(pin:, mode: :input, max_stack: 2)
        native_session.gpio_read_module(pin, gpio_read_mode(mode), max_stack)
      end

      def gpio_write_module(pin:, value:, max_stack: 3)
        native_session.gpio_write_module(pin, gpio_write_value(value) ? 1 : 0, max_stack)
      end

      def pwm_write_module(pin:, duty:, max_stack: 2)
        native_session.pwm_write_module(pin, pwm_duty_value(duty), max_stack)
      end

      def adc_read_module(pin:, max_stack: 1)
        native_session.adc_read_module(pin, max_stack)
      end

      def dac_write_u12_module(pin:, sample:, max_stack: 2)
        native_session.dac_write_u12_module(pin, dac_sample_value(sample), max_stack)
      end

      def i2c_open_module(bus:, max_stack: 2)
        native_session.i2c_open_module(bus, max_stack)
      end

      def spi_open_module(bus:, max_stack: 2)
        native_session.spi_open_module(bus, max_stack)
      end

      def uart_open_module(bus:, max_stack: 2)
        native_session.uart_open_module(bus, max_stack)
      end

      def uart_write_module(byte:, max_stack: 3)
        native_session.uart_write_module(byte_value(byte), max_stack)
      end

      def uart_read_module(max_stack: 2)
        native_session.uart_read_module(max_stack)
      end

      def can_open_module(bus:, max_stack: 2)
        native_session.can_open_module(bus, max_stack)
      end

      def can_write_module(byte:, max_stack: 3)
        native_session.can_write_module(byte_value(byte), max_stack)
      end

      def can_read_module(max_stack: 2)
        native_session.can_read_module(max_stack)
      end

      def rtc_now_module(max_stack: 1)
        native_session.rtc_now_module(max_stack)
      end

      def rtc_set_module(epoch_seconds:, max_stack: 1)
        native_session.rtc_set_module(u32_value(epoch_seconds, "epoch_seconds"), max_stack)
      end

      def watchdog_configure_module(timeout_ms:, max_stack: 1)
        native_session.watchdog_configure_module(u32_value(timeout_ms, "timeout_ms"), max_stack)
      end

      def watchdog_kick_module(max_stack: 1)
        native_session.watchdog_kick_module(max_stack)
      end

      def storage_write_module(region:, offset:, bytes:, max_stack: 3)
        native_session.storage_write_module(
          byte_value(region),
          u16_value(offset, "offset"),
          storage_bytes_value(bytes),
          max_stack
        )
      end

      def storage_read_module(region:, offset:, length:, max_stack: 3)
        native_session.storage_read_module(
          byte_value(region),
          u16_value(offset, "offset"),
          storage_read_length_value(length),
          max_stack
        )
      end

      def storage_size_module(region:, max_stack: 1)
        native_session.storage_size_module(byte_value(region), max_stack)
      end

      def spi_transfer_module(cs_pin:, write_bytes:, read_length:, max_stack: 5)
        native_session.spi_transfer_module(
          cs_pin,
          spi_bytes_value(write_bytes),
          spi_read_length_value(read_length),
          max_stack
        )
      end

      def spi_write_module(cs_pin:, bytes:, max_stack: 5)
        native_session.spi_write_module(cs_pin, spi_bytes_value(bytes), max_stack)
      end

      def spi_read_module(cs_pin:, length:, max_stack: 5)
        native_session.spi_read_module(cs_pin, spi_read_length_value(length), max_stack)
      end

      def i2c_write_u8_module(address:, byte:, max_stack: 4)
        native_session.i2c_write_u8_module(address, byte, max_stack)
      end

      def i2c_write_module(address:, bytes:, max_stack: 4)
        native_session.i2c_write_module(address, i2c_bytes_value(bytes), max_stack)
      end

      def i2c_read_u8_module(address:, max_stack: 3)
        native_session.i2c_read_u8_module(address, max_stack)
      end

      def i2c_read_module(address:, length:, max_stack: 4)
        native_session.i2c_read_module(address, i2c_read_length_value(length), max_stack)
      end

      def i2c_transfer_module(address:, write_bytes:, read_length:, max_stack: 5)
        native_session.i2c_transfer_module(
          address,
          i2c_bytes_value(write_bytes),
          i2c_read_length_value(read_length),
          max_stack
        )
      end

      def gpio_open_module(pin:, mode: :output, max_stack: 2)
        native_session.gpio_open_module(pin, gpio_mode(mode), max_stack)
      end

      def gpio_handle_read_module(max_stack: 2)
        native_session.gpio_handle_read_module(max_stack)
      end

      def gpio_handle_write_module(value:, max_stack: 3)
        native_session.gpio_handle_write_module(gpio_write_value(value) ? 1 : 0, max_stack)
      end

      def gpio_handle_close_module(max_stack: 1)
        native_session.gpio_handle_close_module(max_stack)
      end

      def upload_gpio_read(
        program_id: @program_id,
        pin:,
        mode: :input,
        max_stack: 2
      )
        upload(
          program_id: program_id,
          module_bytes: gpio_read_module(pin: pin, mode: mode, max_stack: max_stack)
        )
      end

      def upload_gpio_write(
        program_id: @program_id,
        pin:,
        value:,
        max_stack: 3
      )
        upload(
          program_id: program_id,
          module_bytes: gpio_write_module(pin: pin, value: value, max_stack: max_stack)
        )
      end

      def upload_pwm_write(
        program_id: @program_id,
        pin:,
        duty:,
        max_stack: 2
      )
        upload(
          program_id: program_id,
          module_bytes: pwm_write_module(pin: pin, duty: duty, max_stack: max_stack)
        )
      end

      def upload_adc_read(
        program_id: @program_id,
        pin:,
        max_stack: 1
      )
        upload(
          program_id: program_id,
          module_bytes: adc_read_module(pin: pin, max_stack: max_stack)
        )
      end

      def upload_dac_write_u12(
        program_id: @program_id,
        pin:,
        sample:,
        max_stack: 2
      )
        upload(
          program_id: program_id,
          module_bytes: dac_write_u12_module(pin: pin, sample: sample, max_stack: max_stack)
        )
      end

      def upload_i2c_open(
        program_id: @program_id,
        bus:,
        max_stack: 2
      )
        upload(
          program_id: program_id,
          module_bytes: i2c_open_module(bus: bus, max_stack: max_stack)
        )
      end

      def upload_spi_open(
        program_id: @program_id,
        bus:,
        max_stack: 2
      )
        upload(
          program_id: program_id,
          module_bytes: spi_open_module(bus: bus, max_stack: max_stack)
        )
      end

      def upload_uart_open(
        program_id: @program_id,
        bus:,
        max_stack: 2
      )
        upload(
          program_id: program_id,
          module_bytes: uart_open_module(bus: bus, max_stack: max_stack)
        )
      end

      def upload_uart_write(
        program_id: @program_id,
        byte:,
        max_stack: 3
      )
        upload(
          program_id: program_id,
          module_bytes: uart_write_module(byte: byte, max_stack: max_stack)
        )
      end

      def upload_uart_read(program_id: @program_id, max_stack: 2)
        upload(
          program_id: program_id,
          module_bytes: uart_read_module(max_stack: max_stack)
        )
      end

      def upload_can_open(
        program_id: @program_id,
        bus:,
        max_stack: 2
      )
        upload(
          program_id: program_id,
          module_bytes: can_open_module(bus: bus, max_stack: max_stack)
        )
      end

      def upload_can_write(
        program_id: @program_id,
        byte:,
        max_stack: 3
      )
        upload(
          program_id: program_id,
          module_bytes: can_write_module(byte: byte, max_stack: max_stack)
        )
      end

      def upload_can_read(program_id: @program_id, max_stack: 2)
        upload(
          program_id: program_id,
          module_bytes: can_read_module(max_stack: max_stack)
        )
      end

      def upload_rtc_now(program_id: @program_id, max_stack: 1)
        upload(
          program_id: program_id,
          module_bytes: rtc_now_module(max_stack: max_stack)
        )
      end

      def upload_rtc_set(program_id: @program_id, epoch_seconds:, max_stack: 1)
        upload(
          program_id: program_id,
          module_bytes: rtc_set_module(epoch_seconds: epoch_seconds, max_stack: max_stack)
        )
      end

      def upload_watchdog_configure(program_id: @program_id, timeout_ms:, max_stack: 1)
        upload(
          program_id: program_id,
          module_bytes: watchdog_configure_module(timeout_ms: timeout_ms, max_stack: max_stack)
        )
      end

      def upload_watchdog_kick(program_id: @program_id, max_stack: 1)
        upload(
          program_id: program_id,
          module_bytes: watchdog_kick_module(max_stack: max_stack)
        )
      end

      def upload_storage_write(
        program_id: @program_id,
        region:,
        offset:,
        bytes:,
        max_stack: 3
      )
        upload(
          program_id: program_id,
          module_bytes: storage_write_module(
            region: region,
            offset: offset,
            bytes: bytes,
            max_stack: max_stack
          )
        )
      end

      def upload_storage_read(
        program_id: @program_id,
        region:,
        offset:,
        length:,
        max_stack: 3
      )
        upload(
          program_id: program_id,
          module_bytes: storage_read_module(
            region: region,
            offset: offset,
            length: length,
            max_stack: max_stack
          )
        )
      end

      def upload_storage_size(program_id: @program_id, region:, max_stack: 1)
        upload(
          program_id: program_id,
          module_bytes: storage_size_module(region: region, max_stack: max_stack)
        )
      end

      def upload_spi_transfer(
        program_id: @program_id,
        cs_pin:,
        write_bytes:,
        read_length:,
        max_stack: 5
      )
        upload(
          program_id: program_id,
          module_bytes: spi_transfer_module(
            cs_pin: cs_pin,
            write_bytes: write_bytes,
            read_length: read_length,
            max_stack: max_stack
          )
        )
      end

      def upload_spi_write(
        program_id: @program_id,
        cs_pin:,
        bytes:,
        max_stack: 5
      )
        upload(
          program_id: program_id,
          module_bytes: spi_write_module(cs_pin: cs_pin, bytes: bytes, max_stack: max_stack)
        )
      end

      def upload_spi_read(
        program_id: @program_id,
        cs_pin:,
        length:,
        max_stack: 5
      )
        upload(
          program_id: program_id,
          module_bytes: spi_read_module(cs_pin: cs_pin, length: length, max_stack: max_stack)
        )
      end

      def upload_i2c_write_u8(
        program_id: @program_id,
        address:,
        byte:,
        max_stack: 4
      )
        upload(
          program_id: program_id,
          module_bytes: i2c_write_u8_module(address: address, byte: byte, max_stack: max_stack)
        )
      end

      def upload_i2c_write(
        program_id: @program_id,
        address:,
        bytes:,
        max_stack: 4
      )
        upload(
          program_id: program_id,
          module_bytes: i2c_write_module(address: address, bytes: bytes, max_stack: max_stack)
        )
      end

      def upload_i2c_read_u8(
        program_id: @program_id,
        address:,
        max_stack: 3
      )
        upload(
          program_id: program_id,
          module_bytes: i2c_read_u8_module(address: address, max_stack: max_stack)
        )
      end

      def upload_i2c_read(
        program_id: @program_id,
        address:,
        length:,
        max_stack: 4
      )
        upload(
          program_id: program_id,
          module_bytes: i2c_read_module(address: address, length: length, max_stack: max_stack)
        )
      end

      def upload_i2c_transfer(
        program_id: @program_id,
        address:,
        write_bytes:,
        read_length:,
        max_stack: 5
      )
        upload(
          program_id: program_id,
          module_bytes: i2c_transfer_module(
            address: address,
            write_bytes: write_bytes,
            read_length: read_length,
            max_stack: max_stack
          )
        )
      end

      def upload_gpio_open(
        program_id: @program_id,
        pin:,
        mode: :output,
        max_stack: 2
      )
        upload(
          program_id: program_id,
          module_bytes: gpio_open_module(pin: pin, mode: mode, max_stack: max_stack)
        )
      end

      def upload_gpio_handle_read(program_id: @program_id, max_stack: 2)
        upload(
          program_id: program_id,
          module_bytes: gpio_handle_read_module(max_stack: max_stack)
        )
      end

      def upload_gpio_handle_write(program_id: @program_id, value:, max_stack: 3)
        upload(
          program_id: program_id,
          module_bytes: gpio_handle_write_module(value: value, max_stack: max_stack)
        )
      end

      def upload_gpio_handle_close(program_id: @program_id, max_stack: 1)
        upload(
          program_id: program_id,
          module_bytes: gpio_handle_close_module(max_stack: max_stack)
        )
      end

      def time_now_module(max_stack: 1)
        native_session.time_now_module(max_stack)
      end

      def time_sleep_ms_module(duration_ms:, max_stack: 1)
        native_session.time_sleep_ms_module(duration_ms, max_stack)
      end

      def led_matrix_frame_module(words: nil, pattern: nil, preset: nil, max_stack: 3)
        frame_words = self.class.led_matrix_words(words: words, pattern: pattern, preset: preset)
        native_session.led_matrix_frame_module(frame_words[0], frame_words[1], frame_words[2], max_stack)
      end

      def raw_module(code:, max_stack:, flags: 0, const_pool: +"")
        native_session.raw_module(flags, max_stack, code.b, const_pool.b)
      end
      alias module raw_module

      def upload_time_now(program_id: @program_id, max_stack: 1)
        upload(
          program_id: program_id,
          module_bytes: time_now_module(max_stack: max_stack)
        )
      end

      def upload_time_sleep_ms(program_id: @program_id, duration_ms:, max_stack: 1)
        upload(
          program_id: program_id,
          module_bytes: time_sleep_ms_module(duration_ms: duration_ms, max_stack: max_stack)
        )
      end

      def upload_led_matrix_frame(
        program_id: @program_id,
        words: nil,
        pattern: nil,
        preset: nil,
        max_stack: 3
      )
        upload(
          program_id: program_id,
          module_bytes: led_matrix_frame_module(
            words: words,
            pattern: pattern,
            preset: preset,
            max_stack: max_stack
          )
        )
      end

      def upload_raw_module(program_id: @program_id, code:, max_stack:, flags: 0, const_pool: +"")
        upload(
          program_id: program_id,
          module_bytes: raw_module(
            code: code,
            max_stack: max_stack,
            flags: flags,
            const_pool: const_pool
          )
        )
      end

      def run(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        flags: nil,
        reset_vm: true,
        keep_handles: false,
        background: true,
        time_budget_ms: 0,
        timeout_ms: nil,
        allow_timeout: false
      )
        dispatch(
          :run,
          native_session.run_wire(
            program_id,
            run_flags(
              flags: flags,
              reset_vm: reset_vm,
              keep_handles: keep_handles,
              background: background
            ),
            instruction_budget || budget,
            time_budget_ms
          ),
          timeout_ms: timeout_ms,
          allow_timeout: allow_timeout
        )
      end

      def stop(timeout_ms: nil, allow_timeout: false)
        dispatch(:stop, native_session.stop_wire, timeout_ms: timeout_ms, allow_timeout: allow_timeout)
      end

      # RESET_VM: release every runtime resource on the board.  Raises
      # BoardError when the board could not release something; the VM is reset
      # all the same, and the message says what was left.
      def reset_vm(timeout_ms: nil)
        dispatch(:reset_vm, native_session.reset_vm_wire, timeout_ms: timeout_ms)
      end

      def blink(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        pin: 13,
        high_ms: 250,
        low_ms: 250,
        max_stack: 4,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce,
        run_response_timeout_ms: nil,
        allow_run_timeout: true
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_blink(
            program_id: program_id,
            pin: pin,
            high_ms: high_ms,
            low_ms: low_ms,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          timeout_ms: run_response_timeout_ms || blink_run_response_timeout_ms(high_ms, low_ms),
          allow_timeout: allow_run_timeout
        )
        SessionResult.new(results: results)
      end

      def gpio_read(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        pin:,
        mode: :input,
        max_stack: 2,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_gpio_read(
            program_id: program_id,
            pin: pin,
            mode: mode,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def gpio_write(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        pin:,
        value:,
        max_stack: 3,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_gpio_write(
            program_id: program_id,
            pin: pin,
            value: value,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def gpio_high(pin:, **options)
        gpio_write(pin: pin, value: true, **options)
      end

      def gpio_low(pin:, **options)
        gpio_write(pin: pin, value: false, **options)
      end

      def pwm_write(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        pin:,
        duty:,
        max_stack: 2,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_pwm_write(
            program_id: program_id,
            pin: pin,
            duty: duty,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def adc_read(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        pin:,
        max_stack: 1,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_adc_read(
            program_id: program_id,
            pin: pin,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def dac_write_u12(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        pin:,
        sample:,
        max_stack: 2,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_dac_write_u12(
            program_id: program_id,
            pin: pin,
            sample: sample,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def i2c_open(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        bus:,
        max_stack: 2,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(upload_i2c_open(program_id: program_id, bus: bus, max_stack: max_stack).results)
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def spi_open(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        bus:,
        max_stack: 2,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(upload_spi_open(program_id: program_id, bus: bus, max_stack: max_stack).results)
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def uart_open(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        bus:,
        max_stack: 2,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(upload_uart_open(program_id: program_id, bus: bus, max_stack: max_stack).results)
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def uart_write(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        byte:,
        max_stack: 3
      )
        results = upload_uart_write(
          program_id: program_id,
          byte: byte,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def uart_read(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        max_stack: 2
      )
        results = upload_uart_read(
          program_id: program_id,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def can_open(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        bus:,
        max_stack: 2,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(upload_can_open(program_id: program_id, bus: bus, max_stack: max_stack).results)
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def can_write(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        byte:,
        max_stack: 3
      )
        results = upload_can_write(
          program_id: program_id,
          byte: byte,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def can_read(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        max_stack: 2
      )
        results = upload_can_read(
          program_id: program_id,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def rtc_now(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        max_stack: 1,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(upload_rtc_now(program_id: program_id, max_stack: max_stack).results)
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def rtc_set(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        epoch_seconds:,
        max_stack: 1,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_rtc_set(
            program_id: program_id,
            epoch_seconds: epoch_seconds,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def watchdog_configure(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        timeout_ms:,
        max_stack: 1,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_watchdog_configure(
            program_id: program_id,
            timeout_ms: timeout_ms,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def watchdog_kick(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        max_stack: 1,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(upload_watchdog_kick(program_id: program_id, max_stack: max_stack).results)
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def storage_write(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        region:,
        offset:,
        bytes:,
        max_stack: 3,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_storage_write(
            program_id: program_id,
            region: region,
            offset: offset,
            bytes: bytes,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def storage_read(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        region:,
        offset:,
        length:,
        max_stack: 3,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_storage_read(
            program_id: program_id,
            region: region,
            offset: offset,
            length: length,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def storage_size(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        region:,
        max_stack: 1,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_storage_size(
            program_id: program_id,
            region: region,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def spi_transfer(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        cs_pin:,
        write_bytes:,
        read_length:,
        max_stack: 5
      )
        results = upload_spi_transfer(
          program_id: program_id,
          cs_pin: cs_pin,
          write_bytes: write_bytes,
          read_length: read_length,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def spi_write(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        cs_pin:,
        bytes:,
        max_stack: 5
      )
        results = upload_spi_write(
          program_id: program_id,
          cs_pin: cs_pin,
          bytes: bytes,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def spi_read(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        cs_pin:,
        length:,
        max_stack: 5
      )
        results = upload_spi_read(
          program_id: program_id,
          cs_pin: cs_pin,
          length: length,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def i2c_write_u8(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        address:,
        byte:,
        max_stack: 4
      )
        results = upload_i2c_write_u8(
          program_id: program_id,
          address: address,
          byte: byte,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def i2c_write(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        address:,
        bytes:,
        max_stack: 4
      )
        results = upload_i2c_write(
          program_id: program_id,
          address: address,
          bytes: bytes,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def i2c_read_u8(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        address:,
        max_stack: 3
      )
        results = upload_i2c_read_u8(
          program_id: program_id,
          address: address,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def i2c_read(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        address:,
        length:,
        max_stack: 4
      )
        results = upload_i2c_read(
          program_id: program_id,
          address: address,
          length: length,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def i2c_transfer(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        address:,
        write_bytes:,
        read_length:,
        max_stack: 5
      )
        results = upload_i2c_transfer(
          program_id: program_id,
          address: address,
          write_bytes: write_bytes,
          read_length: read_length,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def gpio_open(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        pin:,
        mode: :output,
        max_stack: 2,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_gpio_open(
            program_id: program_id,
            pin: pin,
            mode: mode,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def gpio_handle_read(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        max_stack: 2
      )
        results = upload_gpio_handle_read(program_id: program_id, max_stack: max_stack).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def gpio_handle_write(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        value:,
        max_stack: 3
      )
        results = upload_gpio_handle_write(
          program_id: program_id,
          value: value,
          max_stack: max_stack
        ).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          keep_handles: true,
          background: false
        )
        SessionResult.new(results: results)
      end

      def gpio_handle_close(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        max_stack: 1
      )
        results = upload_gpio_handle_close(program_id: program_id, max_stack: max_stack).results
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          reset_vm: false,
          background: false
        )
        SessionResult.new(results: results)
      end

      def time_now(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        max_stack: 1,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(upload_time_now(program_id: program_id, max_stack: max_stack).results)
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end

      def time_sleep_ms(
        duration_ms:,
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        max_stack: 1,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_time_sleep_ms(
            program_id: program_id,
            duration_ms: duration_ms,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget
        )
        SessionResult.new(results: results)
      end
      alias sleep_ms time_sleep_ms

      def led_matrix_frame(
        program_id: @program_id,
        budget: @instruction_budget,
        instruction_budget: nil,
        words: nil,
        pattern: nil,
        preset: nil,
        max_stack: 3,
        handshake: false,
        query_caps: false,
        host_name: @host_name,
        host_nonce: @host_nonce
      )
        results = []
        results << hello(host_name: host_name, host_nonce: host_nonce) if handshake
        results << capabilities if query_caps
        results.concat(
          upload_led_matrix_frame(
            program_id: program_id,
            words: words,
            pattern: pattern,
            preset: preset,
            max_stack: max_stack
          ).results
        )
        results << run(
          program_id: program_id,
          instruction_budget: instruction_budget || budget,
          background: false
        )
        SessionResult.new(results: results)
      end
      alias matrix_frame led_matrix_frame

      def run_command(line, **options)
        words = line.to_s.split
        command = words.shift
        return SessionResult.new if command.nil?

        case command
        when "hello"
          ensure_no_extra_arguments!(words, command)
          SessionResult.new(results: [hello(**options)])
        when "smoke"
          ensure_no_extra_arguments!(words, command)
          smoke(**options)
        when "caps", "capabilities"
          ensure_no_extra_arguments!(words, command)
          SessionResult.new(results: [capabilities])
        when "upload-blink"
          ensure_no_extra_arguments!(words, command)
          upload_blink(**options)
        when "upload-gpio-read", "upload-gpio.read"
          upload_gpio_read(**gpio_read_command_options(words, command, options, require_budget: false))
        when "upload-gpio-write", "upload-gpio.write"
          upload_gpio_write(**gpio_write_command_options(words, command, options, require_budget: false))
        when "upload-pwm-write", "upload-pwm.write"
          upload_pwm_write(**pwm_write_command_options(words, command, options, require_budget: false))
        when "upload-adc-read", "upload-adc.read"
          upload_adc_read(**adc_read_command_options(words, command, options, require_budget: false))
        when "upload-dac-write-u12", "upload-dac.write_u12", "upload-dac-write"
          upload_dac_write_u12(**dac_write_u12_command_options(words, command, options, require_budget: false))
        when "upload-i2c-open", "upload-i2c.open"
          upload_i2c_open(**i2c_open_command_options(words, command, options, require_budget: false))
        when "upload-spi-open", "upload-spi.open"
          upload_spi_open(**spi_open_command_options(words, command, options, require_budget: false))
        when "upload-uart-open", "upload-uart.open"
          upload_uart_open(**uart_open_command_options(words, command, options, require_budget: false))
        when "upload-uart-write", "upload-uart.write"
          upload_uart_write(**uart_write_command_options(words, command, options, require_budget: false))
        when "upload-uart-read", "upload-uart.read"
          upload_uart_read(**uart_read_command_options(words, command, options, require_budget: false))
        when "upload-can-open", "upload-can.open"
          upload_can_open(**can_open_command_options(words, command, options, require_budget: false))
        when "upload-can-write", "upload-can.write"
          upload_can_write(**can_write_command_options(words, command, options, require_budget: false))
        when "upload-can-read", "upload-can.read"
          upload_can_read(**can_read_command_options(words, command, options, require_budget: false))
        when "upload-rtc-now", "upload-rtc.now"
          ensure_no_extra_arguments!(words, command)
          upload_rtc_now(**options)
        when "upload-rtc-set", "upload-rtc.set"
          upload_rtc_set(**rtc_set_command_options(words, command, options, require_budget: false))
        when "upload-watchdog-configure", "upload-watchdog.configure"
          upload_watchdog_configure(
            **watchdog_configure_command_options(words, command, options, require_budget: false)
          )
        when "upload-watchdog-kick", "upload-watchdog.kick"
          ensure_no_extra_arguments!(words, command)
          upload_watchdog_kick(**options)
        when "upload-storage-write", "upload-storage.write"
          upload_storage_write(**storage_write_command_options(words, command, options, require_budget: false))
        when "upload-storage-read", "upload-storage.read"
          upload_storage_read(**storage_read_command_options(words, command, options, require_budget: false))
        when "upload-storage-size", "upload-storage.size"
          upload_storage_size(**storage_size_command_options(words, command, options, require_budget: false))
        when "upload-spi-transfer", "upload-spi.transfer"
          upload_spi_transfer(**spi_transfer_command_options(words, command, options, require_budget: false))
        when "upload-spi-write", "upload-spi.write"
          upload_spi_write(**spi_write_command_options(words, command, options, require_budget: false))
        when "upload-spi-read", "upload-spi.read"
          upload_spi_read(**spi_read_command_options(words, command, options, require_budget: false))
        when "upload-i2c-write-u8", "upload-i2c.write_u8", "upload-i2c-write"
          upload_i2c_write_u8(**i2c_write_u8_command_options(words, command, options, require_budget: false))
        when "upload-i2c-write-bytes", "upload-i2c.write"
          upload_i2c_write(**i2c_write_command_options(words, command, options, require_budget: false))
        when "upload-i2c-read-u8", "upload-i2c.read_u8", "upload-i2c-read"
          upload_i2c_read_u8(**i2c_read_u8_command_options(words, command, options, require_budget: false))
        when "upload-i2c-read-bytes", "upload-i2c.read"
          upload_i2c_read(**i2c_read_command_options(words, command, options, require_budget: false))
        when "upload-i2c-transfer", "upload-i2c.transfer"
          upload_i2c_transfer(**i2c_transfer_command_options(words, command, options, require_budget: false))
        when "upload-gpio-open", "upload-gpio.open"
          upload_gpio_open(**gpio_open_command_options(words, command, options, require_budget: false))
        when "upload-gpio-handle-read", "upload-gpio.handle-read"
          ensure_no_extra_arguments!(words, command)
          upload_gpio_handle_read(**options)
        when "upload-gpio-handle-write", "upload-gpio.handle-write"
          upload_gpio_handle_write(**gpio_handle_write_command_options(words, command, options, require_budget: false))
        when "upload-gpio-handle-close", "upload-gpio.handle-close"
          ensure_no_extra_arguments!(words, command)
          upload_gpio_handle_close(**options)
        when "upload-time-now", "upload-time.now"
          ensure_no_extra_arguments!(words, command)
          upload_time_now(**options)
        when "upload-time-sleep-ms", "upload-time.sleep_ms", "upload-sleep-ms"
          upload_time_sleep_ms(**time_sleep_ms_command_options(words, command, options, require_budget: false))
        when "upload-led-matrix-frame", "upload-led-matrix.frame", "upload-matrix-frame"
          upload_led_matrix_frame(**led_matrix_command_options(words, command, options, require_budget: false))
        when "store-program", "store.program"
          SessionResult.new(results: [store_program(**store_program_command_options(words, command, options))])
        when "run"
          SessionResult.new(results: [run(**options.merge(optional_budget(words, command)))])
        when "stop"
          ensure_no_extra_arguments!(words, command)
          SessionResult.new(results: [stop])
        when "blink"
          blink(**options.merge(optional_budget(words, command)))
        when "gpio-read", "gpio.read"
          gpio_read(**gpio_read_command_options(words, command, options))
        when "gpio-write", "gpio.write"
          gpio_write(**gpio_write_command_options(words, command, options))
        when "pwm-write", "pwm.write"
          pwm_write(**pwm_write_command_options(words, command, options))
        when "adc-read", "adc.read"
          adc_read(**adc_read_command_options(words, command, options))
        when "dac-write-u12", "dac.write_u12", "dac-write"
          dac_write_u12(**dac_write_u12_command_options(words, command, options))
        when "i2c-open", "i2c.open"
          i2c_open(**i2c_open_command_options(words, command, options))
        when "spi-open", "spi.open"
          spi_open(**spi_open_command_options(words, command, options))
        when "uart-open", "uart.open"
          uart_open(**uart_open_command_options(words, command, options))
        when "uart-write", "uart.write"
          uart_write(**uart_write_command_options(words, command, options))
        when "uart-read", "uart.read"
          uart_read(**uart_read_command_options(words, command, options))
        when "can-open", "can.open"
          can_open(**can_open_command_options(words, command, options))
        when "can-write", "can.write"
          can_write(**can_write_command_options(words, command, options))
        when "can-read", "can.read"
          can_read(**can_read_command_options(words, command, options))
        when "rtc-now", "rtc.now"
          rtc_now(**options.merge(optional_budget(words, command)))
        when "rtc-set", "rtc.set"
          rtc_set(**rtc_set_command_options(words, command, options))
        when "watchdog-configure", "watchdog.configure"
          watchdog_configure(**watchdog_configure_command_options(words, command, options))
        when "watchdog-kick", "watchdog.kick"
          watchdog_kick(**options.merge(optional_budget(words, command)))
        when "storage-write", "storage.write"
          storage_write(**storage_write_command_options(words, command, options))
        when "storage-read", "storage.read"
          storage_read(**storage_read_command_options(words, command, options))
        when "storage-size", "storage.size"
          storage_size(**storage_size_command_options(words, command, options))
        when "spi-transfer", "spi.transfer"
          spi_transfer(**spi_transfer_command_options(words, command, options))
        when "spi-write", "spi.write"
          spi_write(**spi_write_command_options(words, command, options))
        when "spi-read", "spi.read"
          spi_read(**spi_read_command_options(words, command, options))
        when "i2c-write-u8", "i2c.write_u8", "i2c-write"
          i2c_write_u8(**i2c_write_u8_command_options(words, command, options))
        when "i2c-write-bytes", "i2c.write"
          i2c_write(**i2c_write_command_options(words, command, options))
        when "i2c-read-u8", "i2c.read_u8", "i2c-read"
          i2c_read_u8(**i2c_read_u8_command_options(words, command, options))
        when "i2c-read-bytes", "i2c.read"
          i2c_read(**i2c_read_command_options(words, command, options))
        when "i2c-transfer", "i2c.transfer"
          i2c_transfer(**i2c_transfer_command_options(words, command, options))
        when "gpio-high", "gpio.high"
          gpio_write(**gpio_level_command_options(words, command, options, value: true))
        when "gpio-low", "gpio.low"
          gpio_write(**gpio_level_command_options(words, command, options, value: false))
        when "gpio-open", "gpio.open"
          gpio_open(**gpio_open_command_options(words, command, options))
        when "gpio-handle-read", "gpio.handle-read"
          gpio_handle_read(**options.merge(optional_budget(words, command)))
        when "gpio-handle-write", "gpio.handle-write"
          gpio_handle_write(**gpio_handle_write_command_options(words, command, options))
        when "gpio-handle-close", "gpio.handle-close"
          gpio_handle_close(**options.merge(optional_budget(words, command)))
        when "time-now", "time.now", "now"
          time_now(**options.merge(optional_budget(words, command)))
        when "time-sleep-ms", "time.sleep_ms", "sleep-ms"
          time_sleep_ms(**time_sleep_ms_command_options(words, command, options))
        when "led-matrix-frame", "led-matrix.frame", "matrix-frame"
          led_matrix_frame(**led_matrix_command_options(words, command, options))
        else
          raise UnknownSessionCommandError, "unknown Board VM session command: #{command}"
        end
      end

      private

      # The capability each operation needs, by method name.  Methods not listed
      # (hello, run, stop, module builders, raw uploads) need none.
      OPERATION_CAPABILITIES = {
        blink: "gpio.write", upload_blink: "gpio.write",
        gpio_read: "gpio.read", upload_gpio_read: "gpio.read",
        gpio_write: "gpio.write", upload_gpio_write: "gpio.write",
        gpio_high: "gpio.write", gpio_low: "gpio.write",
        gpio_open: "gpio.open", upload_gpio_open: "gpio.open",
        gpio_handle_read: "gpio.read", upload_gpio_handle_read: "gpio.read",
        gpio_handle_write: "gpio.write", upload_gpio_handle_write: "gpio.write",
        gpio_handle_close: "gpio.close", upload_gpio_handle_close: "gpio.close",
        pwm_write: "pwm.write", upload_pwm_write: "pwm.write",
        adc_read: "adc.read", upload_adc_read: "adc.read",
        dac_write_u12: "dac.write_u12", upload_dac_write_u12: "dac.write_u12",
        i2c_open: "i2c.open", upload_i2c_open: "i2c.open",
        i2c_write_u8: "i2c.write_u8", upload_i2c_write_u8: "i2c.write_u8",
        i2c_write: "i2c.write", upload_i2c_write: "i2c.write",
        i2c_read_u8: "i2c.read_u8", upload_i2c_read_u8: "i2c.read_u8",
        i2c_read: "i2c.read", upload_i2c_read: "i2c.read",
        i2c_transfer: "i2c.transfer", upload_i2c_transfer: "i2c.transfer",
        spi_open: "spi.open", upload_spi_open: "spi.open",
        spi_transfer: "spi.transfer", upload_spi_transfer: "spi.transfer",
        spi_write: "spi.transfer", upload_spi_write: "spi.transfer",
        spi_read: "spi.transfer", upload_spi_read: "spi.transfer",
        uart_open: "uart.open", upload_uart_open: "uart.open",
        uart_write: "uart.write", upload_uart_write: "uart.write",
        uart_read: "uart.read", upload_uart_read: "uart.read",
        can_open: "can.open", upload_can_open: "can.open",
        can_write: "can.write", upload_can_write: "can.write",
        can_read: "can.read", upload_can_read: "can.read",
        rtc_now: "rtc.now", upload_rtc_now: "rtc.now",
        rtc_set: "rtc.set", upload_rtc_set: "rtc.set",
        watchdog_configure: "watchdog.configure", upload_watchdog_configure: "watchdog.configure",
        watchdog_kick: "watchdog.kick", upload_watchdog_kick: "watchdog.kick",
        storage_write: "storage.write", upload_storage_write: "storage.write",
        storage_read: "storage.read", upload_storage_read: "storage.read",
        storage_size: "storage.size", upload_storage_size: "storage.size",
        time_now: "time.now_ms", upload_time_now: "time.now_ms",
        time_sleep_ms: "time.sleep_ms", upload_time_sleep_ms: "time.sleep_ms",
        sleep_ms: "time.sleep_ms", matrix_frame: "led_matrix.frame",
        led_matrix_frame: "led_matrix.frame", upload_led_matrix_frame: "led_matrix.frame",
        store_program: "program.store"
      }.freeze

      def guard_call!(name, label, args, kwargs)
        raise SessionClosedError, "#{label}: Board VM session is closed" if closed?

        CallGuard.check_values!(label, kwargs)
        check_session_values!(name, label, args, kwargs)
        require_capability!(label, OPERATION_CAPABILITIES[name])
      end

      # Checks that need Session's own vocabulary (mode names, presets, ...).
      def check_session_values!(name, label, args, kwargs)
        if name == :run_command && !args.first.is_a?(String)
          raise ArgumentError, "#{label}: command line must be a String, got #{args.first.inspect}"
        end
        watchdog = name.to_s.include?("watchdog")
        %i[timeout_ms run_response_timeout_ms].each do |key|
          next unless kwargs.key?(key)

          if watchdog && key == :timeout_ms
            CallGuard.check_integer!(label, key, kwargs[key], 0..0xFFFF_FFFF)
          else
            CallGuard.check_host_timeout!(label, key, kwargs[key])
          end
        end

        if kwargs.key?(:mode)
          reads = name.to_s.include?("read")
          code = reads ? gpio_read_mode(kwargs[:mode]) : gpio_mode(kwargs[:mode])
          unless (reads ? GPIO_READ_MODES : GPIO_MODES).value?(code)
            raise ArgumentError, "#{label}: unsupported GPIO mode: #{kwargs[:mode].inspect}"
          end
        end
        gpio_write_value(kwargs[:value]) if kwargs.key?(:value)
        if kwargs.key?(:boot_policy) && !BOOT_POLICIES.value?(boot_policy_value(kwargs[:boot_policy]))
          raise ArgumentError, "#{label}: unsupported boot policy: #{kwargs[:boot_policy].inspect}"
        end
        if %i[led_matrix_frame upload_led_matrix_frame led_matrix_frame_module matrix_frame].include?(name)
          self.class.led_matrix_words(**kwargs.slice(:words, :pattern, :preset))
        end
        check_run_flags!(label, name, kwargs[:flags]) if kwargs.key?(:flags)
        rehearse_module!(name, label, kwargs)
      end

      # Limits such as "at most N bytes on I2C" live in the Rust core, which only
      # sees them when the module is built, i.e. after HELLO and CAPS_QUERY.  So
      # when a handshake was asked for, build the module once beforehand.  It is
      # a pure function: nothing is sent.
      def rehearse_module!(name, label, kwargs)
        return unless kwargs[:handshake] || kwargs[:query_caps]

        builder = :"#{name}_module"
        return unless respond_to?(builder)

        accepted = method(builder).super_method.parameters.map(&:last)
        send(builder, **kwargs.slice(*accepted))
      rescue RuntimeError => e
        raise ArgumentError, "#{label}: #{e.message}"
      end

      def check_run_flags!(label, name, flags)
        return if flags.nil?

        if name == :run
          mask = run_flags(flags: flags, reset_vm: false, keep_handles: false, background: false)
          CallGuard.check_integer!(label, :flags, mask, 0..0xFF)
        else
          CallGuard.check_integer!(label, :flags, flags, 0..0xFF)
        end
      end

      # The board's own CAPS_REPORT wins; before one has arrived, the Rust
      # target registry's description of this board is used.  An unknown board
      # is left for the board itself to judge.
      def require_capability!(label, capability)
        return if capability.nil?

        advertised = connection.advertised_capabilities&.capability_names
        advertised ||= BoardVM.detect_target(connection.board)&.fetch("capabilities", nil)
        return if advertised.nil? || advertised.include?(capability)

        raise UnsupportedCapabilityError,
          "#{label}: board #{connection.board} does not advertise #{capability}"
      end

      def reject_board_failure!(result)
        decoded = result.decoded_response
        return unless decoded

        faulted = decoded["kind"] == "run_report" && decoded.dig("payload", "status") == "faulted"
        return unless decoded["error"] || decoded["kind"] == "error" || faulted

        raise BoardError.new(result.command, decoded, result)
      end

      def dispatch(command, frame, timeout_ms: nil, allow_timeout: false)
        response, decoded_response = connection.dispatch_protocol_frame(
          frame,
          native_session: native_session,
          timeout_ms: timeout_ms,
          allow_timeout: allow_timeout,
          expected_request_id: current_request_id,
          expected_reply_type: expected_reply_type(command)
        )
        result = ProtocolResult.new(
          command: command,
          frame: frame,
          response: response,
          decoded_response: decoded_response
        )
        # Raising here also stops a multi-frame operation at the first refusal,
        # so a rejected upload is never followed by RUN of an older program.
        reject_board_failure!(result)
        descriptor = result.board_descriptor
        connection.remember_capabilities(descriptor) if descriptor
        result
      end

      def blink_run_response_timeout_ms(high_ms, low_ms)
        [Integer(high_ms) + Integer(low_ms) + 500, 250].max
      end

      # Said by the native call that built the frame being dispatched.
      def current_request_id
        native_session.last_request_id
      end

      def default_capabilities_timeout_ms
        [connection.timeout_ms, BoardVM::DEFAULT_CAPABILITIES_TIMEOUT_MS].max
      end

      def expected_reply_type(command)
        case command
        when :hello
          "hello_ack"
        when :capabilities
          "caps_report"
        when :run, :stop
          "run_report"
        # The rest are answered with a message of their own type.
        else
          command.to_s
        end
      end

      def optional_budget(words, command)
        return {} if words.empty?

        value = words.shift
        budget = begin
          Integer(value, 10)
        rescue ArgumentError
          raise ArgumentError, "#{command} budget must be an integer: #{value}"
        end
        ensure_no_extra_arguments!(words, command)
        {instruction_budget: budget}
      end

      def store_program_command_options(words, command, options)
        merged = options.dup
        merged[:program_id] = integer_argument(words.shift, "#{command} program_id") unless words.empty?
        merged[:slot] = integer_argument(words.shift, "#{command} slot") unless words.empty?
        merged[:boot_policy] = words.shift unless words.empty?
        ensure_no_extra_arguments!(words, command)
        merged
      end

      def gpio_read_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:pin] = integer_argument(words.shift, "#{command} pin") unless words.empty?

        unless words.empty?
          mode_or_budget = words.shift
          if integer_literal?(mode_or_budget) && require_budget
            merged[:instruction_budget] = Integer(mode_or_budget, 10)
          else
            merged[:mode] = mode_or_budget
          end
        end

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires pin" unless merged.key?(:pin)

        merged
      end

      def time_sleep_ms_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:duration_ms] = integer_argument(words.shift, "#{command} duration_ms") unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires duration_ms" unless merged.key?(:duration_ms)

        merged
      end

      def led_matrix_command_options(words, command, options, require_budget: true)
        merged = options.dup
        if words.length >= 3 && words.first(3).all? { |word| integer_literal?(word) || hex_literal?(word) }
          merged[:words] = [
            numeric_argument(words.shift, "#{command} word0"),
            numeric_argument(words.shift, "#{command} word1"),
            numeric_argument(words.shift, "#{command} word2")
          ]
        elsif !words.empty?
          merged[:preset] = words.shift
        else
          merged[:preset] ||= :heart
        end

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        merged
      end

      def gpio_read_mode(mode)
        return mode if mode.is_a?(Integer)

        text = mode.to_s.tr("-", "_")
        return Integer(text, 10) if integer_literal?(text)

        GPIO_READ_MODES.fetch(text.to_sym) do
          raise ArgumentError, "unsupported GPIO read mode: #{mode.inspect}"
        end
      end

      def gpio_mode(mode)
        return mode if mode.is_a?(Integer)

        text = mode.to_s.tr("-", "_")
        return Integer(text, 10) if integer_literal?(text)

        GPIO_MODES.fetch(text.to_sym) do
          raise ArgumentError, "unsupported GPIO mode: #{mode.inspect}"
        end
      end

      def gpio_write_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:pin] = integer_argument(words.shift, "#{command} pin") unless words.empty?
        merged[:value] = gpio_write_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires pin" unless merged.key?(:pin)
        raise ArgumentError, "#{command} requires value" unless merged.key?(:value)

        merged
      end

      def pwm_write_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:pin] = integer_argument(words.shift, "#{command} pin") unless words.empty?
        merged[:duty] = pwm_duty_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires pin" unless merged.key?(:pin)
        raise ArgumentError, "#{command} requires duty" unless merged.key?(:duty)

        merged
      end

      def adc_read_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:pin] = integer_argument(words.shift, "#{command} pin") unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires pin" unless merged.key?(:pin)

        merged
      end

      def dac_write_u12_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:pin] = integer_argument(words.shift, "#{command} pin") unless words.empty?
        merged[:sample] = dac_sample_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires pin" unless merged.key?(:pin)
        raise ArgumentError, "#{command} requires sample" unless merged.key?(:sample)

        merged
      end

      def i2c_open_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:bus] = integer_argument(words.shift, "#{command} bus") unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires bus" unless merged.key?(:bus)

        merged
      end

      alias spi_open_command_options i2c_open_command_options
      alias uart_open_command_options i2c_open_command_options
      alias can_open_command_options i2c_open_command_options

      def uart_write_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:byte] = byte_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires byte" unless merged.key?(:byte)

        merged
      end

      def uart_read_command_options(words, command, options, require_budget: true)
        merged = options.dup

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        merged
      end

      alias can_write_command_options uart_write_command_options
      alias can_read_command_options uart_read_command_options
      alias rtc_now_command_options uart_read_command_options

      def rtc_set_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:epoch_seconds] = u32_value(words.shift, "#{command} epoch_seconds") unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires epoch_seconds" unless merged.key?(:epoch_seconds)

        merged
      end

      def watchdog_configure_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:timeout_ms] = u32_value(words.shift, "#{command} timeout_ms") unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires timeout_ms" unless merged.key?(:timeout_ms)

        merged
      end

      def storage_write_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:region] = byte_value(words.shift) unless words.empty?
        merged[:offset] = u16_value(words.shift, "#{command} offset") unless words.empty?
        merged[:bytes] = storage_bytes_argument(words.shift, "#{command} bytes") unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires region" unless merged.key?(:region)
        raise ArgumentError, "#{command} requires offset" unless merged.key?(:offset)
        raise ArgumentError, "#{command} requires bytes" unless merged.key?(:bytes)

        merged
      end

      def storage_read_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:region] = byte_value(words.shift) unless words.empty?
        merged[:offset] = u16_value(words.shift, "#{command} offset") unless words.empty?
        merged[:length] = storage_read_length_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires region" unless merged.key?(:region)
        raise ArgumentError, "#{command} requires offset" unless merged.key?(:offset)
        raise ArgumentError, "#{command} requires length" unless merged.key?(:length)

        merged
      end

      def storage_size_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:region] = byte_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires region" unless merged.key?(:region)

        merged
      end

      def i2c_write_u8_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:address] = integer_argument(words.shift, "#{command} address") unless words.empty?
        merged[:byte] = integer_argument(words.shift, "#{command} byte") unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires address" unless merged.key?(:address)
        raise ArgumentError, "#{command} requires byte" unless merged.key?(:byte)

        merged
      end

      def i2c_write_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:address] = integer_argument(words.shift, "#{command} address") unless words.empty?
        merged[:bytes] = i2c_bytes_argument(words.shift, "#{command} bytes") unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires address" unless merged.key?(:address)
        raise ArgumentError, "#{command} requires bytes" unless merged.key?(:bytes)

        merged
      end

      def i2c_read_u8_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:address] = integer_argument(words.shift, "#{command} address") unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires address" unless merged.key?(:address)

        merged
      end

      def i2c_read_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:address] = integer_argument(words.shift, "#{command} address") unless words.empty?
        merged[:length] = i2c_read_length_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires address" unless merged.key?(:address)
        raise ArgumentError, "#{command} requires length" unless merged.key?(:length)

        merged
      end

      def i2c_transfer_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:address] = integer_argument(words.shift, "#{command} address") unless words.empty?
        merged[:write_bytes] = i2c_bytes_argument(words.shift, "#{command} write bytes") unless words.empty?
        merged[:read_length] = i2c_read_length_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires address" unless merged.key?(:address)
        raise ArgumentError, "#{command} requires write bytes" unless merged.key?(:write_bytes)
        raise ArgumentError, "#{command} requires read length" unless merged.key?(:read_length)

        merged
      end

      def spi_transfer_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:cs_pin] = integer_argument(words.shift, "#{command} chip select pin") unless words.empty?
        merged[:write_bytes] = spi_bytes_argument(words.shift, "#{command} write bytes") unless words.empty?
        merged[:read_length] = spi_read_length_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires chip select pin" unless merged.key?(:cs_pin)
        raise ArgumentError, "#{command} requires write bytes" unless merged.key?(:write_bytes)
        raise ArgumentError, "#{command} requires read length" unless merged.key?(:read_length)

        merged
      end

      def spi_write_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:cs_pin] = integer_argument(words.shift, "#{command} chip select pin") unless words.empty?
        merged[:bytes] = spi_bytes_argument(words.shift, "#{command} bytes") unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires chip select pin" unless merged.key?(:cs_pin)
        raise ArgumentError, "#{command} requires bytes" unless merged.key?(:bytes)

        merged
      end

      def spi_read_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:cs_pin] = integer_argument(words.shift, "#{command} chip select pin") unless words.empty?
        merged[:length] = spi_read_length_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires chip select pin" unless merged.key?(:cs_pin)
        raise ArgumentError, "#{command} requires length" unless merged.key?(:length)

        merged
      end

      def gpio_open_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:pin] = integer_argument(words.shift, "#{command} pin") unless words.empty?

        unless words.empty?
          mode_or_budget = words.shift
          if integer_literal?(mode_or_budget) && require_budget
            merged[:instruction_budget] = Integer(mode_or_budget, 10)
          else
            merged[:mode] = mode_or_budget
          end
        end

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires pin" unless merged.key?(:pin)

        merged
      end

      def gpio_handle_write_command_options(words, command, options, require_budget: true)
        merged = options.dup
        merged[:value] = gpio_write_value(words.shift) unless words.empty?

        if require_budget && !words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires value" unless merged.key?(:value)

        merged
      end

      def gpio_level_command_options(words, command, options, value:)
        merged = options.dup
        merged[:pin] = integer_argument(words.shift, "#{command} pin") unless words.empty?

        unless words.empty?
          merged[:instruction_budget] = integer_argument(words.shift, "#{command} budget")
        end

        ensure_no_extra_arguments!(words, command)
        raise ArgumentError, "#{command} requires pin" unless merged.key?(:pin)

        merged.merge(value: value)
      end

      def gpio_write_value(value)
        return value if value == true || value == false
        # Only 0 and 1 are levels.  `value: 255` is a mistake, not "high".
        return value == 1 if value == 0 || value == 1

        text = value.to_s.tr("-", "_")
        return text == "1" if text == "0" || text == "1"

        GPIO_WRITE_VALUES.fetch(text.to_sym) do
          raise ArgumentError, "unsupported GPIO write value: #{value.inspect}"
        end
      end

      def pwm_duty_value(value)
        duty = if value.is_a?(Integer)
          value
        else
          begin
            Integer(value, 0)
          rescue ArgumentError
            raise ArgumentError, "PWM duty must be an integer: #{value.inspect}"
          end
        end
        raise ArgumentError, "PWM duty must fit in u16" if duty.negative? || duty > 0xFFFF

        duty
      end

      def dac_sample_value(value)
        sample = if value.is_a?(Integer)
          value
        else
          begin
            Integer(value, 0)
          rescue ArgumentError
            raise ArgumentError, "DAC sample must be an integer: #{value.inspect}"
          end
        end
        raise ArgumentError, "DAC sample must fit in u12" if sample.negative? || sample > 0x0FFF

        sample
      end

      def i2c_bytes_value(value)
        case value
        when String
          value.b
        when Array
          value.map { |byte| byte_value(byte) }.pack("C*")
        else
          [byte_value(value)].pack("C")
        end
      end

      def i2c_bytes_argument(value, name)
        raise ArgumentError, "#{name} is required" if value.nil?

        text = value.to_s
        if text.start_with?("0x", "0X")
          hex = text[2..]
          raise ArgumentError, "#{name} hex payload must contain an even number of digits" if hex.length.odd?
          raise ArgumentError, "#{name} hex payload must contain only hex digits" unless hex.match?(/\A[0-9a-fA-F]*\z/)
          return [hex].pack("H*")
        end

        if text.include?(",")
          return text.split(",").map { |byte| byte_value(byte) }.pack("C*")
        end

        i2c_bytes_value(value)
      end

      alias spi_bytes_value i2c_bytes_value
      alias spi_bytes_argument i2c_bytes_argument
      alias storage_bytes_value i2c_bytes_value
      alias storage_bytes_argument i2c_bytes_argument

      def i2c_read_length_value(value)
        byte_buffer_read_length_value(value, "I2C")
      end

      def spi_read_length_value(value)
        byte_buffer_read_length_value(value, "SPI")
      end

      def storage_read_length_value(value)
        byte_buffer_read_length_value(value, "Storage")
      end

      def byte_buffer_read_length_value(value, label)
        length = byte_value(value)
        raise ArgumentError, "#{label} read length must be at most 32 bytes" if length > 32

        length
      end

      def byte_value(value)
        byte = if value.is_a?(Integer)
          value
        else
          begin
            Integer(value, 0)
          rescue ArgumentError
            raise ArgumentError, "byte must be an integer: #{value.inspect}"
          end
        end
        raise ArgumentError, "byte must fit in u8" if byte.negative? || byte > 0xFF

        byte
      end

      def u16_value(value, name)
        integer = if value.is_a?(Integer)
          value
        else
          begin
            Integer(value, 0)
          rescue ArgumentError
            raise ArgumentError, "#{name} must be an integer: #{value.inspect}"
          end
        end
        raise ArgumentError, "#{name} must fit in u16" if integer.negative? || integer > 0xFFFF

        integer
      end

      def u32_value(value, name)
        integer = if value.is_a?(Integer)
          value
        else
          begin
            Integer(value, 0)
          rescue ArgumentError
            raise ArgumentError, "#{name} must be an integer: #{value.inspect}"
          end
        end
        raise ArgumentError, "#{name} must fit in u32" if integer.negative? || integer > 0xFFFF_FFFF

        integer
      end

      def boot_policy_value(value)
        return value if value.is_a?(Integer)

        text = value.to_s.tr("-", "_")
        return Integer(text, 10) if integer_literal?(text)

        BOOT_POLICIES.fetch(text.to_sym) do
          raise ArgumentError, "unsupported boot policy: #{value.inspect}"
        end
      end

      def run_flags(flags:, reset_vm:, keep_handles:, background:)
        return flags if flags.is_a?(Integer)

        if flags
          return Array(flags).reduce(0) do |mask, flag|
            mask | RUN_FLAGS.fetch(flag.to_s.tr("-", "_").to_sym) do
              raise ArgumentError, "unsupported run flag: #{flag.inspect}"
            end
          end
        end

        value = 0
        value |= RUN_FLAG_RESET_VM_BEFORE_RUN if reset_vm
        value |= RUN_FLAG_KEEP_HANDLES_AFTER_RUN if keep_handles
        value |= RUN_FLAG_BACKGROUND_RUN if background
        value
      end

      def integer_argument(value, name)
        Integer(value, 10)
      rescue ArgumentError
        raise ArgumentError, "#{name} must be an integer: #{value}"
      end

      def numeric_argument(value, name)
        Integer(value, 0)
      rescue ArgumentError
        raise ArgumentError, "#{name} must be an integer: #{value}"
      end

      def integer_literal?(value)
        /\A\d+\z/.match?(value.to_s)
      end

      def hex_literal?(value)
        /\A0x[[:xdigit:]]+\z/i.match?(value.to_s)
      end

      def ensure_no_extra_arguments!(words, command)
        return if words.empty?

        raise ArgumentError, "#{command} got unexpected argument: #{words.first}"
      end
    end

    CallGuard.wrap(
      Session,
      except: %i[connection native_session host_name host_nonce program_id instruction_budget closed? close]
    )
  end
end
