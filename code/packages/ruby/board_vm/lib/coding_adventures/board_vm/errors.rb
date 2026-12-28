# frozen_string_literal: true

module CodingAdventures
  module BoardVM
    # Every failure that comes "from below" (the cable, the radio, the socket)
    # is a TransportError, so one `rescue TransportError` covers them all.
    class TransportError < StandardError; end

    # The bytes arrived but cannot be trusted: corrupt, truncated, an echo of
    # our own request, or no bytes at all where a reply was owed.
    class ProtocolError < TransportError; end

    # The link worked and the board said "no".  Returning that as an ordinary
    # result would let `board.gpio.high(pin: 13)` look successful, so it raises.
    class BoardError < StandardError
      attr_reader :command, :decoded_response, :result

      def initialize(command, decoded_response, result)
        @command = command
        @decoded_response = decoded_response
        @result = result
        payload = decoded_response["payload"]
        detail = if decoded_response["kind"] == "run_report"
          "program #{payload["status"]}"
        else
          [payload && payload["code"], payload && payload["message"]].compact.join(" ")
        end
        super("Board VM board rejected #{command}: #{detail}")
      end
    end

    # A closed Session or Connection must never emit another byte.
    class SessionClosedError < StandardError; end
  end
end
