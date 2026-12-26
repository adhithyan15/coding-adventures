# Chapter 6: Test Hosts And How Coverage Tools Work

The earlier chapters were about bytes at rest: a DLL, a PDB, IL inside a
method body. Coverage also has a **runtime** half. The instrumented code must
run in some process, count hits there, and get those counts out before the
process dies. That last step is where this repository's CI has been failing.

This chapter follows the processes. It starts with the `dotnet test` process
tree and what happens, millisecond by millisecond, when a test run ends. It
then takes coverlet apart and reproduces its exit-time race on a timeline.
Next come the alternatives: a profiler-based collector and the newer
Microsoft.Testing.Platform. The chapter ends with the design rules our own
tool must follow.

> **Analogy.** A test host is a hired hall for a party. The coverage counters
> are the guest book. Coverlet's plan is to carry the guest book out "when the
> lights go off". The venue manager (vstest) gives every party 100 ms after
> the last song, then demolishes the building, guest book and all. The fix is
> not a longer grace period. The fix is to hand over the guest book **before**
> you tell the manager you are done.

---

## 6.0 How To Follow Along

The lab is a copy of the repository's own .NET test setup:

```xml
<PackageReference Include="Microsoft.NET.Test.Sdk" Version="17.12.0" />
<PackageReference Include="xunit" Version="2.9.2" />
<PackageReference Include="xunit.runner.visualstudio" Version="2.8.2" />
<PackageReference Include="coverlet.collector" Version="6.0.2" />
<PackageReference Include="coverlet.msbuild" Version="6.0.2" />
```

These are exactly the versions in
`code/packages/fsharp/csharp-parser/tests/.../CodingAdventures.CSharpParser.Tests.fsproj`.
The library under test is the `Lab.Cs` assembly from chapter 4, with seven
xunit tests. The command is the one in that package's `BUILD` file:

```sh
dotnet test --disable-build-servers /p:CollectCoverage=true \
    /p:Threshold=80 /p:ThresholdType=line
```

All runs used .NET SDK 9.0.118 on a Linux x64 machine that other jobs were
also using. That is close to a busy CI runner. Evidence was gathered three
ways:

- `strace -f -tt` with `execve`, `kill`, `openat` and `exit_group`, to see
  processes, signals and file opens with microsecond timestamps;
- `--diag:<dir>/log.txt`, vstest's own timestamped logs from every process;
- many repeated runs, counting outcomes.

Primary sources, at the exact revision read:

| Source | Revision |
| --- | --- |
| microsoft/vstest | tag `v17.12.0` (`bc9161306b23`), matching `Microsoft.NET.Test.Sdk` 17.12.0 |
| coverlet-coverage/coverlet | tag `v6.0.2` (`04ba205b93e5`) |
| microsoft/testfx (Microsoft.Testing.Platform) | `main` at `749b86635067` |

Paths below are relative to `src/` in each repository unless shown in full.

---

## 6.1 The vstest Process Model

`dotnet test` looks like one command. It is at least four processes. Here
are the real `execve` calls from a `--collect:"XPlat Code Coverage"` run
(`$LAB` is the scratch directory, `$NUGET` is `~/.nuget/packages`):

```text
pid 676  dotnet test --disable-build-servers --no-build
           --collect:"XPlat Code Coverage"
pid 736  dotnet exec /opt/dotnet/sdk/9.0.118/vstest.console.dll
           --testAdapterPath:$NUGET/coverlet.collector/6.0.2/build/
             netstandard2.0/
           --framework:.NETCoreApp,Version=v9.0
           $LAB/.../Lab.Cs.Tests.dll --collect:XPlat Code Coverage
           --artifactsProcessingMode-collect --testSessionCorrelationId:676_...
pid 755  dotnet exec ... /opt/dotnet/sdk/9.0.118/datacollector.dll
           --port 34395 --parentprocessid 736
pid 809  dotnet exec --runtimeconfig .../Lab.Cs.Tests.runtimeconfig.json
           --depsfile .../Lab.Cs.Tests.deps.json  .../testhost.dll
           --port 37629 --endpoint 127.0.0.1:037629 --role client
           --parentprocessid 736 --datacollectionport 0
pid 908  dotnet exec .../vstest.console.dll
           --artifactsProcessingMode-postprocess
           --testSessionCorrelationId:676_...
```

```text
 dotnet test (676)  -- the CLI; runs MSBuild in-process
   |   MSBuild target "VSTest" ... launches:
   v
 vstest.console (736)  -- the orchestrator ("the runner")
   |-- TCP 127.0.0.1:34395 --> datacollector (755)   only if --collect is used
   |-- TCP 127.0.0.1:37629 <-- testhost (809)        loads YOUR test DLL,
   |                                                 the adapters, and your code
   `-- later: vstest.console (908) post-processing of attachments
```

| Process | Job | Loads your code? |
| --- | --- | --- |
| `dotnet test` | builds, then runs MSBuild's `VSTest` target; coverlet.msbuild's targets run here | no |
| `vstest.console` | discovers adapters, starts the other processes, collects results, decides when to kill | no |
| `datacollector` | hosts **out-of-process** data collectors (coverlet.collector's `CoverletCoverageCollector`) | no |
| `testhost` | runs the test framework (xunit) and the tests; hosts **in-process** data collectors | **yes** |

Every message between them is a JSON object over a local TCP socket. The
diag log shows the names, for example
`{"MessageType":"TestExecution.StartWithSources", ...}`,
`{"MessageType":"TestExecution.Completed", ...}` and
`{"MessageType":"TestSession.Terminate", ...}`.

Two details from the trace explain a lot of behaviour later:

- **The testhost watches its parent.** It was started with
  `--parentprocessid 736`. `DefaultEngineInvoker.SetParentProcessExitCallback`
  (`testhost.x86/DefaultEngineInvoker.cs` lines 206-237) registers a callback
  that calls `Exit(1)` if vstest.console dies. On Linux the trace shows how:
  a `kill(736, 0)` probe roughly every 100 ms for the whole run. (Signal 0
  checks that a process exists without sending anything.)
- **Data collectors can set the testhost's environment.** A collector that
  implements `ITestExecutionEnvironmentSpecifier` returns variables that "are
  set in the test execution process while bootstrapping"
  (`docs/extensions/datacollector.md` lines 141-155). That is how
  profiler-based coverage gets in (section 6.6).

---

## 6.2 What Happens At Shutdown, Exactly

When the last test finishes, the **testhost** does this
(`Microsoft.TestPlatform.CrossPlatEngine/Execution/BaseRunTests.cs` lines
230-238):

```csharp
finally
{
    // Trigger Session End on in-proc datacollectors
    SendSessionEnd();
    try
    {
        // Send the test run complete event.
        RaiseTestRunComplete(exception, _isCancellationRequested,
            isAborted, elapsedTime ?? TimeSpan.Zero);
```

The order matters: **in-process data collectors get `TestSessionEnd` before
the completion message leaves the testhost**. Remember it; it is the whole
reason the collector works.

Then **vstest.console**, having received `TestExecution.Completed`, closes
the session. `ProxyOperationManager.Close`
(`Microsoft.TestPlatform.CrossPlatEngine/Client/ProxyOperationManager.cs`,
lines 317-363):

```csharp
public virtual void Close()
{
    try
    {
        // Do not send message if the host did not launch.
        if (_testHostLaunched)
        {
            RequestSender.EndSession();

            // We want to give test host a chance to safely close.
            // The upper bound for wait should be 100ms.
            var timeout = int.TryParse(Environment.GetEnvironmentVariable(
                    "VSTEST_TESTHOST_SHUTDOWN_TIMEOUT"), out var time)
                ? time
                : 100;
            EqtTrace.Verbose("ProxyOperationManager.Close: waiting for "
                + "test host to exit for {0} ms", timeout);   // (wrapped)
            if (!_testHostExited.Wait(timeout))
            {
                EqtTrace.Warning("ProxyOperationManager: Timed out waiting "
                    + "for test host to exit. Will terminate process.");
            }
            RequestSender.Close();
        }
    }
    ...
    finally
    {
        ...
        TestHostManager.CleanTestHostAsync(CancellationToken.None).Wait();
```

and `CleanTestHostAsync` for .NET Core hosts
(`Microsoft.TestPlatform.TestHostProvider/Hosting/DotnetTestHostManager.cs`
lines 671-685) calls `_processHelper.TerminateProcess(_testHostProcess)`,
which is (`Microsoft.TestPlatform.PlatformAbstractions/common/System/ProcessHelper.cs`
lines 293-305):

```csharp
if (process is Process proc && !proc.HasExited)
{
    proc.Kill();
}
```

On Linux, `Process.Kill()` sends **SIGKILL**. The trace confirms it:

```text
26364 07:49:26.181926 kill(26370, SIGKILL) = 0
```

So, step by step:

```text
testhost                              vstest.console
--------                              --------------
tests finish
in-proc collectors: TestSessionEnd
send TestExecution.Completed  ----->  receive it
                                      send TestSession.Terminate
                                        ("EndSession")
receive Terminate, close channel <--  wait up to T ms for the host
main() returns                        |   to exit
runtime runs AppDomain.ProcessExit    |  T = VSTEST_TESTHOST_SHUTDOWN_TIMEOUT
handlers (coverlet flushes HERE)      |      (default 100)
process exits -------------------->   host-exited event: wait ends early
                                      ...or the wait times out...
                                      CleanTestHostAsync:
                                        if !HasExited, Kill() = SIGKILL
```

### What `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT` does

- It is read once per `Close()` by `int.TryParse`. Anything that does not
  parse as an integer gives the default, **100 ms**.
- It bounds only the wait **after** `EndSession`. It is not a test timeout.
- `0` means "do not wait at all": kill immediately unless the host already
  exited. That makes a slow `ProcessExit` handler lose every time, which
  makes it a perfect reproduction switch.
- A larger value only makes the race less likely. It cannot remove it,
  because the kill is unconditional once the wait expires.

Three facts about SIGKILL complete the picture:

1. It cannot be caught, blocked or handled. No .NET code runs after it: no
   `finally`, no `ProcessExit`, no `DomainUnload`, no finalizers.
2. It is sent **whenever** the host has not exited within the window, even on
   a fully green run. The kill is a routine part of shutdown, not an error
   path.
3. The "timed out" line is a `Warning` in the diag log, which is off by
   default. Without `--diag` nothing tells you the host was killed.

---

## 6.3 Microsoft.Testing.Platform: A Different Lifecycle

Microsoft.Testing.Platform (MTP, from the microsoft/testfx repository) is the
newer runner. The structural difference is that **the test project is the
program**. You build an `.exe`, and running it runs the tests. There is no
`vstest.console` and, by default, no separate testhost.

We built an MSTest 3.6.4 project with `<EnableMSTestRunner>true</EnableMSTestRunner>`
and `<OutputType>Exe</OutputType>`, and traced it:

```text
plain run:        execve ./bin/Debug/net9.0/Lab.Mtp.Tests      (1 process)
                  ...
                  Test run summary: Passed!  total: 2  succeeded: 2
```

One process. The tests, the framework and any **in-process** extensions share
it. When the tests end, `Main` returns, and nothing kills anything.

One side observation: our sandbox's proxy logged that this run tried to
reach `dc.services.visualstudio.com`, a telemetry endpoint, and refused it.
The tests were unaffected. A CI job that must not phone home should opt out
of telemetry explicitly and check its network log, not assume.

MTP has two extension families, and the split is the important part:

| Interface | Runs in | Hooks (from the source) |
| --- | --- | --- |
| `ITestSessionLifetimeHandler` (`src/MTP/Microsoft.Testing.Platform/TestHost/ITestSessionLifetimeHandler.cs`) | the test process | `OnTestSessionStartingAsync`, `OnTestSessionFinishingAsync` |
| `ITestHostProcessLifetimeHandler` (`src/MTP/Microsoft.Testing.Platform/TestHostControllers/ITestHostProcessLifetimeHandler.cs`) | a **controller** process | `BeforeTestHostProcessStartAsync`, `OnTestHostProcessStartedAsync`, `OnTestHostProcessExitedAsync` |

If any out-of-process extension is registered, MTP restarts itself as a
**test host controller** that launches the real test host as a child. We
added `Microsoft.Testing.Extensions.CodeCoverage` 17.12.6 and ran with
`--coverage`:

```text
pid 10973  ./Lab.Mtp.Tests --coverage --coverage-output-format cobertura ...
pid 11362  .../Lab.Mtp.Tests ... --internal-testhostcontroller-pid 10973
             (the child), environment includes:
             CORECLR_ENABLE_PROFILING=1
             CORECLR_PROFILER={324F817A-7420-4E6D-B3C1-143FBED6D855}
             CORECLR_PROFILER_PATH_64=.../runtimes/linux-x64/native/
                                      libInstrumentationEngine.so
             MicrosoftInstrumentationEngine_DisableCodeSignatureValidation=1
11362 exit_group(0)
10973 exit_group(0)
(no kill() calls anywhere in the trace)
```

The controller **waits for the child to exit on its own**. In
`Hosts/TestHostControllersTestHost.ProcessLifecycle.cs` the controller's
path ends with `await testHostProcess.WaitForExitAsync(applicationCancellationToken)`
(line 203). The only kill in that file is a "force exit" registration on
the Ctrl+C cancellation source (line 52,
`RegisterForceExitAction(testHostProcess.Kill)` on a
`CTRLPlusCCancellationTokenSource`), so a normal run is never cut short by a
timer. After the child exits, `OnTestHostProcessExitedAsync` gives the
out-of-process extension its chance to read what the child wrote.

| | vstest | MTP |
| --- | --- | --- |
| Processes for a plain run | 3 (`dotnet test`, vstest.console, testhost) + datacollector if collecting | 1 |
| Who decides the host is done | vstest.console, after `T` ms | the host itself (`Main` returns) |
| Normal end of the host | SIGKILL if not gone in `T` ms | natural exit; controller waits |
| Hook before results are final, in the host | in-proc collector `TestSessionEnd` | `ITestSessionLifetimeHandler.OnTestSessionFinishingAsync` |
| Hook after the host has exited | out-of-proc collector `SessionEnd` | `ITestHostProcessLifetimeHandler.OnTestHostProcessExitedAsync` |

A caution. MTP moves quickly. The repository revision we read
(`749b86635067`) carries a coverage message model in
`docs/RFCs/019-Code-Coverage-Messages.md`, marked "Under discussion", with
partial implementation notes. Treat MTP coverage APIs as unstable, and check
the version you actually reference. The repository's .NET tests use xunit
2.9.2 on vstest today, so vstest's behaviour is the one our tool must survive.

---

## 6.4 How Coverlet Works, End To End

Coverlet is a **static instrumenter**. It rewrites assemblies on disk before
the tests load them, using Mono.Cecil, and the rewritten code counts its own
hits. There are three drivers around one core (`coverlet.core`):

| Driver | Who instruments | When | Who reads the hits |
| --- | --- | --- | --- |
| `coverlet.msbuild` (`/p:CollectCoverage=true`) | an MSBuild task in `dotnet test` | after build, before `VSTest` | an MSBuild task after `VSTest` |
| `coverlet.collector` (`--collect:"XPlat Code Coverage"`) | the out-of-proc data collector | at `SessionStart`, before testhost starts | the same collector at `SessionEnd` |
| `coverlet.console` | the `coverlet` CLI | before running any command you give it | the CLI after the command exits |

### Driver 1: coverlet.msbuild

From `coverlet.msbuild.tasks/coverlet.msbuild.targets`:

```xml
<Target Name="InstrumentModulesAfterBuild"
        AfterTargets="BuildProject"
        DependsOnTargets="InstrumentModules"
        Condition="'$(VSTestNoBuild)' != 'true'
                   and '$(CollectCoverage)' == 'true'" />  <!-- (wrapped) -->
...
<Target Name="GenerateCoverageResultAfterTest" AfterTargets="VSTest"
        DependsOnTargets="GenerateCoverageResult"
        Condition="'$(CollectCoverage)' == 'true'" />
```

(lines 63-66 and 84-87; with `--no-build`, the sibling target
`InstrumentModulesNoBuild` at lines 58-61 runs `BeforeTargets="VSTest"`
instead). The `InstrumentationTask` rewrites the module **in
place** in the test project's output directory. First it copies the original
aside. The trace shows the backup being written, and much later read back for
the restore:

```text
07:49:16.783 openat("/tmp/Lab.Cs_b2d3b828-...dll", O_RDWR|O_CREAT)  backup
07:49:16.787 openat("/tmp/Lab.Cs_b2d3b828-...pdb", O_RDWR|O_CREAT)  backup
...                                  tests run against the instrumented copy
07:49:26.745 openat("/tmp/Lab.Cs_b2d3b828-...dll", O_RDONLY)   restore
07:49:26.757 openat("/tmp/Lab.Cs_b2d3b828-...pdb", O_RDONLY)   restore
```

(`coverlet.core/Helpers/InstrumentationHelper.cs` lines 237-300,
`BackupOriginalModule` and `RestoreOriginalModule`; the constructor also
registers the restore with a process-exit handler, line 32.) In-place rewriting has a cost: if the
MSBuild node dies between instrument and restore, the bin directory is left
holding an instrumented DLL.

### What instrumentation adds

`coverlet.core/Instrumentation/Instrumenter.cs` does four things to each
module:

**(a) It clones a tracker class into the module.** The template is
`ModuleTrackerTemplate` (`coverlet.core/Instrumentation/ModuleTrackerTemplate.cs`).
Its key members:

```csharp
internal static class ModuleTrackerTemplate
{
    public static string HitsFilePath;
    public static int[] HitsArray;
    public static bool SingleHit;
    public static bool FlushHitFile;

    public static void RegisterUnloadEvents()
    {
        AppDomain.CurrentDomain.ProcessExit += new EventHandler(UnloadModule);
        AppDomain.CurrentDomain.DomainUnload += new EventHandler(UnloadModule);
    }

    public static void RecordHit(int hitLocationIndex)
    {
        Interlocked.Increment(ref HitsArray[hitLocationIndex]);
    }
    ...
```

The copy is renamed to `Coverlet.Core.Instrumentation.Tracker.<Module>_<guid>`.

**(b) It writes the tracker's static constructor.** `Instrumenter.cs` lines
249-270 append, in IL:

```text
call   RegisterUnloadEvents        // hook ProcessExit + DomainUnload
ldc.i4 <number of hit candidates>
newarr int32
stsfld HitsArray
ldstr  "/tmp/Lab.Cs_<guid>"         // Path.GetTempPath() + module + "_" + id
stsfld HitsFilePath                 // (Instrumenter.cs lines 136-139)
ldc.i4.0 / ldc.i4.1  -> SingleHit
ldc.i4.1             -> FlushHitFile
```

**(c) It inserts a probe at every visible sequence point and every branch
target.** `InstrumentIL` (lines 558-639) walks the body.
`AddInstrumentationInstructions` (lines 706-736) inserts:

```text
ldc.i4 <hitIndex>
call   Tracker::RecordHit(int32)
```

before the instruction. It then retargets every branch, switch and
exception-handler boundary that pointed at the original instruction to the
`ldc.i4` (`ReplaceInstructionTarget`, `ReplaceExceptionHandlerBoundary`,
lines 738-776). Chapter 7 shows what happens if you skip that retargeting.

**(d) It writes the module and its PDB back** with
`module.Write(stream, new WriterParameters { WriteSymbols = true })` (line
325).

### The flush: `UnloadModule`

When `ProcessExit` fires, `UnloadModule` (`ModuleTrackerTemplate.cs` lines
82-164) runs:

```text
1. take a named Mutex  "<hits file name>_Mutex"
2. if FlushHitFile:
     hits = Interlocked.Exchange(ref HitsArray, new int[n])   // claim + reset
     try   new FileStream(HitsFilePath, FileMode.CreateNew)    // O_CREAT|O_EXCL
           write int32 n, then n x int32
     catch (file already exists):
           open it, add our counts to the counts on disk       // merge
3. release the mutex
```

The hits file format is as simple as it gets: a 4-byte little-endian count,
then that many 4-byte counters, all in probe-index order. The meaning of
index *i* lives in the instrumenter's in-memory result, which
`coverlet.msbuild` hands from the instrumentation task to the result task
through an MSBuild property (`InstrumenterState`).

### The read, and the silent zero

After the tests, `Coverage.CalculateCoverage`
(`coverlet.core/Coverage.cs` lines 369-377) does:

```csharp
if (!_fileSystem.Exists(result.HitsFilePath))
{
    // Hits file could be missed mainly for two reason
    // 1) Issue during module Unload()
    // 2) Instrumented module is never loaded or used so we don't have
    //    any hit to register and module tracker is never used
    _logger.LogVerbose($"Hits file:'{result.HitsFilePath}' not found "
        + $"for module: '{result.Module}'");          // (wrapped)
    continue;
}
```

A missing file is logged at **verbose** level and skipped. Every line of that
module then counts as unhit, and the threshold task reports 0%. "We have no
data" turns into "your tests covered nothing". The two are different
statements, and only the first one is true.

### Why the race exists

Put the two halves side by side:

```text
coverlet.msbuild writes hits in:   AppDomain.ProcessExit (testhost)
vstest kills testhost:             SIGKILL, T ms after EndSession
```

`ProcessExit` runs only on a **graceful** exit. Whether the testhost gets
there within `T` ms depends on the scheduler, on GC, on how many other
`ProcessExit` handlers and finalizers are queued, and on how loaded the
machine is. Coverlet's own documentation lists this as known issue 1
(`Documentation/KnownIssues.md` lines 38-49), quoting a comment on vstest
issue 1900:
*"if testhost doesn't shut down within 100ms ... vstest.console forcefully
kills the process"*. The stated solution is to use the collector.

### Why the collector avoids it

`coverlet.collector` installs two collectors:

- `CoverletCoverageCollector`, out of process
  (`coverlet.collector/DataCollection/CoverletCoverageCollector.cs`). At
  `SessionStart` (lines 123-143) it instruments the modules, before the
  testhost even starts. At `SessionEnd` (lines 157-183) it computes the
  report and sends it as an attachment.
- `CoverletInProcDataCollector`, **in the testhost**
  (`coverlet.collector/InProcDataCollection/CoverletInProcDataCollector.cs`,
  lines 55-82). At `TestSessionEnd` it finds each injected tracker type by
  reflection, **calls `UnloadModule` directly**, and then sets
  `FlushHitFile = false` so that the later `ProcessExit` does nothing.

Combine that with the order in `BaseRunTests` (section 6.2): `TestSessionEnd`
runs **before** the testhost sends `TestExecution.Completed`. vstest.console
cannot start the kill countdown until it has that message. So the hits file
is complete before the countdown can even begin. This is a
**happens-before** edge, not a timing margin:

```text
hits file written --> TestExecution.Completed --> EndSession --> kill
   (testhost,           (testhost, same           (console)      (console)
    in-proc collector)   thread, afterwards)
```

The flush code is the same `UnloadModule` in both drivers. The only
difference is **who calls it, and when**.

---

## 6.5 The Race On A Timeline

### Outcome counts

All runs below use the lab project, unchanged, with `--no-build`:

| Configuration | Runs | Line coverage reported | Host killed by vstest |
| --- | --- | --- | --- |
| coverlet.msbuild, default (100 ms) | 25 | 24 x 93.75%, **1 x 0%** | 4 of 25 (from diag logs) |
| coverlet.msbuild, `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT=0` | 5 | **5 x 0%** (exit code 1) | zero wait, so whenever the host is still alive (traced run: yes) |
| coverlet.collector, `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT=0` | 3 | 3 x 93.75% | same (traced run: yes) |

The second row matches the repository's triage, which saw 0% in 6 of 6 runs
with the same switch. The first row is the interesting one: **with default
settings, on a busy machine, one run in 25 failed the 80% gate at 0%**. That
is the CI symptom, reproduced without any special settings. In 21 of the 25
default runs the testhost exited on its own, between 24 ms and 107 ms after
`EndSession` (as logged by vstest's host-exited callback). In the other 4,
vstest gave up at 100 ms and killed it. In 3 of those 4, `ProcessExit` had
already written the hits file, so the kill did no harm. In 1 it had not, and
the gate read 0%.

The third row is the control: the collector survives even a zero grace
period, every time.

### Timeline A: default settings, a near miss (strace + diag)

Same clock for both sources. strace slows every process, so the absolute gaps
are larger than in a normal run. The **ordering** is what matters.

```text
07:49:26.073  vstest.console  TestRequestSender.EndSession: Sending end session.
07:49:26.073  vstest.console  ProxyOperationManager.Close: waiting for test host
                              to exit for 100 ms
07:49:26.081  testhost        Session End message received from server.
                              Closing the connection.
              testhost        Main returns; runtime raises ProcessExit;
                              coverlet's UnloadModule runs
07:49:26.162  testhost        openat("/tmp/Lab.Cs_b2d3b828-...",
                                     O_RDWR|O_CREAT|O_EXCL)
                              <- the hits file. 89 ms after EndSession.
07:49:26.176  vstest.console  Timed out waiting for test host to exit.
                              Will terminate process.
07:49:26.182  vstest.console  kill(26370, SIGKILL)
                              <- 19.6 ms after the hits file was opened.
07:49:26.381  vstest.console  exit_group(0)
07:49:26.724  dotnet test     openat("/tmp/Lab.Cs_b2d3b828-...", O_RDONLY)
                              <- coverlet's result task reads the hits
07:49:26.745  dotnet test     restore Lab.Cs.dll / .pdb from the /tmp backup
              result: | Lab.Cs | 93.75% | 60% | 100% |
```

This "successful" run was still a kill. It won by 20 ms.

### Timeline B: `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT=0`, data lost

```text
07:47:36.173  vstest.console  Sending end session.
07:47:36.175  vstest.console  waiting for test host to exit for 0 ms
07:47:36.200  vstest.console  Timed out waiting for test host to exit.
                              Will terminate process.
07:47:36.219  testhost        received message: (TestSession.Terminate)
07:47:36.220  testhost        Session End message received from server.
07:47:36.239  vstest.console  kill(22305, SIGKILL)
              (no openat of /tmp/Lab.Cs_707068c7-... by anyone, ever)
07:47:37.087  vstest.console  Executor.Execute: Exiting with exit code of 0
07:47:37.303  dotnet test     restore Lab.Cs.dll / .pdb from the /tmp backup
07:47:38.170  dotnet test     exit_group(1)
              result: | Lab.Cs | 0% | 0% | 0% |
              coverlet.msbuild.targets(72,5): error : The minimum line coverage
              is below the specified 80
```

vstest.console exits 0: every test passed. The build fails with a coverage
error, and the only hint of the cause is a verbose-level line that the
default log does not show.

### Timeline C: the collector, with a zero grace period (diag)

```text
07:53:06.831  datacollector   [coverlet] SessionStart received
                              (instruments now)
07:53:07.982  testhost        [coverlet] Initialize CoverletInProcDataCollector
              testhost        ... 7 tests run ...
07:53:08.592  testhost        RaiseSessionEnd: invoking in-proc callbacks
07:53:09.016  testhost        [coverlet] Calling
                              ModuleTrackerTemplate.UnloadModule
07:53:09.032  testhost        [coverlet] Called
                              ModuleTrackerTemplate.UnloadModule
                              <- hits file is complete
07:53:09.315  testhost        sending TestExecution.Completed
07:53:09.316  vstest.console  Sending end session.  Timed out (0 ms).
                              Will terminate process.        <- kill, harmless
07:53:09.323  datacollector   received DataCollection.AfterTestRunEnd
07:53:09.326  datacollector   [coverlet] SessionEnd received
                              (reads hits, reports)
              result: package name="Lab.Cs" line-rate="0.9375"
```

The hits file is finished about 280 ms before the kill can happen, and the
gap does not depend on luck, because of the causal chain in section 6.4.

---

## 6.6 Other Ways To Collect Coverage

### Profiler-based: Microsoft.CodeCoverage and dotnet-coverage

The CLR has a **profiling API**: a native library, loaded by the runtime at
startup, that receives callbacks such as "about to JIT this method" and may
replace the method's IL before it is compiled. It is enabled by environment
variables, which we captured in section 6.3:

```text
CORECLR_ENABLE_PROFILING=1
CORECLR_PROFILER={324F817A-7420-4E6D-B3C1-143FBED6D855}
CORECLR_PROFILER_PATH_64=.../libInstrumentationEngine.so
```

`Microsoft.CodeCoverage` (the package behind `--collect "Code Coverage"`,
`dotnet-coverage`, and MTP's `--coverage`) ships these native pieces for
Linux in the 17.12.0 package: `ubuntu/x64/libInstrumentationEngine.so` and
`ubuntu/x64/libCoverageInstrumentationMethod.so`. The same package also
contains `Mono.Cecil.dll` and `Microsoft.CodeCoverage.Instrumentation.dll`, so
it can instrument statically too. Its implementation is not in any of the
repositories we read, so the descriptions here come from its package contents
and observed behaviour only.

With a profiler nothing on disk changes. IL is rewritten in memory as each
method is JIT-compiled. Results flow to the collector through the platform
(MTP's controller or vstest's data collector), not through an exit handler.

### AltCover

AltCover (`SteveGilham/altcover`, README at `c985950853bc`) describes itself
as *"weaving the same sort of extra IL into the assemblies of interest ahead
of execution"* rather than *"hooking the .net profiling API at run-time"*. Like
coverlet, it is a static instrumenter. It also supports .NET Framework and
Mono, and ships a separate recorder library that the instrumented code uses. We did
not study how its recorder hands data back, so we make no claim about its
behaviour at shutdown.

### Trade-offs

| | coverlet.msbuild | coverlet.collector | Profiler (MS CodeCoverage) | AltCover | **Our tool (planned)** |
| --- | --- | --- | --- | --- | --- |
| When IL changes | after build, in place | session start, in place | at JIT, in memory | before run | before run, **to a new directory** |
| Touches files in `bin/` | yes (backup + restore) | yes | no | configurable | no |
| How hits leave the process | `ProcessExit` handler | in-proc collector at `TestSessionEnd` | profiler/platform channel | recorder | **explicit flush by the harness** |
| Survives vstest's kill | no (race) | yes | yes | not studied | yes, by construction |
| Works without symbols | no (needs PDB) | no | yes, with less detail | no | no; refuses |
| Native code per OS | no | no | yes | no | no |
| Source read for this chapter | yes | yes | no | README only | n/a |
| R2R assemblies | fails (see ch. 7) | same | can force JIT | not studied | refuses |

---

## 6.7 Design Lessons For Our Own Tool

The race is not a bug in one line of code. It is a design choice: tying
data delivery to process death. Each lesson below removes one such
dependency.

### Lesson 1: the harness flushes, explicitly, before it returns

The instrumented code needs one ambient thing it cannot avoid: a static
array of counters, because a probe is two IL instructions with no place to
pass a parameter. Everything else is injected. In C#:

```csharp
// Lives in the instrumented assembly; generated, tiny, no I/O at all.
internal static class __CoverageProbes
{
    internal static readonly int[] Hits = new int[ProbeCount];
    internal static void Hit(int id) => Interlocked.Increment(ref Hits[id]);
}

// The narrow contract the harness depends on (CLAUDE.md rule 16).
public interface IHitSink
{
    // snapshot = module MVID, probe-plan hash, counters
    void Accept(CoverageSnapshot snapshot);
}
```

The test harness (in xunit terms: an assembly fixture or the runner wrapper;
in MTP terms: an `ITestSessionLifetimeHandler`) does, at **session end, before
reporting completion**:

```text
snapshot = read Hits for every instrumented module  (+ identity, below)
sink.Accept(snapshot)                                (sink was injected)
only then: report "tests complete"
```

Only the application boundary (the CLI or the MSBuild task) binds the sink
to a concrete file, and it grants write access to exactly that one path
(CLAUDE.md rules 17-18). The library never opens a file. This gives the same
happens-before edge as coverlet's collector, without depending on vstest's
in-proc collector plumbing. `ProcessExit` may still be used as a last-resort
fallback, but if it ever delivers the data, the result must say so, as a
warning.

### Lesson 2: "no coverage data" is a distinct failure

Our lab hit **three** unrelated causes that all printed "0%":

| Cause | Where seen | What it really means |
| --- | --- | --- |
| testhost killed before `ProcessExit` flush | Timeline B; the repository's CI | no data |
| module skipped: PDB documents not on disk | chapter 4, section 4.4 | not instrumented |
| first run on clean artifacts loads an uninstrumented copy | lesson `coverlet-project-reference-coverage-needs-a-prebuild-on-clean-artifacts.md` | not instrumented |

Our tool must report these as errors with their own exit codes and messages,
never as a percentage:

```text
exit 0   coverage computed, threshold met
exit 1   coverage computed, below threshold
           "line 72.4% < 80%"
exit 2   NO COVERAGE DATA
           "module Lab.Cs: instrumented, snapshot missing"
exit 3   NOT INSTRUMENTED
           "module Lab.Cs: refused: R2R image"
exit 4   IDENTITY MISMATCH
           "snapshot MVID != instrumented MVID"
```

### Lesson 3: a canary probe

Reserve probe 0 in every instrumented module as a **canary**. The harness
triggers it deliberately when it takes the snapshot, for example by calling a
generated `__CoverageProbes.Canary()` method. A snapshot with `Hits[0] == 0`
proves that the harness read some *other* copy of the module (the classic
"uninstrumented DLL was loaded" failure). That becomes exit 3 instead of a
silent 0%. A negative-control test must build such a mismatched setup and
check that the tool fails with exactly that code (CLAUDE.md rule 19:
test the checks).

### Lesson 4: bind every snapshot to the exact module it came from

Coverlet links hit index *i* to "line N of file F" through in-memory state
handed between MSBuild tasks. Ours must carry identity in the data:

```text
CoverageSnapshot {
  format: "ca-coverage-hits/1"
  module_mvid:       <MVID of the INSTRUMENTED module>
  probe_plan_sha256: <hash of the probe table written by the instrumenter>
  counts:            [ ... ]   // length = the plan's probe count
}
```

The reporter refuses a snapshot whose MVID or plan hash does not match the
plan file (exit 4). Chapter 7 explains why the instrumented module needs its
own MVID.

### Lesson 5: a deterministic report

Same inputs must give byte-identical output:

- sort documents by normalized path (ordinal), lines ascending, probes by id;
- no timestamps, host names, absolute temp paths or GUIDs that change per run
  (coverlet's hits file name has a fresh GUID each run, which is fine for a
  temp file but must not reach the report);
- store counts as integers and percentages as an exact fraction (`30/32`),
  with any rounded decimal derived from it by one documented rule;
- canonical JSON (UTF-8, sorted keys, `\n` line endings) and a final newline;
- record the inputs that matter: tool version, build configuration, the
  coverage rule from chapter 4, the source hash for every document.

Then "did coverage change?" is a byte diff, and a cached result can be keyed
by input hashes.

### Lesson 6: never instrument in place

Write instrumented modules to a separate directory and point the test run at
it. Coverlet's backup-and-restore exists only because it rewrites `bin/`. That
is one more step that can fail halfway, and one more file that two parallel
runs can race on (compare lesson `net-parallel-test-runs-need-isolated-artifacts.md`).

### Lesson 7: make the evidence visible by default

Every run should print, at normal verbosity, one line per module:
`instrumented N probes`, `snapshot received (canary ok)`, `M of N probes hit`.
The repository's triage needed `-v:d` to find out what had happened. Our tool
should never need that.

---

## 6.8 Exercises

**1.** A team sets `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT=5000` and the 0% failures
stop. Is the bug fixed?

> *Answer.* No. The kill after the wait is unconditional. A slow enough
> `ProcessExit` (a busy runner, a big GC, another library's exit handler)
> still loses. The race window got wider; the dependency on timing remains.
> The run also now waits up to 5 s for every hung host.

**2.** Why does `coverlet.collector` survive `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT=0`?

> *Answer.* Its in-process collector calls `UnloadModule` from
> `TestSessionEnd`, which `BaseRunTests` runs before sending
> `TestExecution.Completed`. vstest.console starts the shutdown wait only
> after it receives that message, so the hits file is written before the kill
> can be issued.

**3.** In Timeline A, vstest killed the testhost, yet coverage was 93.75%.
How?

> *Answer.* `ProcessExit` had already created and written the hits file 20 ms
> before the SIGKILL. The kill interrupted the rest of the shutdown, not the
> flush.

**4.** Can a `try/finally` in `Main` protect a flush from vstest's kill?

> *Answer.* No. SIGKILL ends the process without running any managed code:
> no `finally`, no `ProcessExit`, no finalizers.

**5.** Under MTP, the test host exits naturally and the controller waits. Name
two ways a `ProcessExit`-based flush could still lose data.

> *Answer.* (a) A cancellation (Ctrl+C, or a CI job timeout) can trigger
> the force-exit `Kill`. (b) A crash such as a stack overflow or
> `Environment.FailFast` ends the process without running `ProcessExit`.
> Explicit flushing at session end avoids both for normal runs and makes the
> abnormal ones visible as "no data".

**6.** Coverlet's hits file holds only counters. Where is the mapping from
counter index to source line, and what risk does that create?

> *Answer.* In the instrumenter's in-memory result, passed to the result task
> as `InstrumenterState`. Nothing in the hits file says which instrumentation
> produced it. A stale or foreign file of the right length would be accepted.
> Hence lesson 4.

**7.** Design a negative control for the canary.

> *Answer.* Instrument module A to directory X. Run the tests against the
> **original** A (not X), with the harness configured to snapshot. Expect
> exit 3 (canary missing / not instrumented), not exit 1 with "0%".

---

## 6.9 Checklist

- [ ] Know which process loads the code under test (testhost under vstest;
      the test exe, or its child under a controller, under MTP).
- [ ] Never deliver coverage data from `ProcessExit`, `DomainUnload` or a
      finalizer; flush explicitly at session end, before completion is
      reported.
- [ ] Inject the sink; only the application boundary touches the file
      system, scoped to one output path.
- [ ] Distinct exit codes: below threshold, no data, not instrumented,
      identity mismatch.
- [ ] Canary probe per module, with a negative-control test.
- [ ] Snapshots carry instrumented MVID + probe-plan hash; the reporter
      verifies both.
- [ ] Deterministic, canonical report; record configuration and the line
      rule.
- [ ] Instrument to a new directory; never rewrite `bin/` in place.
- [ ] Print per-module evidence at default verbosity.
- [ ] Reproduce the old failure (`VSTEST_TESTHOST_SHUTDOWN_TIMEOUT=0`) in a
      test and show the new tool still reports the correct numbers.
