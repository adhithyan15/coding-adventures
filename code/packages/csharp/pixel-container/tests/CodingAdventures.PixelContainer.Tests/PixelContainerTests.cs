using System.Text;
using CodingAdventures.PixelContainer;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.PixelContainer.Tests;

public static class PixelContainerTests
{
    private static TException ExpectThrows<TException>(Action action)
        where TException : Exception
    {
        try
        {
            action();
        }
        catch (TException ex)
        {
            return ex;
        }
        catch (Exception ex)
        {
            throw new AssertionFailedException(
                $"expected exception {typeof(TException).Name}, got {ex.GetType().Name}",
                ex.GetType(),
                typeof(TException),
                L0FailureIds.WrongError);
        }

        throw new AssertionFailedException(
            $"expected exception {typeof(TException).Name}, none thrown",
            null,
            typeof(TException),
            L0FailureIds.NoError);
    }

    public static void Register(Suite suite)
    {
        suite.Add("PixelContainerTests/Version_IsSemver", _ =>
        {
            Expect(PixelContainers.VERSION).ToBe("0.1.0");
            return Verdict.Pass;
        });

        suite.Add("PixelContainerTests/Create_AllocatesWidthTimesHeightTimesFourBytes", _ =>
        {
            var pixels = PixelContainers.Create(4, 3);

            Expect(pixels.Width).ToBe(4);
            Expect(pixels.Height).ToBe(3);
            Expect(pixels.Data.Length).ToBe(48);
            return Verdict.Pass;
        });

        suite.Add("PixelContainerTests/Constructor_WithData_RequiresExactLength", _ =>
        {
            var error = ExpectThrows<ArgumentException>(() => new PixelContainer(2, 2, new byte[15]));

            Expect(error.Message).ToContain("width * height * 4");
            return Verdict.Pass;
        });

        suite.Add("PixelContainerTests/NewContainer_StartsTransparentBlack", _ =>
        {
            var pixels = PixelContainers.Create(2, 2);

            foreach (var value in pixels.Data)
            {
                Expect(value).ToBe((byte)0);
            }

            Expect(pixels.GetPixel(1, 1)).ToBe(new Rgba(0, 0, 0, 0));
            return Verdict.Pass;
        });

        suite.Add("PixelContainerTests/GetPixel_UsesRowMajorOffsets", _ =>
        {
            var pixels = PixelContainers.Create(3, 2);
            pixels.Data[20] = 11;
            pixels.Data[21] = 22;
            pixels.Data[22] = 33;
            pixels.Data[23] = 44;

            Expect(pixels.GetPixel(2, 1)).ToBe(new Rgba(11, 22, 33, 44));
            return Verdict.Pass;
        });

        suite.Add("PixelContainerTests/GetPixel_ReturnsTransparentBlackWhenOutOfBounds", _ =>
        {
            var pixels = PixelContainers.Create(3, 3);

            Expect(pixels.GetPixel(-1, 0)).ToBe(default(Rgba));
            Expect(pixels.GetPixel(3, 0)).ToBe(default(Rgba));
            Expect(pixels.GetPixel(0, 3)).ToBe(default(Rgba));
            return Verdict.Pass;
        });

        suite.Add("PixelContainerTests/SetPixel_WritesRGBAValues", _ =>
        {
            var pixels = PixelContainers.Create(2, 2);
            pixels.SetPixel(1, 0, 200, 100, 50, 255);

            Expect(pixels.GetPixel(1, 0)).ToBe(new Rgba(200, 100, 50, 255));
            return Verdict.Pass;
        });

        suite.Add("PixelContainerTests/SetPixel_IsNoOpWhenOutOfBounds", _ =>
        {
            var pixels = PixelContainers.Create(2, 2);
            pixels.SetPixel(50, 50, 1, 2, 3, 4);

            foreach (var value in pixels.Data)
            {
                Expect(value).ToBe((byte)0);
            }

            return Verdict.Pass;
        });

        suite.Add("PixelContainerTests/Fill_OverwritesWholeBuffer", _ =>
        {
            var pixels = PixelContainers.Create(3, 2);
            pixels.SetPixel(0, 0, 1, 2, 3, 4);
            pixels.Fill(100, 150, 200, 255);

            for (var y = 0; y < pixels.Height; y++)
            {
                for (var x = 0; x < pixels.Width; x++)
                {
                    Expect(pixels.GetPixel(x, y)).ToBe(new Rgba(100, 150, 200, 255));
                }
            }

            return Verdict.Pass;
        });

        suite.Add("PixelContainerTests/ImageCodec_CanBeImplementedByPlainObject", _ =>
        {
            var codec = new StubCodec();
            var pixels = PixelContainers.Create(3, 2);
            var encoded = codec.Encode(pixels);
            var decoded = codec.Decode(encoded);

            Expect(codec.MimeType).ToBe("image/test");
            Expect(encoded).ToEqual(new byte[] { 3, 2 });
            Expect(decoded.Width).ToBe(3);
            Expect(decoded.Height).ToBe(2);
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

    private sealed class StubCodec : IImageCodec
    {
        public string MimeType => "image/test";

        public byte[] Encode(PixelContainer pixels) => [(byte)pixels.Width, (byte)pixels.Height];

        public PixelContainer Decode(byte[] bytes) => PixelContainers.Create(bytes[0], bytes[1]);
    }
}
