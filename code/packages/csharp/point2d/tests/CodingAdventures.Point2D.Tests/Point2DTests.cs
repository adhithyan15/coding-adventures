using System.Text;
using CodingAdventures.Point2D;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Point2D.Tests;

public static class Point2DTests
{
    public static void Register(Suite suite)
    {
        suite.Add("Point2DTests/PointArithmeticAndVectorOperationsWork", _ =>
        {
            var point = new Point(3, 4);
            var other = new Point(1, 2);

            Expect(point.Add(other)).ToBe(new Point(4, 6));
            Expect(point.Subtract(other)).ToBe(new Point(2, 2));
            Expect(point.Scale(2)).ToBe(new Point(6, 8));
            Expect(point.Negate()).ToBe(new Point(-3, -4));
            Expect(point.Dot(other)).ToBe(11);
            Expect(point.Cross(other)).ToBe(2);
            Expect(point.Magnitude()).ToBeCloseTo(5, 9);
            Expect(point.MagnitudeSquared()).ToBeCloseTo(25, 9);
            return Verdict.Pass;
        });

        suite.Add("Point2DTests/PointDerivedOperationsWork", _ =>
        {
            var point = new Point(3, 4);

            Expect(Point.Origin()).ToBe(new Point(0, 0));
            Expect(point.Normalize()).ToBe(new Point(0.6, 0.8));
            Expect(Point.Origin().Normalize()).ToBe(Point.Origin());
            Expect(point.Distance(Point.Origin())).ToBeCloseTo(5, 9);
            Expect(point.DistanceSquared(Point.Origin())).ToBeCloseTo(25, 9);
            Expect(Point.Origin().Lerp(new Point(10, 10), 0.5)).ToBe(new Point(5, 5));
            Expect(point.Perpendicular()).ToBe(new Point(-4, 3));
            Expect(point.Angle()).ToBeCloseTo(Math.Atan2(4, 3), 9);
            return Verdict.Pass;
        });

        suite.Add("Point2DTests/RectAccessorsAndContainmentWork", _ =>
        {
            var rect = new Rect(10, 20, 30, 40);

            Expect(Rect.Zero()).ToBe(new Rect(0, 0, 0, 0));
            Expect(Rect.FromPoints(new Point(10, 20), new Point(40, 60))).ToBe(new Rect(10, 20, 30, 40));
            Expect(rect.MinPoint()).ToBe(new Point(10, 20));
            Expect(rect.MaxPoint()).ToBe(new Point(40, 60));
            Expect(rect.Center()).ToBe(new Point(25, 40));
            Expect(rect.IsEmpty()).ToBeFalse();
            Expect(new Rect(0, 0, 0, 5).IsEmpty()).ToBeTrue();
            Expect(rect.ContainsPoint(new Point(10, 20))).ToBeTrue();
            Expect(rect.ContainsPoint(new Point(40, 60))).ToBeFalse();
            return Verdict.Pass;
        });

        suite.Add("Point2DTests/RectUnionIntersectionAndExpansionWork", _ =>
        {
            var left = new Rect(0, 0, 10, 10);
            var right = new Rect(5, 5, 10, 10);

            Expect(left.Union(right)).ToBe(new Rect(0, 0, 15, 15));
            Expect(Rect.Zero().Union(right)).ToBe(right);
            Expect(left.Union(Rect.Zero())).ToBe(left);
            Expect(left.Intersection(right)).ToBe(new Rect(5, 5, 5, 5));
            Expect(left.Intersection(new Rect(20, 20, 2, 2))).ToBeNull();
            Expect(left.ExpandBy(2)).ToBe(new Rect(-2, -2, 14, 14));
            return Verdict.Pass;
        });
    }

    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain checks stdout usability cleanly below.
        }

        var suite = new Suite();
        Register(suite);
        return RunMain.Run(suite, args);
    }
}
