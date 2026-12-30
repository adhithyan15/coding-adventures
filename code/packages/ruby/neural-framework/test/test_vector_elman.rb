# frozen_string_literal: true

require_relative "test_helper"

class VectorElmanTest < Minitest::Test
  MODEL = CodingAdventures::NeuralFramework::VectorElman
  GOLDEN = ["4e56454c4d56454301000000020001000700000000000000" \
    "000000000000e03f0000000000000080000000000000f03f"].pack("H*").freeze

  def test_portable_fixture_and_transactional_resume
    model = MODEL.from_checkpoint_bytes(GOLDEN)
    assert_equal 2, model.sequence_length
    assert_equal 1, model.width
    assert_equal 7, model.step
    assert_equal GOLDEN, model.checkpoint_bytes
    assert_in_delta Math.tanh(0.75), model.predict([0.1, -0.5]).first, 1e-14
    other = MODEL.from_checkpoint_bytes(model.checkpoint_bytes)
    model.train_step([0.1, -0.5], [0.2], 0.01)
    other.train_step([0.1, -0.5], [0.2], 0.01)
    assert_equal 8, model.step
    assert_equal model.checkpoint_bytes, other.checkpoint_bytes

    model = MODEL.new(sequence_length: 1, width: 1, parameters: [0, 0, 0])
    before = model.checkpoint_bytes
    assert_raises(ArgumentError) { model.train_step([2], [2], Float::MAX) }
    assert_equal before, model.checkpoint_bytes
    assert_raises(ArgumentError) { model.train_step([2], [2], 0) }
    assert_equal before, model.checkpoint_bytes
    assert_equal 0.0, model.train_step([1], [0], 0.1).loss
    assert_equal 1, model.step
  end

  def test_analytic_parameter_gradient_against_independent_scalar_objective
    rng = Random.new(37)
    [1, 2, 3, 4].each do |width|
      8.times do
        sequence = Array.new(1 + rng.rand(7)) { rng.rand(-0.5..0.5) }
        target = Array.new(width) { rng.rand(-0.5..0.5) }
        params = Array.new(width * (width + 2)) { rng.rand(-0.4..0.4) }
        model = MODEL.new(sequence_length: sequence.length, width: width, parameters: params)
        result = model.gradients(sequence, target)
        assert_in_delta reference_loss(sequence, params, target), result.loss, 2e-15
        params.length.times do |j|
          left = params.dup
          right = params.dup
          left[j] -= 1e-5
          right[j] += 1e-5
          wanted = (reference_loss(sequence, right, target) - reference_loss(sequence, left, target)) / 2e-5
          assert_in_delta wanted, result.parameters[j], 1e-9
        end
        params.fill(Float::NAN)
        result.prediction.fill(Float::NAN)
        assert model.predict(sequence).all?(&:finite?)
      end
    end
  end

  def test_rejects_wrong_shapes_and_checkpoint_words
    model = MODEL.from_checkpoint_bytes(GOLDEN)
    [[], [1], [1, nil], [Float::NAN, 2], 3].each do |input|
      assert_raises(ArgumentError) { model.predict(input) }
    end
    assert_raises(ArgumentError) { model.gradients([0, 0], [0, 0]) }
    assert_raises(ArgumentError) { MODEL.new(sequence_length: 0, width: 1, parameters: [0, 0, 0]) }
    assert_raises(ArgumentError) { MODEL.new(sequence_length: 1, width: 17, parameters: [0, 0, 0]) }
    assert_raises(ArgumentError) { MODEL.new(sequence_length: 1, width: 1, parameters: [Float::INFINITY, 0, 0]) }
    malformed = ["", GOLDEN.byteslice(0, GOLDEN.length - 1), GOLDEN + "\x00", nil]
    [0, 8, 10, 12, 14].each do |offset|
      word = GOLDEN.dup
      word.setbyte(offset, 255)
      malformed << word
    end
    too_far = GOLDEN.dup
    too_far[16, 8] = [1 << 53].pack("Q<")
    malformed << too_far
    [*malformed, GOLDEN.byteslice(0, 40) + [Float::NAN].pack("E")].each do |data|
      assert_raises(ArgumentError) { MODEL.from_checkpoint_bytes(data) }
    end
    assert_equal GOLDEN, model.checkpoint_bytes
  end

  def test_serialized_updates_and_checked_candidate_commit
    concurrent = MODEL.from_checkpoint_bytes(GOLDEN)
    sequential = MODEL.from_checkpoint_bytes(GOLDEN)
    12.times { sequential.train_step([0.1, -0.5], [0.2], 0.01) }
    threads = Array.new(12) { Thread.new { concurrent.train_step([0.1, -0.5], [0.2], 0.01) } }
    threads.each(&:value)
    assert_equal sequential.checkpoint_bytes, concurrent.checkpoint_bytes

    model = MODEL.new(sequence_length: 1, width: 1, parameters: [0, 0, 0])
    before = model.checkpoint_bytes
    assert_raises(ArgumentError) { model.train_step([4], [1], Float::MAX / 8) }
    assert_equal before, model.checkpoint_bytes
    tagged = GOLDEN.dup.force_encoding(Encoding::UTF_16LE)
    assert_equal GOLDEN, MODEL.from_checkpoint_bytes(tagged).checkpoint_bytes
  end

  def test_overflow_and_portable_cursor_preserve_snapshot
    model = MODEL.new(sequence_length: 1, width: 1, parameters: [Float::MAX, 0, 0])
    before = model.checkpoint_bytes
    assert_raises(ArgumentError) { model.predict([2.0]) }
    assert_equal before, model.checkpoint_bytes
    capped = MODEL.new(sequence_length: 1, width: 1, parameters: [0, 0, 0], step: (1 << 53) - 1)
    assert_raises(ArgumentError) { capped.train_step([1], [1], 0.5) }
    assert_equal((1 << 53) - 1, capped.step)
    subnormal = [1].pack("Q<").unpack1("E")
    fixed = MODEL.new(sequence_length: 1, width: 1, parameters: [-0.0, subnormal, 0])
    replay = MODEL.from_checkpoint_bytes(fixed.checkpoint_bytes)
    assert_equal fixed.checkpoint_bytes, replay.checkpoint_bytes
  end

  private

  def reference_loss(sequence, params, target)
    width = target.length
    history = Array.new(width, 0.0)
    sequence.each do |value|
      history = target.each_index.map do |destination|
        columns = history.each_index.map { |source| history[source] * params[width + source * width + destination] }
        Math.tanh(columns.sum + value * params[destination] + params[width * (width + 1) + destination])
      end
    end
    history.zip(target).sum { |prediction, label| (prediction - label)**2 } / 2.0
  end
end
