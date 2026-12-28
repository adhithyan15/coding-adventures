# frozen_string_literal: true

require "io/wait"
require "rbconfig"
require "socket"
require "uri"

module CodingAdventures
  module BoardVM
    ProtocolResult = Struct.new(
      :command,
      :frame,
      :response,
      :decoded_response,
      keyword_init: true
    ) do
      def kind
        decoded_response && decoded_response["kind"]
      end

      def payload
        decoded_response && decoded_response["payload"]
      end

      def board_descriptor
        BoardDescriptor.from_decoded_response(decoded_response)
      end

      def error?
        !!(decoded_response && decoded_response["error"])
      end
    end

    SessionResult = Struct.new(
      :results,
      :frames,
      :responses,
      :decoded_responses,
      keyword_init: true
    ) do
      def initialize(results: nil, frames: nil, responses: nil, decoded_responses: nil)
        results ||= []
        frames ||= results.map(&:frame)
        responses ||= results.map(&:response)
        decoded_responses ||= results.map(&:decoded_response)
        super(
          results: results,
          frames: frames,
          responses: responses,
          decoded_responses: decoded_responses
        )
      end

      def error?
        results.any?(&:error?)
      end

      def last_result
        results.last
      end

      def kind
        last_result && last_result.kind
      end

      def payload
        last_result && last_result.payload
      end

      def board_descriptor
        results.each do |result|
          descriptor = result.board_descriptor
          return descriptor if descriptor
        end
        nil
      end
    end

    # Shared byte plumbing for the three stream transports.
    module StreamIO
      # A Board VM frame is tiny; a peer that streams this much without a
      # delimiter is broken, and buffering it further only wastes memory.
      MAX_FRAME_BYTES = 64 * 1024

      private

      # `IO#write` blocks for as long as the peer refuses to drain, which on a
      # wedged board is forever.  Write in non-blocking slices against a
      # deadline instead, so a stalled link becomes an error.
      def write_all(stream, bytes, timeout_ms, target)
        deadline = monotonic_now + (timeout_ms.to_f / 1000.0)
        offset = 0
        while offset < bytes.bytesize
          written = stream.write_nonblock(bytes.byteslice(offset, bytes.bytesize - offset), exception: false)
          if written == :wait_writable
            remaining = deadline - monotonic_now
            if remaining <= 0 || IO.select(nil, [stream], nil, remaining).nil?
              raise TransportError, "timed out writing Board VM frame to #{target}"
            end
          else
            offset += written
          end
        end
        stream.flush
      end

      def check_frame_size!(response, target)
        return if response.bytesize <= MAX_FRAME_BYTES

        raise ProtocolError, "Board VM response from #{target} exceeds #{MAX_FRAME_BYTES} bytes without a delimiter"
      end
    end

    class SerialTransport
      include StreamIO

      FRAME_DELIMITER = "\x00".b

      def initialize(port:, baud_rate:, timeout_ms:)
        @port = port
        @baud_rate = baud_rate
        @timeout_ms = timeout_ms
        @io = nil
      end

      def transact(frame, timeout_ms: @timeout_ms)
        write(frame)
        read_frame(timeout_ms: timeout_ms)
      end

      def read(timeout_ms: @timeout_ms)
        read_frame(timeout_ms: timeout_ms)
      end

      def write(frame)
        write_all(io, frame.b, @timeout_ms, @port)
      rescue SystemCallError, IOError => e
        raise TransportError, "failed to write Board VM frame to #{@port}: #{e.message}"
      end

      def close
        @io&.close
      ensure
        @io = nil
      end

      private

      def io
        @io ||= begin
          configure_port
          File.open(@port, "r+b")
        rescue SystemCallError => e
          raise TransportError, "failed to open Board VM serial port #{@port}: #{e.message}"
        end
      end

      def configure_port
        flag = RbConfig::CONFIG.fetch("host_os").match?(/darwin|bsd/) ? "-f" : "-F"
        return if system("stty", flag, @port, @baud_rate.to_s, "raw", "-echo")

        raise TransportError, "failed to configure Board VM serial port #{@port}"
      end

      def read_frame(timeout_ms:)
        deadline = monotonic_now + (timeout_ms.to_f / 1000.0)
        response = +"".b

        loop do
          remaining = deadline - monotonic_now
          raise TransportError, "timed out waiting for Board VM response on #{@port}" if remaining <= 0

          readable = IO.select([io], nil, nil, remaining)
          next if readable.nil?

          byte = io.read_nonblock(1, exception: false)
          next if byte == :wait_readable
          raise TransportError, "Board VM serial port #{@port} closed" if byte.nil? || byte.empty?

          response << byte
          return response if byte == FRAME_DELIMITER

          check_frame_size!(response, @port)
        end
      rescue SystemCallError, IOError => e
        raise TransportError, "failed to read Board VM response from #{@port}: #{e.message}"
      end

      def monotonic_now
        Process.clock_gettime(Process::CLOCK_MONOTONIC)
      end
    end

    class TcpTransport
      include StreamIO

      FRAME_DELIMITER = "\x00".b

      attr_reader :endpoint

      def initialize(endpoint:, timeout_ms:)
        @endpoint = endpoint.to_s
        @timeout_ms = timeout_ms
        @host, @port = parse_endpoint(@endpoint)
        @io = nil
      end

      def transact(frame, timeout_ms: @timeout_ms)
        write(frame)
        read_frame(timeout_ms: timeout_ms)
      end

      def read(timeout_ms: @timeout_ms)
        read_frame(timeout_ms: timeout_ms)
      end

      def write(frame)
        write_all(io, frame.b, @timeout_ms, @endpoint)
      rescue SystemCallError, IOError => e
        raise TransportError, "failed to write Board VM frame to #{@endpoint}: #{e.message}"
      end

      def close
        @io&.close
      ensure
        @io = nil
      end

      private

      def io
        @io ||= begin
          # A bare TCPSocket.new waits for the OS default (over a minute).
          socket = Socket.tcp(@host, @port, connect_timeout: @timeout_ms.to_f / 1000.0)
          socket.setsockopt(Socket::IPPROTO_TCP, Socket::TCP_NODELAY, 1)
          socket
        rescue SystemCallError, SocketError, IOError => e
          raise TransportError, "failed to open Board VM TCP endpoint #{@endpoint}: #{e.message}"
        end
      end

      def parse_endpoint(endpoint)
        uri = URI.parse(endpoint.include?("://") ? endpoint : "tcp://#{endpoint}")
        unless uri.scheme == "tcp" && uri.host && uri.port
          raise TransportError, "Board VM TCP endpoint must look like tcp://host:port"
        end

        [uri.host, uri.port]
      rescue URI::InvalidURIError => e
        raise TransportError, "invalid Board VM TCP endpoint #{endpoint.inspect}: #{e.message}"
      end

      def read_frame(timeout_ms:)
        deadline = monotonic_now + (timeout_ms.to_f / 1000.0)
        response = +"".b

        loop do
          remaining = deadline - monotonic_now
          raise TransportError, "timed out waiting for Board VM response on #{@endpoint}" if remaining <= 0

          readable = IO.select([io], nil, nil, remaining)
          next if readable.nil?

          byte = io.read_nonblock(1, exception: false)
          next if byte == :wait_readable
          raise TransportError, "Board VM TCP endpoint #{@endpoint} closed" if byte.nil? || byte.empty?

          response << byte
          return response if byte == FRAME_DELIMITER

          check_frame_size!(response, @endpoint)
        end
      rescue SystemCallError, IOError => e
        raise TransportError, "failed to read Board VM response from #{@endpoint}: #{e.message}"
      end

      def monotonic_now
        Process.clock_gettime(Process::CLOCK_MONOTONIC)
      end
    end

    class BluetoothTransport
      include StreamIO

      FRAME_DELIMITER = "\x00".b

      attr_reader :endpoint, :backend, :stream_path

      # `native_exchange` is the OS radio call, `->(endpoint, frame) { reply }`.
      # Tests pass a fake radio here.
      def initialize(endpoint:, timeout_ms:, backend: nil, native_exchange: nil)
        @native_exchange = native_exchange || BoardVM.method(:bluetooth_transact)
        @endpoint = endpoint.to_s
        @timeout_ms = timeout_ms
        @backend = backend || BoardVM.bluetooth_backend(@endpoint)
        raise TransportError, "unsupported Board VM Bluetooth endpoint #{@endpoint.inspect}" unless @backend

        @stream_path = @backend["stream_path"]
        @native_transport = !!@backend["native_transport"]
        @io = nil
      end

      def status
        @backend["status"]
      end

      def native_transport?
        @native_transport
      end

      def transact(frame, timeout_ms: @timeout_ms)
        return native_transact(frame) if native_transport?

        write(frame)
        read_frame(timeout_ms: timeout_ms)
      end

      def read(timeout_ms: @timeout_ms)
        if native_transport?
          raise TransportError, "native Board VM Bluetooth transport requires #transact"
        end

        read_frame(timeout_ms: timeout_ms)
      end

      def write(frame)
        if native_transport?
          raise TransportError, "native Board VM Bluetooth transport requires #transact"
        end

        write_all(io, frame.b, @timeout_ms, @endpoint)
      rescue SystemCallError, IOError => e
        raise TransportError, "failed to write Board VM frame to #{@endpoint}: #{e.message}"
      end

      def close
        @io&.close
      ensure
        @io = nil
      end

      private

      # The Rust core reports radio failures as RuntimeError; callers only
      # have to know about TransportError.
      def native_transact(frame)
        @native_exchange.call(@endpoint, frame)
      rescue RuntimeError, IOError, SystemCallError => e
        raise TransportError, "Board VM Bluetooth exchange with #{@endpoint} failed: #{e.message}"
      end

      def io
        @io ||= begin
          unless status == "ready" && @stream_path && !@stream_path.empty?
            message = @backend["message"] || "Bluetooth backend is not ready"
            raise TransportError, "failed to open Board VM Bluetooth endpoint #{@endpoint}: #{message}"
          end
          File.open(@stream_path, "r+b")
        rescue SystemCallError => e
          raise TransportError, "failed to open Board VM Bluetooth stream #{@stream_path}: #{e.message}"
        end
      end

      def read_frame(timeout_ms:)
        deadline = monotonic_now + (timeout_ms.to_f / 1000.0)
        response = +"".b

        loop do
          remaining = deadline - monotonic_now
          raise TransportError, "timed out waiting for Board VM response on #{@endpoint}" if remaining <= 0

          readable = IO.select([io], nil, nil, remaining)
          next if readable.nil?

          byte = io.read_nonblock(1, exception: false)
          next if byte == :wait_readable
          raise TransportError, "Board VM Bluetooth endpoint #{@endpoint} closed" if byte.nil? || byte.empty?

          response << byte
          return response if byte == FRAME_DELIMITER

          check_frame_size!(response, @endpoint)
        end
      rescue SystemCallError, IOError => e
        raise TransportError, "failed to read Board VM response from #{@endpoint}: #{e.message}"
      end

      def monotonic_now
        Process.clock_gettime(Process::CLOCK_MONOTONIC)
      end
    end
  end
end
