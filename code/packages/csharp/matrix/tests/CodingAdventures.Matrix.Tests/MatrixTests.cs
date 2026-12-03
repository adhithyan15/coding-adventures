using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Matrix.Tests;

public static class MatrixTests
{
    public static void Register(Suite suite)
    {
        suite.Add("MatrixTests/FromScalar_CreatesOneByOneMatrix", _ =>
        {
            var matrix = Matrix.FromScalar(5.0);

            Expect(matrix.Rows).ToBe(1);
            Expect(matrix.Cols).ToBe(1);
            Expect(matrix[0, 0]).ToBe(5.0);
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/FromArray_CreatesRowVector", _ =>
        {
            var matrix = Matrix.FromArray([1.0, 2.0, 3.0]);

            Expect(matrix.Rows).ToBe(1);
            Expect(matrix.Cols).ToBe(3);
            Expect(matrix.Get(0, 1)).ToBe(2.0);
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/Constructor_DeepCopiesRectangularData", _ =>
        {
            var source = new[] { new[] { 1.0, 2.0 }, new[] { 3.0, 4.0 } };
            var matrix = new Matrix(source);
            source[0][0] = 99.0;

            Expect(matrix.Rows).ToBe(2);
            Expect(matrix.Cols).ToBe(2);
            Expect(matrix[0, 0]).ToBe(1.0);
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/Zeros_CreatesZeroFilledMatrix", _ =>
        {
            var matrix = Matrix.Zeros(3, 2);

            Expect(matrix.Rows).ToBe(3);
            Expect(matrix.Cols).ToBe(2);
            for (var row = 0; row < matrix.Rows; row++)
            {
                for (var col = 0; col < matrix.Cols; col++)
                {
                    Expect(matrix[row, col]).ToBe(0.0);
                }
            }

            return Verdict.Pass;
        });

        suite.Add("MatrixTests/InvalidConstruction_Throws", _ =>
        {
            Expect(() => new Matrix([])).ToThrow<ArgumentException>();
            Expect(() => new Matrix([[]])).ToThrow<ArgumentException>();
            Expect(() => new Matrix([new[] { 1.0, 2.0 }, [3.0]])).ToThrow<ArgumentException>();
            Expect(() => Matrix.FromArray([])).ToThrow<ArgumentException>();
            Expect(() => Matrix.Zeros(0, 2)).ToThrow<ArgumentException>();
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/Add_AddsMatricesElementWise", _ =>
        {
            var a = new Matrix([new[] { 1.0, 2.0 }, new[] { 3.0, 4.0 }]);
            var b = new Matrix([new[] { 5.0, 6.0 }, new[] { 7.0, 8.0 }]);

            Expect(a.Add(b)).ToBe(new Matrix([new[] { 6.0, 8.0 }, new[] { 10.0, 12.0 }]));
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/Subtract_SubtractsMatricesElementWise", _ =>
        {
            var a = new Matrix([new[] { 5.0, 6.0 }, new[] { 7.0, 8.0 }]);
            var b = new Matrix([new[] { 1.0, 2.0 }, new[] { 3.0, 4.0 }]);

            Expect(a.Subtract(b)).ToBe(new Matrix([new[] { 4.0, 4.0 }, new[] { 4.0, 4.0 }]));
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/ScalarOperations_MapEveryElement", _ =>
        {
            var matrix = new Matrix([new[] { 1.0, 2.0 }, new[] { 3.0, 4.0 }]);

            Expect(matrix.AddScalar(10.0)).ToBe(new Matrix([new[] { 11.0, 12.0 }, new[] { 13.0, 14.0 }]));
            Expect(matrix.SubtractScalar(5.0)).ToBe(new Matrix([new[] { -4.0, -3.0 }, new[] { -2.0, -1.0 }]));
            Expect(matrix.Scale(2.0)).ToBe(new Matrix([new[] { 2.0, 4.0 }, new[] { 6.0, 8.0 }]));
            Expect(matrix.Scale(0.0)).ToBe(Matrix.Zeros(2, 2));
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/DimensionMismatch_ThrowsForElementWiseOperations", _ =>
        {
            var row = new Matrix([new[] { 1.0, 2.0 }]);
            var column = new Matrix([new[] { 1.0 }, new[] { 2.0 }]);

            Expect(() => row.Add(column)).ToThrow<ArgumentException>();
            Expect(() => row.Subtract(column)).ToThrow<ArgumentException>();
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/Transpose_SwapsRowsAndColumns", _ =>
        {
            var matrix = new Matrix([new[] { 1.0, 2.0, 3.0 }, new[] { 4.0, 5.0, 6.0 }]);
            var transposed = matrix.Transpose();

            Expect(transposed.Rows).ToBe(3);
            Expect(transposed.Cols).ToBe(2);
            Expect(transposed).ToBe(new Matrix([new[] { 1.0, 4.0 }, new[] { 2.0, 5.0 }, new[] { 3.0, 6.0 }]));
            Expect(transposed.Transpose()).ToBe(matrix);
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/Dot_MultipliesMatrices", _ =>
        {
            var a = new Matrix([new[] { 1.0, 2.0 }, new[] { 3.0, 4.0 }]);
            var b = new Matrix([new[] { 5.0, 6.0 }, new[] { 7.0, 8.0 }]);

            Expect(a.Dot(b)).ToBe(new Matrix([new[] { 19.0, 22.0 }, new[] { 43.0, 50.0 }]));
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/Dot_HandlesNonSquareAndIdentityMatrices", _ =>
        {
            var row = new Matrix([new[] { 1.0, 2.0, 3.0 }]);
            var column = new Matrix([new[] { 4.0 }, new[] { 5.0 }, new[] { 6.0 }]);
            var identity = new Matrix([new[] { 1.0, 0.0 }, new[] { 0.0, 1.0 }]);
            var matrix = new Matrix([new[] { 1.0, 2.0 }, new[] { 3.0, 4.0 }]);

            Expect(row.Dot(column)).ToBe(Matrix.FromScalar(32.0));
            Expect(matrix.Dot(identity)).ToBe(matrix);
            Expect(identity.Dot(matrix)).ToBe(matrix);
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/Dot_RejectsDimensionMismatch", _ =>
        {
            var matrix = new Matrix([new[] { 1.0, 2.0 }]);
            Expect(() => matrix.Dot(matrix)).ToThrow<ArgumentException>();
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/EqualityHashCodeAndString_UseMatrixValues", _ =>
        {
            var a = new Matrix([new[] { 1.0, 2.0 }, new[] { 3.0, 4.0 }]);
            var b = new Matrix([new[] { 1.0, 2.0 }, new[] { 3.0, 4.0 }]);
            var c = new Matrix([new[] { 1.0, 3.0 }, new[] { 3.0, 4.0 }]);

            Expect(a).ToBe(b);
            Expect(a.Equals((object)b)).ToBeTrue();
            Expect(a.GetHashCode()).ToBe(b.GetHashCode());
            Expect(a).Not.ToBe(c);
            Expect(a).Not.ToBe(Matrix.FromArray([1.0, 2.0]));
            Expect(a.ToString()).ToBe("Matrix(2x2)");
            return Verdict.Pass;
        });

        suite.Add("MatrixTests/GetData_ReturnsDeepCopy", _ =>
        {
            var matrix = new Matrix([new[] { 1.0, 2.0 }]);
            var copy = matrix.GetData();
            copy[0][0] = 999.0;

            Expect(matrix[0, 0]).ToBe(1.0);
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
