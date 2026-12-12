"""Finite observed validator startup resources; no library purity certification.

Runtime identities and independent trace origin are trusted caller premises.
The fixed policy cannot acquire new paths from that catalog. We account for
failed attempts too: a failed ungranted open is still an ungranted attempt.
Contract: VER35u-startup-resource-envelope.md.
"""

from __future__ import annotations

import hashlib
import json
import re
from collections import Counter

from ver35_seccomp import (
    SeccompError,
    _arguments,
    _pointer,
    _post_call,
    _unsigned,
    inspect_pure_installation,
)
from ver35_trace import TraceError, _quoted, frame_native_trace

PROFILE = "ver35-startup-resources-x86_64-v1"
LIBC = "/lib/x86_64-linux-gnu/libc.so.6"
LIBGCC = "/lib/x86_64-linux-gnu/libgcc_s.so.1"
LOADER = "/lib64/ld-linux-x86-64.so.2"
RUNTIME = frozenset((LIBC,LIBGCC,LOADER))
READABLE = frozenset((LIBC,LIBGCC,"/proc/self/maps","/proc/self/cgroup","/sys/fs/cgroup/cpu.max","/proc/self/fd"))
HWCAPS = frozenset(f"/lib/x86_64-linux-gnu/glibc-hwcaps/x86-64-v{level}/" for level in (2,3,4))
PROBES = frozenset(("/etc/ld.so.cache",*(path+"libgcc_s.so.1" for path in HWCAPS)))
ENOENT = "-1 ENOENT (No such file or directory)"
ESCAPES = {"a":7,"b":8,"f":12,"n":10,"r":13,"t":9,"v":11,'"':34,"\\":92}


class StartupError(Exception):
    """Fixed refusal without trace data or local paths."""


def _cstring(text):
    if not text.startswith('"') or _quoted(text,0) != len(text):
        raise StartupError("startup string is unsupported")
    result, index = bytearray(), 1
    while index < len(text)-1:
        char = text[index]
        index += 1
        if char != "\\":
            result.append(ord(char))
            continue
        char = text[index]
        index += 1
        if char in ESCAPES:
            result.append(ESCAPES[char])
        elif char == "x":
            result.append(int(text[index:index+2],16))
            index += 2
        else:
            end = index
            while end < min(index+2,len(text)-1) and text[end] in "01234567":
                end += 1
            result.append(int(char+text[index:end],8))
            index = end
    return bytes(result)


def _path(text):
    try:
        return _cstring(text).decode("ascii")
    except UnicodeError:
        raise StartupError("startup path bytes are unsupported") from None


def _number(text, *, positive=False):
    if not _unsigned(text,positive=positive):
        return None
    return int(text,16 if text.startswith("0x") else 10)


def _flags(text):
    parts = text.split("|")
    return frozenset(parts) if len(parts) == len(set(parts)) else frozenset(("unsupported-duplicate",))


def _object(text):
    return text.startswith("{") and text.endswith("}")


def _hex(text):
    return re.fullmatch(r"0x[0-9a-f]{1,16}",text) is not None


def _runtime_catalog(runtime):
    if type(runtime) is not dict or len(runtime)>64 or not RUNTIME <= set(runtime):
        raise StartupError("staged runtime catalog is incomplete or unsupported")
    selected = {}
    for path in sorted(RUNTIME):
        record = runtime[path]
        if (type(record) is not dict or set(record)!={"sha256","length"} or type(record["sha256"]) is not str
                or not re.fullmatch(r"[0-9a-f]{64}",record["sha256"]) or type(record["length"]) is not int
                or not 0<record["length"]<=16*1024*1024):
            raise StartupError("staged runtime identity is unsupported")
        selected[path] = dict(record)
    return selected


class _Resources:
    """One fd state, not a dictionary guessed from candidate directory text."""

    def __init__(self,runtime):
        self.runtime, self.fd, self.resources = runtime,None,{}
        self.mapped, self.entropy_calls, self.entropy_bytes = 0,0,0

    def resource(self,path):
        return self.resources.setdefault(path,{"attempts":0,"opens":0,"read_bytes":0,"mappings":0})

    def io(self,call,args):
        result = call.result
        if call.name == "openat" and len(args)==3:
            path, flags = _path(args[1]),_flags(args[2])
            if args[0]!="AT_FDCWD" or self.fd is not None:
                return False
            expected = {"O_RDONLY","O_CLOEXEC"}|({"O_NONBLOCK","O_DIRECTORY"} if path=="/proc/self/fd" else set())
            if flags != expected:
                return False
            if path in PROBES and result==ENOENT:
                self.resource(path)["attempts"] += 1
                return True
            if path not in READABLE or result!="3":
                return False
            self.fd = path
            item = self.resource(path)
            item["attempts"] += 1
            item["opens"] += 1
            return True
        if call.name == "access" and len(args)==2:
            return _path(args[0])=="/etc/ld.so.preload" and args[1]=="R_OK" and result==ENOENT
        if call.name == "newfstatat" and len(args)==4:
            return args[0]=="AT_FDCWD" and _path(args[1]) in HWCAPS and _pointer(args[2]) and args[3]=="0" and result==ENOENT
        if call.name == "readlink" and len(args)==3:
            size = _number(args[2],positive=True)
            return self.fd is None and _path(args[0])=="/proc/self/fd/3" and _pointer(args[1]) and size is not None and size<=4096 and result==ENOENT
        if call.name == "statx" and len(args)==5 and result=="0" and args[3]=="STATX_ALL" and _object(args[4]):
            return (args[0]=="AT_FDCWD" and _path(args[1])=="/sys/fs/cgroup/cgroup.controllers" and args[2]=="AT_STATX_SYNC_AS_STAT"
                    or self.fd is not None and args[0]=="3" and _path(args[1])=="" and args[2]=="AT_STATX_SYNC_AS_STAT|AT_EMPTY_PATH")
        if self.fd is None or not args or args[0]!="3":
            return False
        if call.name == "close" and len(args)==1 and result=="0":
            self.fd = None
            return True
        if call.name == "fstat" and len(args)==2:
            return _object(args[1]) and result=="0"
        if call.name == "lseek" and len(args)==3:
            return self.fd!="/proc/self/fd" and args[1:]==("0","SEEK_CUR") and result=="0"
        if call.name in {"read","pread64"} and len(args)==(3 if call.name=="read" else 4):
            count, returned = _number(args[2]),_number(result)
            if (self.fd=="/proc/self/fd" or count is None or count>65536 or returned is None or returned>count
                    or call.name=="pread64" and (self.fd not in RUNTIME or _number(args[3]) is None)):
                return False
            data = _cstring(args[1])
            if len(data)!=returned:
                return False
            self.resource(self.fd)["read_bytes"] += returned
            return True
        if call.name == "getdents64" and len(args)==3:
            return self.fd=="/proc/self/fd" and args[2]=="32768" and _directory(args[1],result)
        return False

    def memory(self,call,args):
        if call.name in {"brk","munmap"}:
            return _post_call(call) and (_hex(call.result) if call.name=="brk" else call.result=="0")
        if call.name=="mprotect" and len(args)==3:
            length = _number(args[1],positive=True)
            return _pointer(args[0]) and length is not None and length<=16*1024*1024 and args[2] in {"PROT_READ","PROT_NONE"} and call.result=="0"
        if call.name!="mmap" or len(args)!=6 or not _pointer(args[0]) or not _hex(call.result):
            return False
        length, offset = _number(args[1],positive=True),_number(args[5])
        protection, flags = _flags(args[2]),_flags(args[3])
        if (length is None or length>16*1024*1024 or self.mapped+length>64*1024*1024 or offset is None
                or not protection or not protection<={"PROT_NONE","PROT_READ","PROT_WRITE","PROT_EXEC"}
                or "PROT_NONE" in protection and len(protection)>1 or {"PROT_WRITE","PROT_EXEC"}<=protection):
            return False
        if args[4]=="-1":
            valid = (offset==0 and "PROT_EXEC" not in protection and (
                {"MAP_PRIVATE","MAP_ANONYMOUS"}<=flags<={"MAP_PRIVATE","MAP_ANONYMOUS","MAP_FIXED","MAP_STACK"}
                or flags=={"MAP_DROPPABLE","MAP_ANONYMOUS"} and length==4096 and protection=={"PROT_READ","PROT_WRITE"}))
        else:
            valid = (args[4]=="3" and self.fd in RUNTIME and offset<self.runtime[self.fd]["length"]
                     and {"MAP_PRIVATE","MAP_DENYWRITE"}<=flags<={"MAP_PRIVATE","MAP_DENYWRITE","MAP_FIXED"})
            if valid:
                self.resource(self.fd)["mappings"] += 1
        if valid:
            self.mapped += length
        return valid


def _directory(text,result):
    if not text.startswith("[") or not text.endswith("]"):
        return False
    body, position, names, length = text[1:-1],0,set(),0
    entry = re.compile(r'\{d_ino=([0-9]+), d_off=([0-9]+), d_reclen=([0-9]+), d_type=(DT_DIR|DT_LNK), d_name=("(?:[^"\\]|\\.)*")\}')
    while position<len(body) and len(names)<6:
        found = entry.match(body,position)
        if found is None:
            return False
        name = _path(found[5])
        if name not in {".","..","0","1","2","3"} or name in names or found[4]!=("DT_DIR" if name in {".",".."} else "DT_LNK"):
            return False
        size = _number(found[3],positive=True)
        if size is None or size>32768:
            return False
        names.add(name)
        length += size
        position = found.end()
        if position==len(body):
            break
        if body[position:position+2]!=", " or position+2==len(body):
            return False
        position += 2
    return position==len(body) and _number(result)==length


def _setup(call,args,pid,state):
    result = call.result
    if call.name=="arch_prctl":
        return len(args)==2 and args[0]=="ARCH_SET_FS" and _hex(args[1]) and result=="0"
    if call.name in {"set_tid_address","gettid"}:
        return result==str(pid) and (args==("",) if call.name=="gettid" else len(args)==1 and _hex(args[0]))
    if call.name=="set_robust_list":
        return len(args)==2 and _hex(args[0]) and args[1]=="24" and result=="0"
    if call.name=="rseq":
        return len(args)==4 and _hex(args[0]) and _number(args[1])==32 and args[2]=="0" and _number(args[3])==0x53053053 and result=="0"
    if call.name=="prlimit64" and len(args)==4 and args[0]=="0" and result=="0":
        return (args[1]=="RLIMIT_STACK" and args[2]=="NULL" and re.fullmatch(r"\{rlim_cur=[0-9]+(?:\*1024)?, rlim_max=(?:RLIM64_INFINITY|[0-9]+)\}",args[3]) is not None
                or args[1:]==("RLIMIT_CORE","{rlim_cur=0, rlim_max=0}","NULL"))
    if call.name=="poll":
        return args==("[{fd=0, events=0}, {fd=1, events=0}, {fd=2, events=0}]","3","0") and result=="0 (Timeout)"
    if call.name=="sched_getaffinity" and len(args)==3:
        count, returned = _number(args[1],positive=True),_number(result,positive=True)
        return (args[0] in {"0",str(pid)} and count is not None and count<=128 and returned is not None and returned<=count
                and re.fullmatch(r"\[(?:0|[1-9][0-9]{0,3})(?: (?:0|[1-9][0-9]{0,3}))*\]",args[2]) is not None
                and all(int(cpu)<4096 for cpu in args[2][1:-1].split()))
    if call.name=="getrandom" and len(args)==3:
        count = _number(args[1])
        if ((count,args[2]) not in {(8,"GRND_NONBLOCK"),(32,"0")} or result!=str(count)
                or len(_cstring(args[0]))!=count or state.entropy_calls>=2 or state.entropy_bytes+count>40):
            return False
        state.entropy_calls += 1
        state.entropy_bytes += count
        return True
    if call.name=="prctl":
        return args==("PR_SET_NO_NEW_PRIVS","1","0","0","0") and result=="0"
    if call.name=="landlock_create_ruleset":
        abi = _number(result,positive=True)
        return args==("NULL","0","LANDLOCK_CREATE_RULESET_VERSION") and (result=="-1 ENOSYS (Function not implemented)" or abi is not None and abi<=16)
    if call.name=="rt_sigprocmask":
        return result=="0" and args in {("SIG_BLOCK","~[]","[]","8"),("SIG_SETMASK","[]","NULL","8")}
    if call.name=="sigaltstack" and len(args)==2 and result=="0":
        return (args==("NULL","{ss_sp=NULL, ss_flags=SS_DISABLE, ss_size=0}")
                or args[1]=="NULL" and re.fullmatch(r"\{ss_sp=0x[0-9a-f]{1,16}, ss_flags=0, ss_size=8192\}",args[0]) is not None)
    if call.name=="rt_sigaction" and len(args)==4 and args[3]=="8" and result=="0":
        default = "{sa_handler=SIG_DFL, sa_mask=[], sa_flags=0}"
        if args[0]=="SIGPIPE":
            return args[2]==default and re.fullmatch(r"\{sa_handler=SIG_IGN, sa_mask=\[PIPE\], sa_flags=SA_RESTORER\|SA_RESTART, sa_restorer=0x[0-9a-f]{1,16}\}",args[1]) is not None
        if args[0] in {"SIGSEGV","SIGBUS"}:
            return (args[1]=="NULL" and args[2]==default or args[2]=="NULL" and re.fullmatch(
                r"\{sa_handler=0x[0-9a-f]{1,16}, sa_mask=\[\], sa_flags=SA_RESTORER\|SA_ONSTACK\|SA_SIGINFO, sa_restorer=0x[0-9a-f]{1,16}\}",args[1]) is not None)
    return False


def inspect_startup_envelope(data, *, argv, runtime):
    try:
        identities = _runtime_catalog(runtime)
        observed = inspect_pure_installation(data,argv=argv)
        framed = frame_native_trace(data,argv=argv)
        before = framed.calls[1:observed["installation_index"]]
        state = _Resources(identities)
        for call in before:
            args = _arguments(call.arguments)
            if not (state.io(call,args) or state.memory(call,args) or _setup(call,args,framed.pid,state)):
                raise StartupError("startup call or resource is outside the fixed envelope")
        if state.fd is not None:
            raise StartupError("startup descriptor remains open at filter installation")
    except (SeccompError,TraceError):
        raise StartupError("startup trace or observed filter is unsupported") from None
    encoded = json.dumps(identities,sort_keys=True,separators=(",",":"),allow_nan=False).encode()
    return {"schema":PROFILE,"eligibility":"not-evaluated","capability_verdict":"not-evaluated",
            "resource_policy":"within-fixed-validator-envelope","runtime_origins":"not-authenticated",
            "input_origin":"caller-trusted-independent-observer-precondition","trace":observed["trace"],
            "runtime_identity":{"sha256":hashlib.sha256(encoded).hexdigest(),"length":len(encoded)},
            "runtime":identities,"resources":state.resources,"mapping_bytes":state.mapped,"entropy_bytes":state.entropy_bytes,
            "startup_counts":dict(sorted(Counter(c.name for c in before).items())),"observed_filter":observed}
