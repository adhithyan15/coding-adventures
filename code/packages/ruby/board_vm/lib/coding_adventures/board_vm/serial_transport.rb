# frozen_string_literal: true

module CodingAdventures
  module BoardVM
    # A board on a serial port.
    #
    # Ruby holds no serial code.  A fresh serial port can be full of answers to
    # an earlier session, console text, or bytes a host driver is replaying, and
    # getting past that is written once, in Rust (`board_vm_session::link`,
    # BVM04h 2.3).  This class is the Ruby face of it:
    #
    #   transact(frame) -> open (in step, first time) -> exchange -> reply frame
    #                      any failure closes the port; the next call reopens it
    #
    # Nothing is retried for you: a RUN that timed out may still have run.
    class SerialTransport
      DEFAULT_SETTLE_MS = 2_000

      attr_reader :port, :baud_rate, :timeout_ms

      # `link` is anything with the five methods of `Native::SerialLink`:
      # open, transact, ping, open? and close.  Tests pass a fake.
      #
      # `console_prefix` names the text chunks of firmware that prints on the
      # protocol's wire ("#BVM" for the benchmark build); "" drops none.
      # `pseudo_terminal` is for tests with a fake board behind a pty.
      def initialize(
        port:,
        baud_rate: DEFAULT_BAUD_RATE,
        timeout_ms: DEFAULT_TIMEOUT_MS,
        console_prefix: "",
        settle_ms: DEFAULT_SETTLE_MS,
        pseudo_terminal: false,
        link: Native::SerialLink.new
      )
        @port = port.to_s
        @baud_rate = baud_rate
        @timeout_ms = timeout_ms
        @console_prefix = console_prefix
        @settle_ms = settle_ms
        @pseudo_terminal = pseudo_terminal
        @link = link
        @opened = false
      end

      # Open the port now instead of on the first frame.
      def open
        return self if @opened

        link_call do
          @link.open(@port, @baud_rate, @timeout_ms, @console_prefix, @settle_ms, @pseudo_terminal)
        end
        @opened = true
        self
      end

      # Send one request frame and return the frame that answers it.
      def transact(frame, timeout_ms: @timeout_ms)
        open
        link_call { @link.transact(frame.b, timeout_ms.ceil) }
      end

      # PING.  A board that is printing a trace answers once it has printed, so
      # after a RUN this returns when the whole trace has been received.
      def ping(timeout_ms: @timeout_ms)
        open
        link_call { @link.ping(timeout_ms.ceil) }
      end

      def open?
        @opened && @link.open?
      end

      # Waits for the line to be quiet, then closes.  Safe to call twice.
      def close
        @link.close
      ensure
        @opened = false
      end

      private

      # Every failure below is the cable's or the board's: one error class.
      def link_call
        yield
      rescue RuntimeError => e
        raise TransportError, "Board VM serial port #{@port}: #{e.message}"
      end
    end
  end
end
