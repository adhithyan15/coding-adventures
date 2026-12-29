# frozen_string_literal: true

module CodingAdventures
  module BoardVM
    # The scheme of a simulated board's endpoint.
    SIM_ENDPOINT_SCHEME = "sim://"

    def self.sim_endpoint?(endpoint)
      endpoint.is_a?(String) && endpoint.start_with?(SIM_ENDPOINT_SCHEME)
    end

    # A sensor read on the simulated board failed.  `kind` is the driver's
    # stable error name, as a Symbol (:unsupported_board, :config, ...).
    class SimDeviceError < StandardError
      attr_reader :kind

      def initialize(message)
        super
        @kind = message.split(":", 2).first.to_sym
      end
    end

    # What the board did to its pins, as short words, oldest first.
    SimEvents = Struct.new(:listed, :dropped)

    # One integer of a reading: the quantity is value / scale, in unit.
    SimChannel = Struct.new(:unit, :scale, :value)

    # `sim://`: the virtual board, with no hardware.
    #
    # Ruby holds no simulator and no sensor driver.  The board is the Rust
    # virtual board that `board-vm --endpoint sim://` uses, and the reading
    # comes from the Rust BME280 driver (BVM26 sections 1 and 6).  This class
    # is the Ruby face of it, and one object is one board.
    #
    # The endpoint is text, never a path: "sim://" (the esp32 profile),
    # "sim://<profile>", or "sim://<scenario text>" starting
    # "board <profile>".  Only uno-r4-wifi mirrors a firmware.
    class SimTransport
      # The board each virtual profile stands for.
      BOARDS = {
        "uno-r4-wifi" => :uno_r4_wifi,
        "esp32" => :esp32_devkit_v1,
        "pico" => :raspberry_pi_pico,
        "pico-w" => :raspberry_pi_pico_w
      }.freeze

      attr_reader :endpoint, :profile, :label

      def initialize(endpoint = SIM_ENDPOINT_SCHEME)
        unless BoardVM.sim_endpoint?(endpoint)
          raise ArgumentError, "a simulated board endpoint starts with sim://"
        end

        @link = Native::SimLink.new
        begin
          @link.open(endpoint)
        rescue RuntimeError => e
          raise ArgumentError, e.message
        end
        @endpoint = endpoint.dup.freeze
        @profile, @label = @link.describe
        @open = true
      end

      def board
        BOARDS.fetch(profile)
      end

      # Send one request frame and return the frame that answers it.  The
      # board answers at once or not at all, so timeout_ms is unused.
      def transact(frame, timeout_ms: nil)
        link_call { @link.transact(frame.b) }
      end

      # The pin activity since the last call.
      def events
        listed, dropped = link_call { @link.events }
        SimEvents.new(listed, dropped)
      end

      # Read a BME280 with the Rust driver: "temperature", "pressure" and
      # "humidity".  It resets the VM first, so a background run ends.
      def read_bme280(bus: 0, address: 0x76)
        raise TransportError, "the simulated board is closed" unless open?

        channels = begin
          @link.read_bme280(bus, address)
        rescue RuntimeError => e
          raise SimDeviceError, e.message
        end
        channels.to_h { |name, unit, scale, value| [name, SimChannel.new(unit, scale, value)] }
      end

      def open?
        @open
      end

      # Forget the board.  Safe to call twice.
      def close
        @link.close
      ensure
        @open = false
      end

      private

      def link_call
        yield
      rescue RuntimeError => e
        raise TransportError, "Board VM #{label}: #{e.message}"
      end
    end
  end
end
