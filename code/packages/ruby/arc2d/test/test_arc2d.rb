# frozen_string_literal: true

require "coding_adventures_test_bootstrap"
require_relative "../lib/arc2d"

module CodingAdventures
  module Arc2DTests
    extend CodingAdventures::TestBootstrap::Matchers

    TestBootstrap = CodingAdventures::TestBootstrap
    Matchers = TestBootstrap::Matchers
    PRECISION = 6

    def self.unit_arc
      Arc2D::CenterArc.new(
        Point2D::Point.new(0, 0),
        1, 1,
        0, Trig::PI / 2,
        0
      )
    end

    def self.build_suite
      suite = TestBootstrap::Harness::Suite.new

      suite.add("center_arc/eval_at_zero") do |_ctx|
        Matchers.verify do
          p = unit_arc.eval(0)
          expect(p.x).to_be_close_to(1, PRECISION)
          expect(p.y).to_be_close_to(0, PRECISION)
        end
      end

      suite.add("center_arc/eval_at_one") do |_ctx|
        Matchers.verify do
          p = unit_arc.eval(1)
          expect(p.x).to_be_close_to(0, PRECISION)
          expect(p.y).to_be_close_to(1, PRECISION)
        end
      end

      suite.add("center_arc/eval_midpoint") do |_ctx|
        Matchers.verify do
          p = unit_arc.eval(0.5)
          expected = 1.0 / Math.sqrt(2)
          expect(p.x).to_be_close_to(expected, PRECISION)
          expect(p.y).to_be_close_to(expected, PRECISION)
        end
      end

      suite.add("center_arc/bbox_full_circle") do |_ctx|
        Matchers.verify do
          full = Arc2D::CenterArc.new(
            Point2D::Point.new(0, 0), 1, 1, 0, Trig::TWO_PI, 0
          )
          bb = full.bbox
          expect(bb.x).to_be_less_than_or_equal(-0.99)
          expect(bb.x + bb.width).to_be_greater_than_or_equal(0.99)
        end
      end

      suite.add("center_arc/to_cubic_beziers_endpoints") do |_ctx|
        Matchers.verify do
          curves = unit_arc.to_cubic_beziers
          expect(curves.empty?).to_be_falsy
          expect(curves.first.p0.x).to_be_close_to(1, PRECISION)
          expect(curves.first.p0.y).to_be_close_to(0, PRECISION)
          expect(curves.last.p3.x).to_be_close_to(0, PRECISION)
          expect(curves.last.p3.y).to_be_close_to(1, PRECISION)
        end
      end

      suite.add("svg_arc/degenerate_same_point") do |_ctx|
        Matchers.verify do
          arc = Arc2D::SvgArc.new(
            Point2D::Point.new(1, 1), Point2D::Point.new(1, 1),
            1, 1, 0, false, false
          )
          expect(arc.to_center_arc).to_be_nil
        end
      end

      suite.add("svg_arc/degenerate_zero_radius") do |_ctx|
        Matchers.verify do
          arc = Arc2D::SvgArc.new(
            Point2D::Point.new(0, 0), Point2D::Point.new(1, 0),
            0, 1, 0, false, false
          )
          expect(arc.to_center_arc).to_be_nil
        end
      end

      suite.add("svg_arc/semicircle_center") do |_ctx|
        Matchers.verify do
          # From (1,0) to (-1,0) with r=1, sweep=true -> center at (0,0)
          arc = Arc2D::SvgArc.new(
            Point2D::Point.new(1, 0), Point2D::Point.new(-1, 0),
            1, 1, 0, false, true
          )
          ca = arc.to_center_arc
          expect(ca).not.to_be_nil
          expect(ca.center.x).to_be_close_to(0, PRECISION)
          expect(ca.center.y).to_be_close_to(0, PRECISION)
          expect(ca.rx).to_be_close_to(1, PRECISION)
        end
      end

      suite.add("svg_arc/semicircle_endpoints_reproduced") do |_ctx|
        Matchers.verify do
          arc = Arc2D::SvgArc.new(
            Point2D::Point.new(1, 0), Point2D::Point.new(-1, 0),
            1, 1, 0, false, true
          )
          ca = arc.to_center_arc
          expect(ca).not.to_be_nil
          p0 = ca.eval(0)
          p1 = ca.eval(1)
          expect(p0.x).to_be_close_to(1, PRECISION)
          expect(p0.y).to_be_close_to(0, PRECISION)
          expect(p1.x).to_be_close_to(-1, PRECISION)
          expect(p1.y).to_be_close_to(0, PRECISION)
        end
      end

      suite
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::Arc2DTests.build_suite, ARGV))
