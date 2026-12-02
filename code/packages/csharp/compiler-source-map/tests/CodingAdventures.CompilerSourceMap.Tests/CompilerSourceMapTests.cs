using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.CompilerSourceMap.Tests;

public static class CompilerSourceMapTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain handles stdout usability checks.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();
        suite.Add("compiler-source-map/source-position-formats-and-compares", _ => { SourcePositionFormatsAndCompares(); return Verdict.Pass; });
        suite.Add("compiler-source-map/source-to-ast-adds-and-looks-up-node-ids", _ => { SourceToAstAddsAndLooksUpNodeIds(); return Verdict.Pass; });
        suite.Add("compiler-source-map/ast-to-ir-supports-forward-and-reverse-lookup", _ => { AstToIrSupportsForwardAndReverseLookup(); return Verdict.Pass; });
        suite.Add("compiler-source-map/ir-to-ir-handles-mappings-deletion-and-reverse-lookup", _ => { IrToIrHandlesMappingsDeletionAndReverseLookup(); return Verdict.Pass; });
        suite.Add("compiler-source-map/ir-to-machine-code-finds-instruction-ranges", _ => { IrToMachineCodeFindsInstructionRanges(); return Verdict.Pass; });
        suite.Add("compiler-source-map/new-chain-starts-empty", _ => { NewChainStartsEmpty(); return Verdict.Pass; });
        suite.Add("compiler-source-map/forward-lookup-composes-all-segments", _ => { ForwardLookupComposesAllSegments(); return Verdict.Pass; });
        suite.Add("compiler-source-map/reverse-lookup-composes-segments-back-to-source", _ => { ReverseLookupComposesSegmentsBackToSource(); return Verdict.Pass; });
        suite.Add("compiler-source-map/incomplete-or-missing-mappings-return-null", _ => { IncompleteOrMissingMappingsReturnNull(); return Verdict.Pass; });
        suite.Add("compiler-source-map/optimizer-contraction-feeds-forward-lookup", _ => { OptimizerContractionFeedsForwardLookup(); return Verdict.Pass; });
        suite.Add("compiler-source-map/optimizer-deletion-drops-forward-results", _ => { OptimizerDeletionDropsForwardResults(); return Verdict.Pass; });
        suite.Add("compiler-source-map/reverse-lookup-fails-when-optimizer-trace-is-missing", _ => { ReverseLookupFailsWhenOptimizerTraceIsMissing(); return Verdict.Pass; });
        return suite;
    }

    private static SourceMapChain BuildTestChain()
    {
        var chain = SourceMapChain.New();
        chain.SourceToAst.Add(new SourcePosition("hello.bf", 1, 1, 1), 0);
        chain.SourceToAst.Add(new SourcePosition("hello.bf", 1, 2, 1), 1);
        chain.AstToIr.Add(0, [2, 3, 4, 5]);
        chain.AstToIr.Add(1, [6, 7]);

        var identity = new IrToIr("identity");
        for (var i = 0L; i < 8; i++)
        {
            identity.AddMapping(i, [i]);
        }

        chain.AddOptimizerPass(identity);

        var machineCode = new IrToMachineCode();
        machineCode.Add(0, 0x00, 8);
        machineCode.Add(1, 0x08, 4);
        machineCode.Add(2, 0x0C, 8);
        machineCode.Add(3, 0x14, 4);
        machineCode.Add(4, 0x18, 4);
        machineCode.Add(5, 0x1C, 8);
        machineCode.Add(6, 0x24, 8);
        machineCode.Add(7, 0x2C, 8);
        chain.IrToMachineCode = machineCode;
        return chain;
    }

    private static void SourcePositionFormatsAndCompares()
    {
        var position = new SourcePosition("hello.bf", 1, 3, 1);

        Expect(position.ToString()).ToBe("hello.bf:1:3 (len=1)");
        Expect(position).ToBe(new SourcePosition("hello.bf", 1, 3, 1));
        Expect(position).Not.ToBe(new SourcePosition("hello.bf", 1, 4, 1));
    }

    private static void SourceToAstAddsAndLooksUpNodeIds()
    {
        var segment = new SourceToAst();
        var position = new SourcePosition("a.bf", 1, 1, 1);

        segment.Add(position, 42);

        Expect(segment.LookupByNodeId(42)).ToBe(position);
        Expect(segment.LookupByNodeId(999)).ToBeNull();
    }

    private static void AstToIrSupportsForwardAndReverseLookup()
    {
        var segment = new AstToIr();

        segment.Add(5, [20, 21]);
        segment.Add(6, [22]);

        Expect(segment.LookupByAstNodeId(5)).ToEqual(new[] { 20L, 21L });
        Expect(segment.LookupByIrId(21)).ToBe(5);
        Expect(segment.LookupByIrId(22)).ToBe(6);
        Expect(segment.LookupByIrId(999)).ToBe(-1);
    }

    private static void IrToIrHandlesMappingsDeletionAndReverseLookup()
    {
        var segment = new IrToIr("contraction");

        segment.AddMapping(7, [100]);
        segment.AddMapping(8, [100]);
        segment.AddDeletion(9);

        Expect(segment.LookupByOriginalId(7)).ToEqual(new[] { 100L });
        Expect(segment.LookupByNewId(100)).ToBe(7L);
        Expect(segment.LookupByOriginalId(9)).ToBeNull();
        Expect(segment.Deleted).ToContain(9L);
        Expect(segment.PassName).ToBe("contraction");
    }

    private static void IrToMachineCodeFindsInstructionRanges()
    {
        var segment = new IrToMachineCode();

        segment.Add(5, 0x20, 4);
        segment.Add(6, 0x24, 8);

        Expect(segment.LookupByIrId(5)).ToBe((0x20L, 4L));
        Expect(segment.LookupByIrId(999)).ToBe((-1L, 0L));
        Expect(segment.LookupByMachineCodeOffset(0x23)).ToBe(5L);
        Expect(segment.LookupByMachineCodeOffset(0x24)).ToBe(6L);
        Expect(segment.LookupByMachineCodeOffset(0xFF)).ToBe(-1L);
    }

    private static void NewChainStartsEmpty()
    {
        var chain = SourceMapChain.New();

        Expect(chain.SourceToAst.Entries).ToHaveLength(0);
        Expect(chain.AstToIr.Entries).ToHaveLength(0);
        Expect(chain.IrToIr).ToHaveLength(0);
        Expect(chain.IrToMachineCode).ToBeNull();
    }

    private static void ForwardLookupComposesAllSegments()
    {
        var chain = BuildTestChain();

        var results = chain.SourceToMc(new SourcePosition("hello.bf", 1, 1, 1));

        Expect(results).ToNotBeNull();
        Expect(results!.Select(entry => entry.IrId).ToArray()).ToEqual(new[] { 2L, 3L, 4L, 5L });
        Expect(results![0].MachineCodeOffset).ToBe(0x0CL);
    }

    private static void ReverseLookupComposesSegmentsBackToSource()
    {
        var chain = BuildTestChain();

        var plus = chain.McToSource(0x14);
        var dot = chain.McToSource(0x2C);

        Expect(plus).ToBe(new SourcePosition("hello.bf", 1, 1, 1));
        Expect(dot).ToBe(new SourcePosition("hello.bf", 1, 2, 1));
    }

    private static void IncompleteOrMissingMappingsReturnNull()
    {
        var chain = SourceMapChain.New();
        chain.SourceToAst.Add(new SourcePosition("a.bf", 1, 1, 1), 0);
        chain.AstToIr.Add(0, [1, 2]);

        Expect(chain.SourceToMc(new SourcePosition("a.bf", 1, 1, 1))).ToBeNull();
        Expect(chain.McToSource(0)).ToBeNull();

        chain.IrToMachineCode = new IrToMachineCode();
        Expect(chain.SourceToMc(new SourcePosition("a.bf", 9, 1, 1))).ToBeNull();
    }

    private static void OptimizerContractionFeedsForwardLookup()
    {
        var chain = SourceMapChain.New();
        var position = new SourcePosition("t.bf", 1, 1, 1);
        chain.SourceToAst.Add(position, 0);
        chain.AstToIr.Add(0, [1, 2, 3]);

        var pass = new IrToIr("contraction");
        pass.AddMapping(1, [100]);
        pass.AddMapping(2, [100]);
        pass.AddMapping(3, [100]);
        chain.AddOptimizerPass(pass);

        var machineCode = new IrToMachineCode();
        machineCode.Add(100, 0, 4);
        chain.IrToMachineCode = machineCode;

        var results = chain.SourceToMc(position);

        Expect(results).ToNotBeNull();
        Expect(results!.Count).ToBe(3);
        foreach (var entry in results)
        {
            Expect(entry.IrId).ToBe(100L);
        }
    }

    private static void OptimizerDeletionDropsForwardResults()
    {
        var chain = SourceMapChain.New();
        var position = new SourcePosition("t.bf", 1, 1, 1);
        chain.SourceToAst.Add(position, 0);
        chain.AstToIr.Add(0, [1, 2]);

        var pass = new IrToIr("dead-store");
        pass.AddMapping(1, [1]);
        pass.AddDeletion(2);
        chain.AddOptimizerPass(pass);

        var machineCode = new IrToMachineCode();
        machineCode.Add(1, 0, 4);
        machineCode.Add(2, 4, 4);
        chain.IrToMachineCode = machineCode;

        var results = chain.SourceToMc(position);

        Expect(results).ToNotBeNull();
        Expect(results!).ToHaveLength(1);
        Expect(results![0].IrId).ToBe(1L);
    }

    private static void ReverseLookupFailsWhenOptimizerTraceIsMissing()
    {
        var chain = SourceMapChain.New();
        chain.SourceToAst.Add(new SourcePosition("t.bf", 1, 1, 1), 0);
        chain.AstToIr.Add(0, [1]);

        var pass = new IrToIr("renumber");
        pass.AddMapping(1, [100]);
        chain.AddOptimizerPass(pass);

        var machineCode = new IrToMachineCode();
        machineCode.Add(200, 0, 4);
        chain.IrToMachineCode = machineCode;

        Expect(chain.McToSource(0)).ToBeNull();
    }
}
