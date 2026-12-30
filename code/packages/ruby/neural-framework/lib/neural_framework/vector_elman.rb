# frozen_string_literal: true

module CodingAdventures
  module NeuralFramework
    # Shared scalar input, row-major vector recurrence and final-state readout.
    class VectorElman
      MAGIC = "NVELMVEC"
      VERSION = 1
      HEADER_BYTES = 24
      MAX_WIDTH = 16
      MAX_SEQUENCE = 64
      MAX_CHECKPOINT_BYTES = HEADER_BYTES + 8 * MAX_WIDTH * (MAX_WIDTH + 2)
      Gradient = Struct.new(:loss, :prediction, :parameters)
      Snapshot = Struct.new(:parameters, :step)
      private_constant :Snapshot

      attr_reader :sequence_length, :width

      def initialize(sequence_length:, width:, parameters:, step: 0)
        @sequence_length = Internal.count(sequence_length, 1, MAX_SEQUENCE)
        @width = Internal.count(width, 1, MAX_WIDTH)
        @bias_offset = @width * (@width + 1)
        frozen = fixed_vector(parameters, @bias_offset + @width).freeze
        @snapshot = Snapshot.new(frozen, Internal.count(step)).freeze
        @updates = Mutex.new
      end

      def step
        @snapshot.step
      end

      def predict(sequence)
        forward(fixed_vector(sequence, @sequence_length), @snapshot.parameters).last
      end

      def gradients(sequence, target)
        observations = fixed_vector(sequence, @sequence_length)
        expected = fixed_vector(target, @width)
        weights = @snapshot.parameters
        states = forward(observations, weights)
        prediction = states.last
        adjoint = prediction.zip(expected).map { |actual, wanted| actual - wanted }
        loss = Internal.number(adjoint.reduce(0.0) { |sum, term| sum + term * term } / 2.0)
        parameters = Array.new(weights.length, 0.0)
        observations.each_index.reverse_each do |time|
          previous = states[time]
          current = states[time + 1]
          raw_adjoint = current.each_index.map do |destination|
            value = current[destination]
            adjoint[destination] * (1.0 - value * value)
          end
          raw_adjoint.each_with_index do |scaled, destination|
            parameters[destination] += observations[time] * scaled
            parameters[@bias_offset + destination] += scaled
            @width.times do |source|
              index = @width + source * @width + destination
              parameters[index] += previous[source] * scaled
            end
          end
          # The initial state is fixed, so it has no caller-visible adjoint.
          next if time.zero?
          adjoint = Array.new(@width) do |source|
            carry = 0.0
            raw_adjoint.each_with_index do |scaled, destination|
              carry += weights[@width + source * @width + destination] * scaled
            end
            Internal.number(carry)
          end
        end
        Gradient.new(loss, prediction, parameters.map { |value| Internal.number(value) })
      end

      def train_step(sequence, target, rate)
        rate = Internal.number(rate)
        raise ArgumentError, "rate must be positive" unless rate > 0
        @updates.synchronize do
          next_step = Internal.count(@snapshot.step + 1)
          trace = gradients(sequence, target)
          candidate = @snapshot.parameters.zip(trace.parameters).map do |weight, derivative|
            Internal.number(weight - rate * derivative)
          end
          # Admit the entire new model before replacing the current snapshot.
          proposed = VectorElman.new(sequence_length: @sequence_length, width: @width, parameters: candidate, step: next_step)
          proposed.gradients(sequence, target)
          @snapshot = Snapshot.new(candidate.freeze, next_step).freeze
          trace
        end
      end

      def checkpoint_bytes
        snapshot = @snapshot
        [MAGIC, VERSION, 0, 0, 0, @sequence_length, @width, snapshot.step].pack("a8C4v2Q<") + snapshot.parameters.pack("E*")
      end

      def self.from_checkpoint_bytes(bytes)
        unless bytes.instance_of?(String) && bytes.bytesize.between?(HEADER_BYTES, MAX_CHECKPOINT_BYTES)
          raise ArgumentError, "wrong checkpoint length"
        end
        magic, version, a, b, c, length, width, step = bytes.b.unpack("a8C4v2Q<")
        unless magic == MAGIC && version == VERSION && [a, b, c] == [0, 0, 0]
          raise ArgumentError, "wrong checkpoint header"
        end
        Internal.count(length, 1, MAX_SEQUENCE)
        Internal.count(width, 1, MAX_WIDTH)
        payload_bytes = 8 * width * (width + 2)
        raise ArgumentError, "wrong checkpoint length" unless bytes.bytesize == HEADER_BYTES + payload_bytes
        params = bytes.byteslice(HEADER_BYTES, payload_bytes).unpack("E*")
        new(sequence_length: length, width: width, parameters: params, step: step)
      end

      private

      def fixed_vector(value, length)
        raise ArgumentError, "wrong vector length" unless value.instance_of?(Array) && value.length == length
        Internal.vector(value)
      end

      def forward(observations, weights)
        states = [Array.new(@width, 0.0)]
        observations.each do |input|
          previous = states.last
          states << Array.new(@width) do |destination|
            raw = 0.0
            @width.times do |source|
              raw += previous[source] * weights[@width + source * @width + destination]
            end
            raw += input * weights[destination]
            raw += weights[@bias_offset + destination]
            Math.tanh(Internal.number(raw))
          end
        end
        states
      end
    end
  end
end
