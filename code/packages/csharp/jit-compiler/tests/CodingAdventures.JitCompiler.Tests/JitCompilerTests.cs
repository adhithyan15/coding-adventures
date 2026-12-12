using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.JitCompiler.Tests;

public static class JitCompilerTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        suite.Add("VersionExists", _ => { VersionExists(); return Verdict.Pass; });
        suite.Add("ConfigValidatesHotThreshold", _ => { ConfigValidatesHotThreshold(); return Verdict.Pass; });
        suite.Add("PathBecomesHotExactlyAtThreshold", _ => { PathBecomesHotExactlyAtThreshold(); return Verdict.Pass; });
        suite.Add("ProfileReportsExecutionCountAndHotness", _ => { ProfileReportsExecutionCountAndHotness(); return Verdict.Pass; });
        suite.Add("ShellBlockInstallationUsesConfiguredTarget", _ => { ShellBlockInstallationUsesConfiguredTarget(); return Verdict.Pass; });
        suite.Add("DeoptimizeRemovesNativeBlock", _ => { DeoptimizeRemovesNativeBlock(); return Verdict.Pass; });
        suite.Add("InvalidArgumentsAreRejected", _ => { InvalidArgumentsAreRejected(); return Verdict.Pass; });
        return RunMain.Run(suite, args);
    }

    private static void VersionExists()
    {
        Expect(JitCompiler.Version).ToBe("0.1.0");
    }

    private static void ConfigValidatesHotThreshold()
    {
        var config = new JitCompilerConfig(TargetIsa.RiscV, 3);

        Expect(config.Target).ToBe(TargetIsa.RiscV);
        Expect(config.HotThreshold).ToBe(3UL);
        Expect(() => new JitCompilerConfig(TargetIsa.Arm, 0)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void PathBecomesHotExactlyAtThreshold()
    {
        var jit = new JitCompiler(new JitCompilerConfig(TargetIsa.RiscV, 3));

        Expect(jit.ObserveExecution(24)).ToBeFalse();
        Expect(jit.ObserveExecution(24)).ToBeFalse();
        Expect(jit.ObserveExecution(24)).ToBeTrue();
        Expect(jit.ObserveExecution(24)).ToBeFalse();
    }

    private static void ProfileReportsExecutionCountAndHotness()
    {
        var jit = new JitCompiler(new JitCompilerConfig(TargetIsa.Arm, 2));

        Expect(jit.Profile(8)).ToBeNull();
        jit.ObserveExecution(8);
        var profile = jit.Profile(8);
        Expect(profile).ToNotBeNull();
        Expect(profile!.ExecutionCount).ToBe(1UL);
        Expect(profile.IsHot).ToBeFalse();

        jit.ObserveExecution(8);
        var hotProfile = jit.Profile(8);
        Expect(hotProfile).ToNotBeNull();
        Expect(hotProfile!.ExecutionCount).ToBe(2UL);
        Expect(hotProfile.IsHot).ToBeTrue();
    }

    private static void ShellBlockInstallationUsesConfiguredTarget()
    {
        var jit = new JitCompiler(new JitCompilerConfig(TargetIsa.X86, 5));

        var block = jit.InstallShellBlock(32, ["locals stay integers"]);

        Expect(block.BytecodeOffset).ToBe(32);
        Expect(block.Target).ToBe(TargetIsa.X86);
        Expect(block.MachineCode).ToHaveLength(0);
        Expect(block.Assumptions).ToEqual(new[] { "locals stay integers" });
        Expect(jit.HasNativeBlock(32)).ToBeTrue();
        Expect(ReferenceEquals(block, jit.GetNativeBlock(32))).ToBeTrue();
    }

    private static void DeoptimizeRemovesNativeBlock()
    {
        var jit = new JitCompiler(new JitCompilerConfig(TargetIsa.RiscV, 10));
        jit.InstallShellBlock(99, ["shape stays stable"]);

        var block = jit.Deoptimize(99);

        Expect(block).ToNotBeNull();
        Expect(block!.BytecodeOffset).ToBe(99);
        Expect(jit.HasNativeBlock(99)).ToBeFalse();
        Expect(jit.GetNativeBlock(99)).ToBeNull();
        Expect(jit.Deoptimize(99)).ToBeNull();
    }

    private static void InvalidArgumentsAreRejected()
    {
        Expect(() => new JitCompiler(null!)).ToThrow<ArgumentNullException>();
        var jit = new JitCompiler(new JitCompilerConfig(TargetIsa.Arm, 1));
        Expect(() => jit.ObserveExecution(-1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => jit.Profile(-1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => jit.HasNativeBlock(-1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => jit.GetNativeBlock(-1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => jit.Deoptimize(-1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => jit.InstallShellBlock(1, null!)).ToThrow<ArgumentNullException>();
    }
}
