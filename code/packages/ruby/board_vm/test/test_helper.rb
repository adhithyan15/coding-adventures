# frozen_string_literal: true

require "minitest/autorun"
require "stringio"
require "coding_adventures_board_vm"
require_relative "fake_board"

class FakeRunner
  attr_reader :calls

  def initialize(results = [])
    @results = results
    @calls = []
  end

  def call(argv, chdir: nil)
    @calls << {argv: argv, chdir: chdir}
    @results.shift || CodingAdventures::BoardVM::CommandResult.new(argv, chdir, "", "", 0)
  end
end

class FakeTransactTransport
  attr_reader :frames, :timeout_values

  def initialize(responses = [], board: FakeBoard.new)
    @board = board
    @responses = responses
    @frames = []
    @timeout_values = []
  end

  def transact(frame, timeout_ms:)
    @frames << frame
    @timeout_values << timeout_ms
    @responses.shift || @board.reply(frame)
  end
end

# For the tests that look at the frames a call builds.  The call still needs a
# board that answers, one that has every capability the DSL guards on.
class FakeWriteTransport < FakeTransactTransport
  CAPABILITIES = (FakeBoard::ALL_CAPABILITIES | %w[
    adc.read can.open can.read can.write dac.write_u12 gpio.close gpio.high gpio.low gpio.open
    gpio.read gpio.write i2c.open i2c.read i2c.read_u8 i2c.transfer i2c.write i2c.write_u8
    led_matrix.frame program.store pwm.write rtc.now rtc.set spi.open spi.read spi.transfer
    spi.write storage.read storage.size storage.write time.now time.now_ms time.sleep_ms
    uart.open uart.read uart.write watchdog.configure watchdog.kick
  ]).freeze

  def initialize
    super([], board: FakeBoard.new(capabilities: CAPABILITIES))
  end
end

class FakeReadAfterTransactTransport
  attr_reader :frames, :timeout_values, :read_timeout_values

  def initialize(responses)
    @responses = responses
    @frames = []
    @timeout_values = []
    @read_timeout_values = []
  end

  def transact(frame, timeout_ms:)
    @frames << frame
    @timeout_values << timeout_ms
    @responses.shift
  end

  def read(timeout_ms:)
    @read_timeout_values << timeout_ms
    @responses.shift
  end
end

class FakeDecodedSession
  def initialize(decoded_by_response)
    @decoded_by_response = decoded_by_response
  end

  def decode_response(response)
    @decoded_by_response.fetch(response)
  end
end

class FakeTimeoutTransport
  attr_reader :frames, :timeout_values

  def initialize(timeout_at:)
    @timeout_at = timeout_at
    @frames = []
    @timeout_values = []
    @closed = false
    @board = FakeBoard.new
  end

  def transact(frame, timeout_ms:)
    @frames << frame
    @timeout_values << timeout_ms
    return @board.reply(frame) unless @frames.length == @timeout_at

    raise CodingAdventures::BoardVM::TransportError,
      "timed out waiting for Board VM response on fake transport"
  end

  def close
    @closed = true
  end

  def closed?
    @closed
  end
end
