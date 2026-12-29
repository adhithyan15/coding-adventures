# frozen_string_literal: true

module CodingAdventures
  module BoardVM
    class UnsupportedBoardError < ArgumentError; end
    class DeviceSelectionError < ArgumentError; end
    class UnsupportedCapabilityError < UnsupportedBoardError; end

    class Connection
      attr_reader :board, :cargo_workspace, :runner, :transport, :connection_option, :baud_rate, :timeout_ms, :endpoint
      attr_accessor :port

      # What the board itself last said it can do (a BoardDescriptor), or nil.
      attr_reader :advertised_capabilities

      # More stale frames than this in a row means the peer is babbling; give
      # up rather than read forever.
      MAX_STALE_RESPONSES = 16
      # The request id a board puts on an error when it could not decode the
      # request (see stale_response?).
      UNDECODABLE_REQUEST_ID = 0

      def initialize(
        board:,
        port:,
        cargo_workspace:,
        runner:,
        transport:,
        connection_option:,
        endpoint:,
        baud_rate:,
        timeout_ms:,
        arduino_core: nil,
        arm_toolchain_bin: nil,
        arm_gcc: nil,
        arm_gxx: nil,
        arm_ar: nil,
        arm_compat_root: nil,
        bossac_path: nil,
        arduino_cli: nil,
        objcopy: nil,
        rustc: nil,
        target_dir: nil,
        bootloader_touch: true,
        bootloader_touch_timeout_ms: nil,
        bootloader_touch_settle_ms: nil,
        bootloader_port_wait_ms: nil,
        firmware_image: nil,
        esp_image: nil,
        esp_upload_options: nil,
        device_discovery: nil,
        pico_uf2_mount: nil,
        pico_uf2_mount_roots: nil,
        pico_uf2_upload_options: nil,
        pico_runtime_port: true,
        windows: Gem.win_platform?,
        pico_runtime_port_wait_ms: DEFAULT_PICO_RUNTIME_PORT_WAIT_MS,
        pico_runtime_port_poll_ms: DEFAULT_PICO_RUNTIME_PORT_POLL_MS,
        bluetooth_backend_plan: nil,
        console_prefix: "",
        settle_ms: SerialTransport::DEFAULT_SETTLE_MS,
        serial_transport: SerialTransport.method(:new),
        owns_transport: transport.nil?
      )
        @board = board
        @port = port
        @cargo_workspace = cargo_workspace
        @runner = runner
        @transport = transport
        # False for a transport passed in, which stays the caller's.
        @owns_transport = owns_transport
        @serial_transport = serial_transport
        @connection_option = connection_option
        @endpoint = endpoint
        @baud_rate = baud_rate
        @timeout_ms = timeout_ms
        @arduino_core = arduino_core
        @arm_toolchain_bin = arm_toolchain_bin
        @arm_gcc = arm_gcc
        @arm_gxx = arm_gxx
        @arm_ar = arm_ar
        @arm_compat_root = arm_compat_root
        @bossac_path = bossac_path
        @arduino_cli = arduino_cli
        @objcopy = objcopy
        @rustc = rustc
        @target_dir = target_dir
        @bootloader_touch = bootloader_touch
        @bootloader_touch_timeout_ms = bootloader_touch_timeout_ms
        @bootloader_touch_settle_ms = bootloader_touch_settle_ms
        @bootloader_port_wait_ms = bootloader_port_wait_ms
        @firmware_image = firmware_image || esp_image
        @esp_upload_options = esp_upload_options || {}
        @device_discovery = device_discovery || -> { BoardVM.devices }
        @pico_uf2_mount = pico_uf2_mount
        @pico_uf2_mount_roots = pico_uf2_mount_roots
        @pico_uf2_upload_options = pico_uf2_upload_options || {}
        @pico_runtime_port = pico_runtime_port
        @windows = windows
        @pico_runtime_port_wait_ms = pico_runtime_port_wait_ms
        @pico_runtime_port_poll_ms = pico_runtime_port_poll_ms
        @bluetooth_backend_plan = bluetooth_backend_plan
        @console_prefix = console_prefix
        @settle_ms = settle_ms
        @closed = false
        @advertised_capabilities = nil
        @native_session = nil
      end

      def closed?
        @closed
      end

      # Release the link.  Any later operation raises SessionClosedError.
      # Closes what this connection opened.  A transport passed in stays the
      # caller's, open, though this connection takes no more calls.
      def close
        return if @closed

        @closed = true
        release_owned_transport
      end

      def remember_capabilities(descriptor)
        @advertised_capabilities = descriptor
      end

      def led
        Led.new(self)
      end

      def led_matrix
        LedMatrix.new(self)
      end

      def time
        TimeApi.new(self)
      end

      def gpio
        Gpio.new(self)
      end

      def pwm
        Pwm.new(self)
      end

      def adc
        Adc.new(self)
      end

      def dac
        Dac.new(self)
      end

      def i2c
        I2c.new(self)
      end

      def spi
        Spi.new(self)
      end

      def uart
        Uart.new(self)
      end

      def can
        Can.new(self)
      end

      def rtc
        Rtc.new(self)
      end

      def watchdog
        Watchdog.new(self)
      end

      def storage
        Storage.new(self)
      end

      def eject
        Ejector.new(self)
      end

      def capabilities
        session.board_descriptor
      end

      def smoke!(host_name: Session::DEFAULT_HOST_NAME, host_nonce: DEFAULT_HOST_NONCE, query_caps: true)
        session.smoke(host_name: host_name, host_nonce: host_nonce, query_caps: query_caps)
      end

      def session(**options, &block)
        # One request-id sequence per connection.  If every Session restarted at
        # id 1, a reply arriving late from an earlier Session would match the
        # first request of the next one and be reported as its success.
        options[:native_session] ||= (@native_session ||= Native::Session.new)
        protocol_session = Session.new(self, **options)
        return protocol_session unless block

        yield protocol_session
        protocol_session
      end

      def flash!
        raise SessionClosedError, "Board VM connection is closed" if closed?

        if sim_connection?
          raise UnsupportedBoardError, "a simulated board cannot be flashed"
        end

        if !serial_connection? && !pico_board?
          raise UnsupportedBoardError,
            "#{connection_display_name} flashing is known in target metadata, but Ruby host flashing over #{connection_transport} is not wired yet; choose via: :serial"
        end

        # The upload tool needs the port to itself.
        release_owned_transport
        case board
        when :uno_r4_wifi
          flash_uno_r4_wifi!
        when :esp32_devkit_v1
          flash_esp32!
        when :raspberry_pi_pico, :raspberry_pi_pico_w
          flash_pico_uf2!
        else
          raise UnsupportedBoardError, "Ruby DSL flash currently supports :uno_r4_wifi, :esp32_devkit_v1, :raspberry_pi_pico, and :raspberry_pi_pico_w; got #{board.inspect}"
        end
      end

      def connection_transport
        connection_option && connection_option["transport"]
      end

      def serial_connection?
        connection_transport.nil? || connection_transport == "serial"
      end

      def wireless_connection?
        !serial_connection? && !sim_connection?
      end

      def sim_connection?
        connection_transport == "sim" || BoardVM.sim_endpoint?(endpoint)
      end

      def ota_connection?
        !!(connection_option && connection_option["ota_update"])
      end

      def blink!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        pin: 13,
        high_ms: 250,
        low_ms: 250,
        max_stack: 4
      )
        ensure_uno_r4_wifi!

        session.blink(
          program_id: program_id,
          budget: budget,
          pin: pin,
          high_ms: high_ms,
          low_ms: low_ms,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def gpio_read!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        pin:,
        mode: :input,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.gpio_read(
          program_id: program_id,
          budget: budget,
          pin: pin,
          mode: mode,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def gpio_write!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        pin:,
        value:,
        max_stack: 3
      )
        ensure_uno_r4_wifi!

        session.gpio_write(
          program_id: program_id,
          budget: budget,
          pin: pin,
          value: value,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def pwm_write!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        pin:,
        duty:,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.pwm_write(
          program_id: program_id,
          budget: budget,
          pin: pin,
          duty: duty,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def adc_read!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        pin:,
        max_stack: 1
      )
        ensure_uno_r4_wifi!

        session.adc_read(
          program_id: program_id,
          budget: budget,
          pin: pin,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def dac_write_u12!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        pin:,
        sample:,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.dac_write_u12(
          program_id: program_id,
          budget: budget,
          pin: pin,
          sample: sample,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def gpio_open!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        pin:,
        mode: :output,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.gpio_open(
          program_id: program_id,
          budget: budget,
          pin: pin,
          mode: mode,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def gpio_handle_read!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.gpio_handle_read(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack
        )
      end

      def gpio_handle_write!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        value:,
        max_stack: 3
      )
        ensure_uno_r4_wifi!

        session.gpio_handle_write(
          program_id: program_id,
          budget: budget,
          value: value,
          max_stack: max_stack
        )
      end

      def gpio_handle_close!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 1
      )
        ensure_uno_r4_wifi!

        session.gpio_handle_close(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack
        )
      end

      def time_now!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        ensure_uno_r4_wifi!

        session.time_now(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def time_sleep_ms!(
        duration_ms:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        ensure_uno_r4_wifi!

        session.time_sleep_ms(
          duration_ms: duration_ms,
          program_id: program_id,
          budget: budget,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def led_matrix_frame!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        words: nil,
        pattern: nil,
        preset: nil,
        max_stack: 3
      )
        ensure_uno_r4_wifi!

        session.led_matrix_frame(
          program_id: program_id,
          budget: budget,
          words: words,
          pattern: pattern,
          preset: preset,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def i2c_open!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        bus:,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.i2c_open(
          program_id: program_id,
          budget: budget,
          bus: bus,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def spi_open!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        bus:,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.spi_open(
          program_id: program_id,
          budget: budget,
          bus: bus,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def uart_open!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        bus:,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.uart_open(
          program_id: program_id,
          budget: budget,
          bus: bus,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def uart_write!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        byte:,
        max_stack: 3
      )
        ensure_uno_r4_wifi!

        session.uart_write(
          program_id: program_id,
          budget: budget,
          byte: byte,
          max_stack: max_stack
        )
      end

      def uart_read!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.uart_read(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack
        )
      end

      def can_open!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        bus:,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.can_open(
          program_id: program_id,
          budget: budget,
          bus: bus,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def can_write!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        byte:,
        max_stack: 3
      )
        ensure_uno_r4_wifi!

        session.can_write(
          program_id: program_id,
          budget: budget,
          byte: byte,
          max_stack: max_stack
        )
      end

      def can_read!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 2
      )
        ensure_uno_r4_wifi!

        session.can_read(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack
        )
      end

      def rtc_now!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        ensure_uno_r4_wifi!

        session.rtc_now(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def rtc_set!(
        epoch_seconds:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        ensure_uno_r4_wifi!

        session.rtc_set(
          program_id: program_id,
          budget: budget,
          epoch_seconds: epoch_seconds,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def watchdog_configure!(
        timeout_ms:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        ensure_uno_r4_wifi!

        session.watchdog_configure(
          program_id: program_id,
          budget: budget,
          timeout_ms: timeout_ms,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def watchdog_kick!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        ensure_uno_r4_wifi!

        session.watchdog_kick(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def storage_write!(
        region:,
        offset:,
        bytes:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 3
      )
        ensure_uno_r4_wifi!

        session.storage_write(
          program_id: program_id,
          budget: budget,
          region: region,
          offset: offset,
          bytes: bytes,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def storage_read!(
        region:,
        offset:,
        length:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 3
      )
        ensure_uno_r4_wifi!

        session.storage_read(
          program_id: program_id,
          budget: budget,
          region: region,
          offset: offset,
          length: length,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def storage_size!(
        region:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        ensure_uno_r4_wifi!

        session.storage_size(
          program_id: program_id,
          budget: budget,
          region: region,
          max_stack: max_stack,
          handshake: true,
          query_caps: true,
          host_nonce: host_nonce
        )
      end

      def spi_transfer!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        cs_pin:,
        write_bytes:,
        read_length:,
        max_stack: 5
      )
        ensure_uno_r4_wifi!

        session.spi_transfer(
          program_id: program_id,
          budget: budget,
          cs_pin: cs_pin,
          write_bytes: write_bytes,
          read_length: read_length,
          max_stack: max_stack
        )
      end

      def spi_write!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        cs_pin:,
        bytes:,
        max_stack: 5
      )
        ensure_uno_r4_wifi!

        session.spi_write(
          program_id: program_id,
          budget: budget,
          cs_pin: cs_pin,
          bytes: bytes,
          max_stack: max_stack
        )
      end

      def spi_read!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        cs_pin:,
        length:,
        max_stack: 5
      )
        ensure_uno_r4_wifi!

        session.spi_read(
          program_id: program_id,
          budget: budget,
          cs_pin: cs_pin,
          length: length,
          max_stack: max_stack
        )
      end

      def i2c_write_u8!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        address:,
        byte:,
        max_stack: 4
      )
        ensure_uno_r4_wifi!

        session.i2c_write_u8(
          program_id: program_id,
          budget: budget,
          address: address,
          byte: byte,
          max_stack: max_stack
        )
      end

      def i2c_write!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        address:,
        bytes:,
        max_stack: 4
      )
        ensure_uno_r4_wifi!

        session.i2c_write(
          program_id: program_id,
          budget: budget,
          address: address,
          bytes: bytes,
          max_stack: max_stack
        )
      end

      def i2c_read_u8!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        address:,
        max_stack: 3
      )
        ensure_uno_r4_wifi!

        session.i2c_read_u8(
          program_id: program_id,
          budget: budget,
          address: address,
          max_stack: max_stack
        )
      end

      def i2c_read!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        address:,
        length:,
        max_stack: 4
      )
        ensure_uno_r4_wifi!

        session.i2c_read(
          program_id: program_id,
          budget: budget,
          address: address,
          length: length,
          max_stack: max_stack
        )
      end

      def i2c_transfer!(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        address:,
        write_bytes:,
        read_length:,
        max_stack: 5
      )
        ensure_uno_r4_wifi!

        session.i2c_transfer(
          program_id: program_id,
          budget: budget,
          address: address,
          write_bytes: write_bytes,
          read_length: read_length,
          max_stack: max_stack
        )
      end

      def store_program!(
        program_id: DEFAULT_PROGRAM_ID,
        slot: DEFAULT_EJECT_SLOT,
        boot_policy: DEFAULT_BOOT_POLICY
      )
        ensure_uno_r4_wifi!

        session.store_program(
          program_id: program_id,
          slot: slot,
          boot_policy: boot_policy
        )
      end

      def eject_blink!(
        output:,
        program_id: DEFAULT_PROGRAM_ID,
        slot: DEFAULT_EJECT_SLOT,
        boot_policy: DEFAULT_BOOT_POLICY
      )
        run_tool(
          board_vm_cli_command(
            "eject", "blink",
            "--out", output,
            "--program-id", program_id.to_s,
            "--slot", slot.to_s,
            "--boot-policy", boot_policy_name(boot_policy)
          )
        )
      end

      def self.parse_new_upload_port(output)
        port = nil
        output.each_line do |line|
          marker_index = line.index("New upload port:")
          next if marker_index.nil?

          candidate = line[(marker_index + "New upload port:".length)..-1].strip
          candidate = candidate.split(/\s+/, 2).first
          port = candidate unless candidate.nil? || candidate.empty?
        end
        port
      end

      def dispatch_protocol_frame(
        frame,
        native_session:,
        timeout_ms: nil,
        allow_timeout: false,
        expected_request_id: nil,
        expected_reply_type: nil
      )
        raise SessionClosedError, "Board VM connection is closed" if closed?

        response = dispatch_frame(frame, timeout_ms: timeout_ms)
        decoded_response = decode_response(native_session, response)

        stale = 0
        while stale_response?(decoded_response, expected_request_id, expected_reply_type)
          stale += 1
          if stale > MAX_STALE_RESPONSES
            raise ProtocolError, "Board VM sent #{stale} unrelated responses and no answer to request #{expected_request_id}"
          end
          response = read_response_frame(timeout_ms: timeout_ms)
          decoded_response = decode_response(native_session, response)
        end

        [response, decoded_response]
      rescue TransportError => error
        if allow_timeout && response_timeout?(error)
          reset_active_transport_after_timeout
          return [nil, nil]
        end

        reset_owned_transport
        raise
      rescue IOError, SystemCallError => error
        # An injected transport that lets a raw I/O error escape.
        reset_owned_transport
        raise TransportError, "Board VM transport failed: #{error.class}: #{error.message}"
      end

      private

      # A tool that failed did nothing to the board.  CommandRunner raises for
      # that; a runner passed in may hand the failed result back instead.
      def run_tool(argv)
        result = runner.call(argv, chdir: cargo_workspace)
        raise CommandError.new(result) if result.respond_to?(:success?) && !result.success?

        result
      end

      def flash_uno_r4_wifi!
        result = run_tool(serial_usb_artifact_command(upload: true))
        handoff_port = self.class.parse_new_upload_port(result.output)
        adopt_uploaded_port(handoff_port) if handoff_port
        result
      end

      # The uploader's output is text from a tool.  Only a path that discovery
      # could itself have listed, or the port already in use (a udev alias
      # such as /dev/arduino), becomes the port that is opened next.
      def adopt_uploaded_port(path)
        unless path == port || Native.serial_port_path?(path, @windows)
          raise TransportError,
            "the upload finished, but the uploader named #{path.inspect}, which is not a serial port"
        end

        self.port = path
      end

      def flash_esp32!
        unless @firmware_image
          raise ArgumentError, "ESP flash requires firmware_image: or esp_image:"
        end

        result = run_tool(
          board_vm_cli_command(
            *BoardVM.esp_upload_command(
              board,
              port: port,
              image: @firmware_image,
              **esp_upload_overrides
            )
          )
        )
        result
      end

      def flash_pico_uf2!
        unless @firmware_image
          raise ArgumentError, "Pico UF2 flash requires firmware_image:"
        end

        result = run_tool(
          board_vm_cli_command(
            *BoardVM.pico_uf2_upload_command(
              board,
              image: @firmware_image,
              mount: @pico_uf2_mount,
              roots: @pico_uf2_mount_roots,
              **pico_uf2_upload_overrides
            )
          )
        )
        rediscover_pico_runtime_port! if @pico_runtime_port
        result
      end

      # Close and forget a transport this connection built.  The next exchange
      # opens one on whatever the port is by then.
      def release_owned_transport
        return unless @owns_transport

        transport = @transport
        @transport = nil
        transport.close if transport.respond_to?(:close)
      end

      def rediscover_pico_runtime_port!
        # A transport opened on the old path is of no use on the new one.
        release_owned_transport
        timeout_seconds = @pico_runtime_port_wait_ms.to_f / 1000.0
        deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + timeout_seconds
        last_error = nil

        loop do
          begin
            selected = BoardVM.select_runtime_device(board: board, devices: @device_discovery.call)
            self.port = selected.fetch("port")
            return selected
          rescue DeviceSelectionError => error
            last_error = error
          end

          break if timeout_seconds <= 0 || Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline

          remaining = deadline - Process.clock_gettime(Process::CLOCK_MONOTONIC)
          poll_seconds = [@pico_runtime_port_poll_ms.to_f / 1000.0, 0.01].max
          sleep [poll_seconds, remaining].min
        end

        raise DeviceSelectionError,
          "Pico UF2 upload finished, but no runtime serial device was found for #{board.inspect}.\n#{last_error.message}"
      end

      def ensure_uno_r4_wifi!
        return if board == :uno_r4_wifi

        raise UnsupportedBoardError, "Ruby DSL currently supports :uno_r4_wifi; got #{board.inspect}"
      end

      def serial_usb_artifact_command(upload:)
        command = cargo_command(
          "run",
          "-p", "board-vm-uno-r4-firmware",
          "--bin", "uno-r4-wifi-serialusb-artifact",
          "--"
        )
        append_option(command, "--core", @arduino_core)
        append_option(command, "--rustc", @rustc)
        append_option(command, "--arm-toolchain-bin", @arm_toolchain_bin)
        append_option(command, "--arm-gcc", @arm_gcc)
        append_option(command, "--arm-gxx", @arm_gxx)
        append_option(command, "--arm-ar", @arm_ar)
        append_option(command, "--arm-compat-root", @arm_compat_root)
        append_option(command, "--target-dir", @target_dir)
        append_option(command, "--objcopy", @objcopy)
        append_option(command, "--arduino-cli", @arduino_cli)
        append_option(command, "--bossac-path", @bossac_path)
        append_option(command, "--port", port)
        append_option(command, "--baud", baud_rate)
        append_option(command, "--timeout-ms", timeout_ms)
        append_option(command, "--bootloader-touch-timeout-ms", @bootloader_touch_timeout_ms)
        append_option(command, "--bootloader-touch-settle-ms", @bootloader_touch_settle_ms)
        append_option(command, "--bootloader-port-wait-ms", @bootloader_port_wait_ms)
        command << "--no-bootloader-touch" unless @bootloader_touch
        command << "--upload" if upload
        command
      end

      def board_vm_cli_command(*args)
        cargo_command("run", "-p", "board-vm-cli", "--bin", "board-vm", "--", *args)
      end

      def esp_upload_overrides
        overrides = {}
        @esp_upload_options.each do |key, value|
          overrides[key.to_sym] = value
        end
        overrides[:baud_rate] = baud_rate unless overrides.key?(:baud_rate)
        overrides[:timeout_ms] = timeout_ms unless overrides.key?(:timeout_ms)
        overrides
      end

      def pico_uf2_upload_overrides
        overrides = {}
        @pico_uf2_upload_options.each do |key, value|
          overrides[key.to_sym] = value
        end
        overrides
      end

      # One request, one reply.  A transport that can only write is refused
      # before anything is written: it could never say what the board did.
      def dispatch_frame(frame, timeout_ms: nil)
        unless active_transport.respond_to?(:transact)
          raise TransportError, "Board VM transport must respond to #transact"
        end

        response = active_transport.transact(frame, timeout_ms: timeout_ms || self.timeout_ms)
        # `transact` promises a reply.  nil here used to count as success.
        raise ProtocolError, "Board VM transport returned no response" if response.nil?

        response
      end

      def read_response_frame(timeout_ms: nil)
        unless active_transport.respond_to?(:read)
          raise TransportError, "Board VM transport cannot discard stale responses without #read"
        end

        response = active_transport.read(timeout_ms: timeout_ms || self.timeout_ms)
        raise ProtocolError, "Board VM transport returned no response" if response.nil?

        response
      end

      def active_transport
        return @transport if @transport
        return @transport = SimTransport.new(endpoint) if BoardVM.sim_endpoint?(endpoint)

        if tcp_endpoint_connection?
          unless endpoint && !endpoint.to_s.empty?
            raise TransportError,
              "#{connection_display_name} requires a Board VM TCP endpoint; pass endpoint: \"tcp://host:port\" or choose via: :serial"
          end

          return @transport = TcpTransport.new(endpoint: endpoint, timeout_ms: timeout_ms)
        end

        if bluetooth_endpoint_connection?
          unless endpoint && !endpoint.to_s.empty?
            raise TransportError,
              "#{connection_display_name} requires a Board VM Bluetooth endpoint; pass endpoint: ... or choose via: :serial"
          end

          return @transport = BluetoothTransport.new(
            endpoint: endpoint,
            timeout_ms: timeout_ms,
            backend: @bluetooth_backend_plan
          )
        end

        unless serial_connection?
          raise TransportError,
            "#{connection_display_name} requires an injected Board VM transport endpoint; pass transport: or choose via: :serial"
        end
        if port.nil? || port.to_s.empty?
          raise TransportError, "USB/serial Board VM connection requires a serial port"
        end

        @transport = @serial_transport.call(
          port: port,
          baud_rate: baud_rate,
          timeout_ms: timeout_ms,
          console_prefix: @console_prefix,
          settle_ms: @settle_ms
        )
      end

      def tcp_endpoint_connection?
        connection_option &&
          (connection_option["endpoint_transport"] == "tcp_socket" ||
            connection_option["endpoint_scheme"] == "tcp")
      end

      def bluetooth_endpoint_connection?
        connection_option &&
          (["bluetooth_le", "bluetooth_classic"].include?(connection_option["transport"]) ||
            ["bluetooth_le_gatt", "bluetooth_classic_rfcomm"].include?(connection_option["endpoint_transport"]) ||
            ["ble", "btspp", "rfcomm"].include?(connection_option["endpoint_scheme"]))
      end

      def connection_display_name
        return "Board VM connection" unless connection_option

        connection_option["display_name"] || connection_option["transport"] || "Board VM connection"
      end

      def pico_board?
        %i[raspberry_pi_pico raspberry_pi_pico_w].include?(board)
      end

      def decode_response(session, response)
        unless response.is_a?(String) && !response.empty?
          raise ProtocolError, "Board VM transport returned an unusable response: #{response.class}"
        end

        decoded = begin
          session.decode_response(response)
        rescue RuntimeError, ArgumentError => e
          raise ProtocolError, "corrupt Board VM response: #{e.message}"
        end
        # A looped-back TX/RX pair hands us our own request, whose id and type
        # both match.  Real replies carry the response flag.
        if decoded && decoded["response"] == false
          raise ProtocolError, "Board VM transport echoed a request instead of a response"
        end

        decoded
      end

      # Our own stream transports reopen lazily, so dropping a failed one gives
      # the next call a clean stream with no half-read frame in it.  Injected
      # custom transports are the caller's to manage.
      def reset_owned_transport
        case @transport
        when SerialTransport, TcpTransport, BluetoothTransport then @transport.close
        end
      end

      # A reply to some earlier request is skipped; anything else is the answer.
      #
      # One error is never skipped even though its id does not match: an error
      # with request id 0. The board sends it when it could not decode the
      # request at all (a corrupted frame, a bad CRC), so it cannot know the
      # request's id. It is the answer to the one request in flight, and
      # skipping it would let a refused RUN look like success to a caller that
      # tolerates a timeout (Led#blink).
      #
      #   reply                      expected id 5    verdict
      #   ------------------------   -------------    -----------------
      #   id 5, any kind             5                answer
      #   id 4, any kind             5                stale, keep reading
      #   id 0, error                5                answer (undecodable request)
      #   id 0, not an error         5                stale
      def stale_response?(decoded_response, expected_request_id, expected_reply_type)
        return false if decoded_response.nil?

        error = decoded_response["error"] || decoded_response["kind"] == "error"
        return false if error && decoded_response["request_id"] == UNDECODABLE_REQUEST_ID
        return true if expected_request_id && decoded_response["request_id"] != expected_request_id
        return false if error

        # By message type, as the Python SDK does: a STORE_PROGRAM reply has no
        # body, so what its payload decodes to is only "raw".
        expected_reply_type && decoded_response["message_type"] != expected_reply_type
      end

      def response_timeout?(error)
        error.message.include?("timed out waiting for Board VM response")
      end

      def reset_active_transport_after_timeout
        @transport.close if @transport.respond_to?(:close)
      end

      def cargo_command(*args)
        ["cargo"] + args
      end

      def append_option(command, option, value)
        return if value.nil?

        command << option << value.to_s
      end

      def boot_policy_name(policy)
        case policy
        when :store_only then "store-only"
        when :run_at_boot then "run-at-boot"
        when :run_if_no_host then "run-if-no-host"
        else policy.to_s
        end
      end
    end

    class Led
      def initialize(connection)
        @connection = connection
      end

      def blink(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        pin: 13,
        high_ms: 250,
        low_ms: 250,
        max_stack: 4
      )
        @connection.blink!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          pin: pin,
          high_ms: high_ms,
          low_ms: low_ms,
          max_stack: max_stack
        )
      end
    end

    class LedMatrix
      def initialize(connection)
        @connection = connection
      end

      def frame(
        words: nil,
        pattern: nil,
        preset: nil,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 3
      )
        @connection.led_matrix_frame!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          words: words,
          pattern: pattern,
          preset: preset,
          max_stack: max_stack
        )
      end

      def heart(**options)
        frame(preset: :heart, **options)
      end

      def happy(**options)
        frame(preset: :happy, **options)
      end

      def clear(**options)
        frame(preset: :clear, **options)
      end
    end

    class TimeApi
      def initialize(connection)
        @connection = connection
      end

      def now_ms(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        @connection.time_now!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          max_stack: max_stack
        )
      end

      def sleep_ms(
        duration_ms,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        @connection.time_sleep_ms!(
          duration_ms: duration_ms,
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          max_stack: max_stack
        )
      end
    end

    class Gpio
      def initialize(connection)
        @connection = connection
      end

      def read(
        pin:,
        mode: :input,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 2
      )
        @connection.gpio_read!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          pin: pin,
          mode: mode,
          max_stack: max_stack
        )
      end

      def write(
        pin:,
        value:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 3
      )
        @connection.gpio_write!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          pin: pin,
          value: value,
          max_stack: max_stack
        )
      end

      def high(pin:, **options)
        write(pin: pin, value: true, **options)
      end

      def low(pin:, **options)
        write(pin: pin, value: false, **options)
      end

      def open(
        pin:,
        mode: :output,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 2
      )
        @connection.gpio_open!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          pin: pin,
          mode: mode,
          max_stack: max_stack
        )
      end

      def handle_read(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 2
      )
        @connection.gpio_handle_read!(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack
        )
      end

      def handle_write(
        value:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 3
      )
        @connection.gpio_handle_write!(
          program_id: program_id,
          budget: budget,
          value: value,
          max_stack: max_stack
        )
      end

      def handle_close(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 1
      )
        @connection.gpio_handle_close!(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack
        )
      end
    end

    class Pwm
      def initialize(connection)
        @connection = connection
      end

      def write(
        pin:,
        duty:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 2
      )
        @connection.pwm_write!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          pin: pin,
          duty: duty,
          max_stack: max_stack
        )
      end

      def off(pin:, **options)
        write(pin: pin, duty: 0, **options)
      end

      def full(pin:, **options)
        write(pin: pin, duty: 0xFFFF, **options)
      end
    end

    class Adc
      def initialize(connection)
        @connection = connection
      end

      def read(
        pin:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        @connection.adc_read!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          pin: pin,
          max_stack: max_stack
        )
      end
    end

    class Dac
      def initialize(connection)
        @connection = connection
      end

      def write_u12(
        pin:,
        sample:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 2
      )
        @connection.dac_write_u12!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          pin: pin,
          sample: sample,
          max_stack: max_stack
        )
      end
      alias write write_u12

      def off(pin:, **options)
        write_u12(pin: pin, sample: 0, **options)
      end

      def midpoint(pin:, **options)
        write_u12(pin: pin, sample: 0x0800, **options)
      end

      def full(pin:, **options)
        write_u12(pin: pin, sample: 0x0FFF, **options)
      end
    end

    class I2c
      def initialize(connection)
        @connection = connection
      end

      def open(
        bus:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 2
      )
        @connection.i2c_open!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          bus: bus,
          max_stack: max_stack
        )
      end

      def write_u8(
        address:,
        byte:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 4
      )
        @connection.i2c_write_u8!(
          program_id: program_id,
          budget: budget,
          address: address,
          byte: byte,
          max_stack: max_stack
        )
      end

      def write(
        address:,
        bytes:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 4
      )
        @connection.i2c_write!(
          program_id: program_id,
          budget: budget,
          address: address,
          bytes: bytes,
          max_stack: max_stack
        )
      end

      def read_u8(
        address:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 3
      )
        @connection.i2c_read_u8!(
          program_id: program_id,
          budget: budget,
          address: address,
          max_stack: max_stack
        )
      end

      def read(
        address:,
        length:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 4
      )
        @connection.i2c_read!(
          program_id: program_id,
          budget: budget,
          address: address,
          length: length,
          max_stack: max_stack
        )
      end

      def transfer(
        address:,
        write_bytes:,
        read_length:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 5
      )
        @connection.i2c_transfer!(
          program_id: program_id,
          budget: budget,
          address: address,
          write_bytes: write_bytes,
          read_length: read_length,
          max_stack: max_stack
        )
      end

    end

    class Spi
      def initialize(connection)
        @connection = connection
      end

      def open(
        bus:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 2
      )
        @connection.spi_open!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          bus: bus,
          max_stack: max_stack
        )
      end

      def transfer(
        cs_pin:,
        write_bytes:,
        read_length:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 5
      )
        @connection.spi_transfer!(
          program_id: program_id,
          budget: budget,
          cs_pin: cs_pin,
          write_bytes: write_bytes,
          read_length: read_length,
          max_stack: max_stack
        )
      end

      def write(
        cs_pin:,
        bytes:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 5
      )
        @connection.spi_write!(
          program_id: program_id,
          budget: budget,
          cs_pin: cs_pin,
          bytes: bytes,
          max_stack: max_stack
        )
      end

      def read(
        cs_pin:,
        length:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 5
      )
        @connection.spi_read!(
          program_id: program_id,
          budget: budget,
          cs_pin: cs_pin,
          length: length,
          max_stack: max_stack
        )
      end

    end

    class Uart
      def initialize(connection)
        @connection = connection
      end

      def open(
        bus:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 2
      )
        @connection.uart_open!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          bus: bus,
          max_stack: max_stack
        )
      end

      def write(
        byte:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 3
      )
        @connection.uart_write!(
          program_id: program_id,
          budget: budget,
          byte: byte,
          max_stack: max_stack
        )
      end

      def read(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 2
      )
        @connection.uart_read!(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack
        )
      end
    end

    class Can
      def initialize(connection)
        @connection = connection
      end

      def open(
        bus:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 2
      )
        @connection.can_open!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          bus: bus,
          max_stack: max_stack
        )
      end

      def write(
        byte:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 3
      )
        @connection.can_write!(
          program_id: program_id,
          budget: budget,
          byte: byte,
          max_stack: max_stack
        )
      end

      def read(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        max_stack: 2
      )
        @connection.can_read!(
          program_id: program_id,
          budget: budget,
          max_stack: max_stack
        )
      end
    end

    class Rtc
      def initialize(connection)
        @connection = connection
      end

      def now(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        @connection.rtc_now!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          max_stack: max_stack
        )
      end

      def set(
        epoch_seconds:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        @connection.rtc_set!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          epoch_seconds: epoch_seconds,
          max_stack: max_stack
        )
      end
    end

    class Watchdog
      def initialize(connection)
        @connection = connection
      end

      def configure(
        timeout_ms:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        @connection.watchdog_configure!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          timeout_ms: timeout_ms,
          max_stack: max_stack
        )
      end

      def kick(
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        @connection.watchdog_kick!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          max_stack: max_stack
        )
      end
    end

    class Storage
      def initialize(connection)
        @connection = connection
      end

      def write(
        region:,
        offset:,
        bytes:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 3
      )
        @connection.storage_write!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          region: region,
          offset: offset,
          bytes: bytes,
          max_stack: max_stack
        )
      end

      def read(
        region:,
        offset:,
        length:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 3
      )
        @connection.storage_read!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          region: region,
          offset: offset,
          length: length,
          max_stack: max_stack
        )
      end

      def size(
        region:,
        program_id: DEFAULT_PROGRAM_ID,
        budget: DEFAULT_INSTRUCTION_BUDGET,
        host_nonce: DEFAULT_HOST_NONCE,
        max_stack: 1
      )
        @connection.storage_size!(
          program_id: program_id,
          budget: budget,
          host_nonce: host_nonce,
          region: region,
          max_stack: max_stack
        )
      end
    end

    class Ejector
      def initialize(connection)
        @connection = connection
      end

      def blink(
        to:,
        program_id: DEFAULT_PROGRAM_ID,
        slot: DEFAULT_EJECT_SLOT,
        boot_policy: DEFAULT_BOOT_POLICY
      )
        @connection.eject_blink!(
          output: to,
          program_id: program_id,
          slot: slot,
          boot_policy: boot_policy
        )
      end
    end

    # Every user-facing operation is checked before it can emit a byte.
    class Connection
      private

      def guard_call!(_name, label, _args, _kwargs)
        raise SessionClosedError, "#{label}: Board VM connection is closed" if closed?
      end
    end
    CallGuard.wrap(
      Connection,
      except: %i[
        board cargo_workspace runner transport connection_option baud_rate timeout_ms endpoint port port=
        advertised_capabilities closed? close connection_transport serial_connection?
        wireless_connection? ota_connection? dispatch_protocol_frame remember_capabilities
      ]
    )

    [Led, LedMatrix, TimeApi, Gpio, Pwm, Adc, Dac, I2c, Spi, Uart, Can, Rtc, Watchdog, Storage, Ejector].each do |facade|
      CallGuard.wrap(facade)
      facade.class_eval do
        private

        def guard_call!(_name, _label, _args, _kwargs)
          # Values are checked by the Session method this facade ends up in.
        end
      end
    end
  end
end
