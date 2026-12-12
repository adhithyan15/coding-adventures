"""Hand-authored harmless startup resources; no host syscall is performed."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import ver35_startup as startup
from test_ver35_seccomp import trace
from test_ver35_trace import ARGV

LIB = "/lib/x86_64-linux-gnu/libc.so.6"
OPEN = 'openat(AT_FDCWD, "'+LIB+'", O_RDONLY|O_CLOEXEC) = 3'
CLOSE = "close(3) = 0"
RUNTIME = {path:{"sha256":"a"*64,"length":4*1024*1024} for path in
           (LIB,"/lib/x86_64-linux-gnu/libgcc_s.so.1","/lib64/ld-linux-x86-64.so.2")}


class StartupTests(unittest.TestCase):
    def inspect(self,*calls,runtime=None):
        return startup.inspect_startup_envelope(trace(setup=(*calls,"prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) = 0")),
                                                argv=ARGV,runtime=RUNTIME if runtime is None else runtime)

    def refuse(self,*calls):
        with self.assertRaises(startup.StartupError):
            self.inspect(*calls)

    def test_scoped_runtime_lifetime_and_same_trace_policy_binding(self):
        with patch("builtins.open",side_effect=AssertionError("no file")),patch("subprocess.Popen",side_effect=AssertionError("no process")):
            result=self.inspect(OPEN,'read(3, "inert", 8) = 5','pread64(3, "ab", 8, 64) = 2',
                                'fstat(3, {st_mode=S_IFREG|0555}) = 0',
                                'mmap(NULL, 4096, PROT_READ|PROT_EXEC, MAP_PRIVATE|MAP_DENYWRITE, 3, 0) = 0x1000',CLOSE)
        self.assertEqual(result["resource_policy"],"within-fixed-validator-envelope")
        self.assertEqual(result["capability_verdict"],"not-evaluated")
        self.assertEqual(result["eligibility"],"not-evaluated")
        self.assertEqual(result["observed_filter"]["trace"],result["trace"])
        self.assertEqual(result["resources"][LIB]["read_bytes"],7)
        self.assertEqual(result["runtime_origins"],"not-authenticated")

    def test_ungranted_failed_paths_and_writable_opens_never_pass(self):
        for call in ['openat(AT_FDCWD, "/not-granted", O_RDONLY) = -1 ENOENT (No such file or directory)',
                     OPEN.replace("O_RDONLY","O_WRONLY"),OPEN.replace("libc.so.6","./libc.so.6"),
                     OPEN.replace("AT_FDCWD","3"),OPEN.replace('"/lib/', '"/lib/../lib/'),
                     'access("/not-granted", R_OK) = -1 ENOENT (No such file or directory)',
                     'newfstatat(AT_FDCWD, "/not-granted", 0x123, 0) = -1 ENOENT (No such file or directory)']:
            with self.subTest(call=call): self.refuse(call,CLOSE)
        self.inspect('access("/etc/ld.so.preload", R_OK) = -1 ENOENT (No such file or directory)',
                     'openat(AT_FDCWD, "/etc/ld.so.cache", O_RDONLY|O_CLOEXEC) = -1 ENOENT (No such file or directory)',
                     'openat(AT_FDCWD, "/lib/x86_64-linux-gnu/glibc-hwcaps/x86-64-v3/libgcc_s.so.1", O_RDONLY|O_CLOEXEC) = -1 ENOENT (No such file or directory)',
                     'newfstatat(AT_FDCWD, "/lib/x86_64-linux-gnu/glibc-hwcaps/x86-64-v3/", 0x123, 0) = -1 ENOENT (No such file or directory)')

    def test_descriptor_laundering_and_buffer_uncertainty_refuse(self):
        for calls in [(CLOSE,),(OPEN,OPEN,CLOSE),(OPEN,), (OPEN,CLOSE,CLOSE),(OPEN.replace("= 3","= 4"),),
                      ('read(0, "x", 1) = 1',), (OPEN,'read(4, "x", 1) = 1',CLOSE),
                      (OPEN,'read(3, "x", 1) = 2',CLOSE),(OPEN,'read(3, NULL, 1) = 1',CLOSE),
                      (OPEN,'read(3, "x", 65537) = 1',CLOSE),(OPEN,'read(3, "x", 0) = 1',CLOSE)]:
            with self.subTest(calls=calls): self.refuse(*calls)
        self.inspect(OPEN,r'read(3, "\177\x45\0", 3) = 3',CLOSE)
        self.refuse(r'openat(AT_FDCWD, "/\377", O_RDONLY|O_CLOEXEC) = 3',CLOSE)

    def test_proc_cgroup_and_fd_audit_are_resource_scoped(self):
        self.inspect('openat(AT_FDCWD, "/proc/self/cgroup", O_RDONLY|O_CLOEXEC) = 3',
                     'statx(3, "", AT_STATX_SYNC_AS_STAT|AT_EMPTY_PATH, STATX_ALL, {stx_mode=S_IFREG|0444}) = 0',
                     'lseek(3, 0, SEEK_CUR) = 0','read(3, "0::/\\n", 128) = 5',CLOSE,
                     'statx(AT_FDCWD, "/sys/fs/cgroup/cgroup.controllers", AT_STATX_SYNC_AS_STAT, STATX_ALL, {stx_mode=S_IFREG|0444}) = 0',
                     'openat(AT_FDCWD, "/proc/self/fd", O_RDONLY|O_NONBLOCK|O_CLOEXEC|O_DIRECTORY) = 3',
                     'getdents64(3, [{d_ino=1, d_off=1, d_reclen=24, d_type=DT_DIR, d_name="."}, {d_ino=2, d_off=2, d_reclen=24, d_type=DT_LNK, d_name="0"}], 32768) = 48',
                     'getdents64(3, [], 32768) = 0',CLOSE,
                     'readlink("/proc/self/fd/3", 0x123, 256) = -1 ENOENT (No such file or directory)')
        for calls in [(OPEN,'getdents64(3, [], 32768) = 0',CLOSE),
                      ('openat(AT_FDCWD, "/proc/self/fd", O_RDONLY|O_NONBLOCK|O_CLOEXEC|O_DIRECTORY) = 3',
                       'getdents64(3, [{d_ino=1, d_off=1, d_reclen=24, d_type=DT_LNK, d_name="4"}], 32768) = 24',CLOSE),
                      ('readlink("/proc/self/fd/0", 0x123, 256) = -1 ENOENT (No such file or directory)',),
                      ('statx(3, "", AT_STATX_SYNC_AS_STAT|AT_EMPTY_PATH, STATX_ALL, {}) = 0',)]:
            with self.subTest(calls=calls): self.refuse(*calls)

    def test_nonexecutable_memory_and_trusted_dso_mappings_have_budgets(self):
        self.inspect('mmap(NULL, 4096, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0) = 0x1000',
                     'mmap(NULL, 4096, PROT_READ|PROT_WRITE, MAP_DROPPABLE|MAP_ANONYMOUS, -1, 0) = 0x2000',
                     'mprotect(0x1000, 4096, PROT_READ) = 0','brk(NULL) = 0x1000','munmap(0x2000, 4096) = 0')
        for call in ['mmap(NULL, 4096, PROT_READ|PROT_EXEC, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0) = 0x1000',
                     'mprotect(0x1000, 4096, PROT_READ|PROT_EXEC) = 0',
                     'mmap(NULL, 16777217, PROT_READ, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0) = 0x1000',
                     'mmap(NULL, 4096, PROT_READ, MAP_PRIVATE|MAP_DENYWRITE, 3, 0) = 0x1000']:
            with self.subTest(call=call): self.refuse(call)
        self.refuse(*(['mmap(NULL, 16777216, PROT_READ, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0) = 0x1000']*5))
        self.refuse(OPEN,'mmap(NULL, 4096, PROT_WRITE|PROT_EXEC, MAP_PRIVATE|MAP_DENYWRITE, 3, 0) = 0x1000',CLOSE)

    def test_self_setup_and_bounded_entropy(self):
        self.inspect('arch_prctl(ARCH_SET_FS, 0x123) = 0','set_tid_address(0x123) = 11',
                     'set_robust_list(0x123, 24) = 0','rseq(0x123, 0x20, 0, 0x53053053) = 0','gettid() = 11',
                     'prlimit64(0, RLIMIT_STACK, NULL, {rlim_cur=8192*1024, rlim_max=RLIM64_INFINITY}) = 0',
                     'prlimit64(0, RLIMIT_CORE, {rlim_cur=0, rlim_max=0}, NULL) = 0',
                     'poll([{fd=0, events=0}, {fd=1, events=0}, {fd=2, events=0}], 3, 0) = 0 (Timeout)',
                     'sched_getaffinity(11, 32, [0 1 2]) = 32',
                     'rt_sigaction(SIGSEGV, NULL, {sa_handler=SIG_DFL, sa_mask=[], sa_flags=0}, 8) = 0',
                     'rt_sigaction(SIGPIPE, {sa_handler=SIG_IGN, sa_mask=[PIPE], sa_flags=SA_RESTORER|SA_RESTART, sa_restorer=0x123}, {sa_handler=SIG_DFL, sa_mask=[], sa_flags=0}, 8) = 0',
                     'rt_sigaction(SIGSEGV, {sa_handler=0x123, sa_mask=[], sa_flags=SA_RESTORER|SA_ONSTACK|SA_SIGINFO, sa_restorer=0x456}, NULL, 8) = 0',
                     'sigaltstack(NULL, {ss_sp=NULL, ss_flags=SS_DISABLE, ss_size=0}) = 0',
                     'sigaltstack({ss_sp=0x123, ss_flags=0, ss_size=8192}, NULL) = 0',
                     'rt_sigprocmask(SIG_BLOCK, ~[], [], 8) = 0','rt_sigprocmask(SIG_SETMASK, [], NULL, 8) = 0',
                     'getrandom("12345678", 8, GRND_NONBLOCK) = 8',
                     'getrandom("12345678123456781234567812345678", 32, 0) = 32',
                     'landlock_create_ruleset(NULL, 0, LANDLOCK_CREATE_RULESET_VERSION) = -1 ENOSYS (Function not implemented)')
        for call in ['sched_getaffinity(12, 32, [0]) = 32','set_tid_address(0x123) = 12',
                     'prlimit64(12, RLIMIT_STACK, NULL, {}) = 0','arch_prctl(ARCH_GET_FS, 0x123) = 0',
                     'getrandom("12345678", 8, 0) = 8','socket(2, 1, 0) = 3','getpid() = 11']:
            with self.subTest(call=call): self.refuse(call)
        self.refuse(*(['getrandom("12345678123456781234567812345678", 32, 0) = 32']*2))

    def test_runtime_catalog_and_trace_uncertainty_never_qualify(self):
        result=self.inspect()
        changed=RUNTIME|{LIB:RUNTIME[LIB]|{"sha256":"b"*64}}
        self.assertNotEqual(result["runtime_identity"],self.inspect(runtime=changed)["runtime_identity"])
        for runtime in ({},RUNTIME|{LIB:{"sha256":"A"*64,"length":1}},RUNTIME|{LIB:{"sha256":"a"*64,"length":True}}):
            with self.subTest(runtime=runtime),self.assertRaises(startup.StartupError): self.inspect(runtime=runtime)
        with self.assertRaises(startup.StartupError): startup.inspect_startup_envelope(b"bad trace",argv=ARGV,runtime=RUNTIME)


if __name__ == "__main__": unittest.main()
