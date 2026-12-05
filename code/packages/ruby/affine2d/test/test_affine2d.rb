# frozen_string_literal: true

require "coding_adventures_test_bootstrap"
require_relative "../lib/affine2d"

module CodingAdventures
  module Affine2DTests
    extend CodingAdventures::TestBootstrap::Matchers
    include Affine2D

    TestBootstrap = CodingAdventures::TestBootstrap
    Matchers = TestBootstrap::Matchers
    PRECISION = 9

    def self.build_suite
      suite = TestBootstrap::Harness::Suite.new

      suite.add("affine2d/identity_apply") do |_ctx|
        Matchers.verify do
          pt = Affine.identity.apply_to_point(Point2D::Point.new(3, 4))
          expect(pt.x).to_be_close_to(3, PRECISION)
          expect(pt.y).to_be_close_to(4, PRECISION)
        end
      end

      suite.add("affine2d/translate") do |_ctx|
        Matchers.verify do
          pt = Affine.translate(2, 3).apply_to_point(Point2D::Point.new(1, 1))
          expect(pt.x).to_be_close_to(3, PRECISION)
          expect(pt.y).to_be_close_to(4, PRECISION)
        end
      end

      suite.add("affine2d/rotate_90") do |_ctx|
        Matchers.verify do
          pt = Affine.rotate(Trig::PI / 2).apply_to_point(Point2D::Point.new(1, 0))
          expect(pt.x).to_be_close_to(0, PRECISION)
          expect(pt.y).to_be_close_to(1, PRECISION)
        end
      end

      suite.add("affine2d/scale") do |_ctx|
        Matchers.verify do
          pt = Affine.scale(2, 3).apply_to_point(Point2D::Point.new(1, 1))
          expect(pt.x).to_be_close_to(2, PRECISION)
          expect(pt.y).to_be_close_to(3, PRECISION)
        end
      end

      suite.add("affine2d/scale_uniform") do |_ctx|
        Matchers.verify do
          pt = Affine.scale_uniform(5).apply_to_point(Point2D::Point.new(2, 3))
          expect(pt.x).to_be_close_to(10, PRECISION)
          expect(pt.y).to_be_close_to(15, PRECISION)
        end
      end

      suite.add("affine2d/multiply_translate") do |_ctx|
        Matchers.verify do
          a = Affine.translate(1, 0).then(Affine.translate(0, 2))
          pt = a.apply_to_point(Point2D::Point.new(0, 0))
          expect(pt.x).to_be_close_to(1, PRECISION)
          expect(pt.y).to_be_close_to(2, PRECISION)
        end
      end

      suite.add("affine2d/determinant_identity") do |_ctx|
        Matchers.verify do
          expect(Affine.identity.determinant).to_be_close_to(1, PRECISION)
        end
      end

      suite.add("affine2d/determinant_scale") do |_ctx|
        Matchers.verify do
          expect(Affine.scale(2, 3).determinant).to_be_close_to(6, PRECISION)
        end
      end

      suite.add("affine2d/invert_identity") do |_ctx|
        Matchers.verify do
          inv = Affine.identity.invert
          expect(inv).not.to_be_nil
          expect(inv.is_identity?).to_be_truthy
        end
      end

      suite.add("affine2d/invert_translate") do |_ctx|
        Matchers.verify do
          a = Affine.translate(3, -5)
          inv = a.invert
          expect(inv).not.to_be_nil
          pt = inv.apply_to_point(a.apply_to_point(Point2D::Point.new(1, 2)))
          expect(pt.x).to_be_close_to(1, PRECISION)
          expect(pt.y).to_be_close_to(2, PRECISION)
        end
      end

      suite.add("affine2d/invert_singular") do |_ctx|
        Matchers.verify do
          singular = Affine.scale(0, 1)
          expect(singular.invert).to_be_nil
        end
      end

      suite.add("affine2d/is_identity") do |_ctx|
        Matchers.verify do
          expect(Affine.identity.is_identity?).to_be_truthy
          expect(Affine.translate(1, 0).is_identity?).to_be_falsy
        end
      end

      suite.add("affine2d/is_translation_only") do |_ctx|
        Matchers.verify do
          expect(Affine.translate(5, -3).is_translation_only?).to_be_truthy
          expect(Affine.rotate(0.1).is_translation_only?).to_be_falsy
        end
      end

      suite.add("affine2d/to_array") do |_ctx|
        Matchers.verify do
          arr = Affine.identity.to_array
          expect(arr).to_equal([1, 0, 0, 1, 0, 0])
        end
      end

      suite.add("affine2d/apply_to_vector_excludes_translation") do |_ctx|
        Matchers.verify do
          v = Affine.translate(100, 100).apply_to_vector(Point2D::Point.new(1, 0))
          expect(v.x).to_be_close_to(1, PRECISION)
          expect(v.y).to_be_close_to(0, PRECISION)
        end
      end

      suite.add("affine2d/rotate_around") do |_ctx|
        Matchers.verify do
          # Rotating (1,0) by 90° around (1,0) should give (1,0) itself (pivot stays fixed)
          a = Affine.rotate_around(Trig::PI / 2, 1, 0)
          pt = a.apply_to_point(Point2D::Point.new(1, 0))
          expect(pt.x).to_be_close_to(1, PRECISION)
          expect(pt.y).to_be_close_to(0, PRECISION)
        end
      end

      suite.add("affine2d/skew_x") do |_ctx|
        Matchers.verify do
          # skew_x(π/4) adds tan(π/4)=1 * y to x
          a = Affine.skew_x(Trig::PI / 4)
          pt = a.apply_to_point(Point2D::Point.new(0, 1))
          expect(pt.x).to_be_close_to(1, PRECISION)
          expect(pt.y).to_be_close_to(1, PRECISION)
        end
      end

      suite
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::Affine2DTests.build_suite, ARGV))
