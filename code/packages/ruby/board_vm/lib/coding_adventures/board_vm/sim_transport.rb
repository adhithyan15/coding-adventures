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

      def initialize(kind, message)
        super(message)
        @kind = kind.to_sym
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
      # `profile` and `board_id` are Rust's names for the board.
      attr_reader :endpoint, :profile, :label, :board_id

      def initialize(endpoint = SIM_ENDPOINT_SCHEME)
        unless BoardVM.sim_endpoint?(endpoint)
          raise ArgumentError, "a simulated board endpoint starts with sim://"
        end

        @link = Native::SimLink.new
        begin
          @link.open(endpoint)
        rescue RuntimeError => e
          # A refused endpoint is a bad argument.  A native panic is a fault
          # of ours, and stays the RuntimeError it was raised as.
          raise if e.message.start_with?("native_panic:")

          raise ArgumentError, e.message
        end
        @endpoint = endpoint.dup.freeze
        @profile, @label, @board_id = @link.describe
        @open = true
      end

      # The board it stands for, as the DSL names boards.
      def board
        BoardVM.board_symbol(board_id)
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
      # "humidity".
      #
      # Provisional until the device layer (BVM26 R1).  It resets the VM, so
      # a background run ends, and it replaces stored program slot 1.
      def read_bme280(bus: 0, address: 0x76)
        kind, result = link_call { @link.read_bme280(bus, address) }
        raise SimDeviceError.new(kind, result) if kind

        result.to_h { |name, unit, scale, value| [name, SimChannel.new(unit, scale, value)] }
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
