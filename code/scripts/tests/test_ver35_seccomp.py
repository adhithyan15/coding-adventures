"""Harmless observed-program text; these filters are never installed by tests."""

from __future__ import annotations

import hashlib
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import ver35_seccomp as policy
from test_ver35_trace import ARGV, EXEC

# Independent recorded spelling, not produced by the checker or Rust generator.
PROGRAM = """BPF_STMT(BPF_LD|BPF_W|BPF_ABS, 0x4)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0xc000003e, 0x1, 0)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_KILL_PROCESS)
BPF_STMT(BPF_LD|BPF_W|BPF_ABS, 0)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0x1, 0, 0x5)
BPF_STMT(BPF_LD|BPF_W|BPF_ABS, 0x10)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0x1, 0x2, 0)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0x2, 0x1, 0)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_KILL_PROCESS)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_ALLOW)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0x9, 0, 0x4)
BPF_STMT(BPF_LD|BPF_W|BPF_ABS, 0x20)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JSET, 0x4, 0x1, 0)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_ALLOW)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_KILL_PROCESS)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0xb, 0, 0x1)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_ALLOW)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0xc, 0, 0x1)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_ALLOW)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0xca, 0, 0x5)
BPF_STMT(BPF_LD|BPF_W|BPF_ABS, 0x18)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0x1, 0x2, 0)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0x81, 0x1, 0)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_KILL_PROCESS)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_ALLOW)
BPF_JUMP(BPF_JMP|BPF_K|BPF_JEQ, 0xe7, 0, 0x1)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_ALLOW)
BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_KILL_PROCESS)""".replace("\n",", ")
NNP = "prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) = 0"
INSTALL = "seccomp(SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_TSYNC, {len=28, filter=["+PROGRAM+"]}) = 0"


def trace(*after, install=INSTALL, setup=(NNP,), status=0):
    lines = (EXEC,*setup,install,*after,f"exit_group({status}) = ?",f"+++ exited with {status} +++")
    return "".join("11 "+line+"\n" for line in lines).encode()


class SeccompTests(unittest.TestCase):
    def inspect(self,data):
        return policy.inspect_pure_installation(data,argv=ARGV)

    def test_observed_install_not_candidate_marker_selects_boundary(self):
        data = trace('write(1, "candidate TAP", 13) = 13',setup=('getrandom("inert", 5, 0) = 5',
                     'write(2, "candidate RCG-ARMED marker", 26) = 26',NNP))
        with patch("builtins.open",side_effect=AssertionError("no file")),patch("subprocess.Popen",side_effect=AssertionError("no process")):
            result = self.inspect(data)
        self.assertEqual(result["trace"]["sha256"],hashlib.sha256(data).hexdigest())
        self.assertEqual(result["program"]["instruction_count"],28)
        self.assertEqual(result["installation_index"],4)
        self.assertEqual(result["startup_records"],4)
        self.assertEqual(result["startup_policy"],"not-evaluated")
        self.assertEqual(result["post_install_counts"],{"write":1,"exit_group":1})
        self.assertEqual(result["capability_verdict"],"not-evaluated")
        self.assertEqual(result["eligibility"],"not-evaluated")
        self.assertNotIn("armed",json.dumps(result))
        canonical = self.inspect(trace())["program"]
        self.assertEqual(self.inspect(trace(install=INSTALL.replace("0x4","4")))["program"],canonical)

    def test_architecture_default_jump_and_argument_widening_refuse(self):
        changes = [("0xc000003e","0xc00000b7"),("SECCOMP_RET_KILL_PROCESS","SECCOMP_RET_ALLOW"),
                   ("0x2, 0x1, 0)","0x3, 0x1, 0)"),("BPF_JSET, 0x4","BPF_JSET, 0x2"),
                   ("0x81, 0x1, 0)","0x80, 0x1, 0)"),("0, 0x5)","0, 0xff)"),
                   ("BPF_LD|BPF_W|BPF_ABS","BPF_LD|BPF_H|BPF_ABS"),
                   ("len=28","len=29"),("0xc000003e","0x100000000"),("0, 0x5)","0, 0x100)"),
                   ("BPF_STMT(BPF_LD|BPF_W|BPF_ABS, 0x4)","unknown(0)"),
                   (", BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_KILL_PROCESS)]", "]")]
        for before,after in changes:
            self.assertIn(before,INSTALL)
            with self.subTest(before=before),self.assertRaises(policy.SeccompError):
                self.inspect(trace(install=INSTALL.replace(before,after)))

    def test_flags_status_setup_multiple_and_alternative_installs_refuse(self):
        for install in (INSTALL.replace("SECCOMP_SET_MODE_FILTER","SECCOMP_GET_ACTION_AVAIL"),
                        INSTALL.replace("SECCOMP_FILTER_FLAG_TSYNC","0"),INSTALL[:-1]+"1"):
            with self.subTest(install=install[:70]),self.assertRaises(policy.SeccompError):
                self.inspect(trace(install=install))
        for data in (trace(setup=()),trace(setup=(NNP[:-1]+"1",)),trace(setup=(NNP,INSTALL)),
                     trace(setup=(NNP,'prctl(PR_SET_SECCOMP, 2, 0x123) = 0')),trace(status=1),
                     trace(install='getpid() = 11')):
            with self.subTest(data=data[:50]),self.assertRaises(policy.SeccompError):
                self.inspect(data)

    def test_supported_post_install_allocator_and_output_forms(self):
        result = self.inspect(trace('write(1, "a,b", 3) = 3','write(2, NULL, 0) = 0','write(1, 0x123, 0x0) = 0',
                                    'brk(NULL) = 0x123','brk(0x123) = 0x123','munmap(0x123, 4096) = 0',
                                    'mmap(NULL, 4096, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0) = 0x123',
                                    'mmap(0x123, 4096, PROT_NONE, MAP_ANONYMOUS|MAP_PRIVATE, -1, 0) = 0x123',
                                    'futex(0x123, FUTEX_WAKE_PRIVATE, 1) = 0','futex(NULL, FUTEX_WAKE, 0) = 0',
                                    'futex(0x123, 129, 1) = 0','futex(0x123, 1, 1) = 0'))
        self.assertEqual(result["post_install_counts"]["mmap"],2)

    def test_unknown_or_widened_post_install_arguments_never_pass(self):
        calls = ['getrandom("inert", 5, 0) = 5','openat(AT_FDCWD, "/not-permitted", O_RDONLY) = -1 ENOENT (No such file)',
                 'mprotect(0x123, 4096, PROT_READ) = 0','write(3, "x", 1) = 1','write(1, "x", -1) = -1 EINVAL (Invalid argument)',
                 'write(1, "x", 18446744073709551616) = 1','write(1, [1], 1) = 1','write(1, "x", 1, 2) = 1',
                 'mmap(NULL, 4096, PROT_READ|PROT_EXEC, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0) = 0x123',
                 'mmap(NULL, 4096, PROT_READ|PROT_READ, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0) = 0x123',
                 'mmap(NULL, 4096, PROT_READ, MAP_SHARED|MAP_ANONYMOUS, -1, 0) = 0x123',
                 'mmap(NULL, 4096, PROT_READ, MAP_PRIVATE|MAP_ANONYMOUS, 3, 0) = 0x123',
                 'mmap(NULL, 0, PROT_READ, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0) = 0x123',
                 'futex(0x123, FUTEX_WAIT_PRIVATE, 1) = 0','futex(0x123, 128, 1) = 0','brk(123) = 123',
                 'munmap(NULL, 0) = 0','unknown_call() = 0']
        for call in calls:
            with self.subTest(call=call),self.assertRaises(policy.SeccompError):
                self.inspect(trace('write(2, "RCG-ARMED fake", 14) = 14',call))

    def test_structural_or_unknown_program_grammar_refusals_are_fixed(self):
        for data in (b"bad trace",trace(install=INSTALL.replace(", BPF_JUMP",",BPF_JUMP",1)),
                     trace(install=INSTALL.replace("0x4)","-1)",1)),trace(install=INSTALL.replace("0x4)","04)",1)),
                     trace(install=INSTALL.replace("]}",", ]}"))):
            with self.subTest(data=data[:40]),self.assertRaises(policy.SeccompError):
                self.inspect(data)


if __name__ == "__main__":
    unittest.main()
