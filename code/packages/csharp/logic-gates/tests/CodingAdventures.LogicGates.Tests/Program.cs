using CodingAdventures.TestBootstrap.L0;

namespace CodingAdventures.LogicGates.Tests;

internal static class TestHelpers
{
    public static TException ExpectThrows<TException>(Action action)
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
}

public static class Program
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        LogicGatesTests.Register(suite);
        HardeningTests.Register(suite);
        LogicGatesExhaustiveTests.Register(suite);
        LogicGatesNaryTests.Register(suite);
        return RunMain.Run(suite, args);
    }
}
