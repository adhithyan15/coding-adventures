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

      # The longest piece of a board's own words an exception message carries.
      MAX_BOARD_TEXT = 200

      # Control, format (which includes the bidirectional controls), line and
      # paragraph separators, and anything unprintable.
      UNSHOWABLE = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]|[^[:print:]]/

      # A board's words, safe to show on a terminal or write to a log. A
      # terminal obeys some characters: ESC starts a command, CR or LF forges a
      # line, and U+202E reorders the text around it. Each is spelled as its
      # escape.
      def self.printable(text)
        text = text.scrub("?")
        shown = text[0, MAX_BOARD_TEXT].gsub(UNSHOWABLE) { |char| format("\\u{%X}", char.ord) }
        (text.length > MAX_BOARD_TEXT) ? "#{shown}..." : shown
      end

      def initialize(command, decoded_response, result)
        @command = command
        @decoded_response = decoded_response
        @result = result
        payload = decoded_response["payload"]
        detail = if decoded_response["kind"] == "run_report"
          "program #{payload["status"]}"
        else
          # The board's words stay as sent in decoded_response; only what is
          # shown is escaped.
          [payload && payload["code"], payload && payload["message"]].compact
            .map { |part| self.class.printable(part.to_s) }.join(" ")
        end
        super("Board VM board rejected #{command}: #{detail}")
      end
    end

    # A closed Session or Connection must never emit another byte.
    class SessionClosedError < StandardError; end
  end
end
