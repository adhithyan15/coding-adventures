using CodingAdventures.TestBootstrap.L0;

namespace CodingAdventures.Lz77.Tests;

public static class Program
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        Lz77Tests.Register(suite);
        HostileHeadersTests.Register(suite);
        return RunMain.Run(suite, args);
    }
}
