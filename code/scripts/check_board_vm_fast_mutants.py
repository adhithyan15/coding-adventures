#!/usr/bin/env python3
"""BVM25 verification 2: the differential tests must catch each known way the
fast form could be wrong.

A test suite that has never failed proves little about what it would catch.
This script copies the runtime (with the two crates its tests need) into an
owned scratch directory, breaks one thing at a time by exact source text, and
requires the fast-form tests to *fail* each time. It never edits the checkout.

It fails closed:

* every anchor must occur exactly once, so a refactor that moves the code is
  an error here, not a mutant that silently changes nothing;
* the unmutated copy must pass first;
* a mutant counts as caught only if the tests were built and ran and at least
  one named test failed. A compile error is a broken mutant, not a catch.

Run: ``python3 code/scripts/check_board_vm_fast_mutants.py --check``
(``--only NAME`` runs one mutant.)
"""
from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

WALK = "src/fast/walk.rs"
TRANSLATE = "src/fast/translate.rs"
RUN = "src/fast/run.rs"
CHECK = "src/fast/check.rs"
MOD = "src/fast/mod.rs"
LIB = "src/lib.rs"
OP = "src/fast/op.rs"

# (name, what is weakened, [(file, anchor, replacement), ...])
MUTANTS: list[tuple[str, str, list[tuple[str, str, str]]]] = [
    (
        "subset-to-overlap",
        "an operand is accepted if its set merely overlaps the accepted set",
        [(WALK, "if !operand.within(Set::of(accepted)) {",
          "if operand.0 != 0 && operand.0 & Set::of(accepted).0 == 0 {")],
    ),
    (
        "local-set-not-propagated",
        "a growing local set does not cause another pass",
        [(WALK, "self.locals[index] = union;\n            self.changed = true;",
          "self.locals[index] = union;")],
    ),
    (
        "assignment-mask-ignored",
        "a local read before any store is typed as if stored",
        [(WALK, "if self.state.assigned & (1 << index) == 0 {", "if false {")],
    ),
    (
        "mask-untested-at-backward-jump",
        "a backward jump may bring fewer assignments than its target assumed",
        [(WALK, "walked.assigned & !edge.assigned != 0 || ", "")],
    ),
    (
        "join-accepts-different-stacks",
        "two paths with different stack sets join",
        [
            (WALK, "if into.depth != edge.depth || into.stack != edge.stack {",
             "if into.depth != edge.depth {"),
            (WALK, "|| !walked.matches(&state)", ""),
        ],
    ),
    (
        "swap-in-picture-only",
        "SWAP of computed values changes only the translator's picture",
        [(TRANSLATE, "if self.ws.picture[a].is_constant() && self.ws.picture[b].is_constant() {",
          "if true {")],
    ),
    (
        "dup-over-in-picture-only",
        "DUP and OVER of a computed value copy only the picture entry",
        [(TRANSLATE, "self.ws.picture[before] = if entry.is_constant() {",
          "self.ws.picture[before] = if true {")],
    ),
    (
        "literal-copy-names-a-stack-slot",
        "a copied constant refers to the original's stack slot",
        [(TRANSLATE, "self.ws.picture[before] = if entry.is_constant() {\n                    entry\n",
          "self.ws.picture[before] = if entry.is_constant() {\n"
          "                    let value = entry.constant().unwrap_or(0);\n"
          "                    Entry::Literal { slot: self.home(source), value }\n")],
    ),
    (
        "swap-without-temporary",
        "SWAP moves x to y then y to x",
        [(TRANSLATE,
          "self.mov(t, x)?;\n                    self.mov(x, y)?;\n                    self.mov(y, t)?;",
          "let _ = t;\n                    self.mov(x, y)?;\n                    self.mov(y, x)?;")],
    ),
    (
        "gpio-close-without-mask",
        "gpio.close leaves copies of the handle unrewritten",
        [(RUN, "machine.tombstone(handle, u32::from(b), stack);",
          "let _ = stack;")],
    ),
    (
        "bridged-close-without-mask",
        "a bridged close leaves copies of the handle unrewritten",
        [(RUN, "machine.tombstone(handle, locals, stack);",
          "let _ = (locals, stack, handle);")],
    ),
    (
        "gpio-close-scans-the-frame",
        "gpio.close rewrites every frame slot equal to the handle",
        [(RUN, "machine.tombstone(handle, u32::from(b), stack);",
          "let _ = stack;\n                    machine.scan(handle);")],
    ),
    (
        "bridged-close-scans-the-frame",
        "a bridged close rewrites every frame slot equal to the handle",
        [(RUN, "machine.tombstone(handle, locals, stack);",
          "let _ = (locals, stack);\n                        machine.scan(handle);")],
    ),
    (
        "arm-depends-on-operand-tag",
        "a capability arm behaves differently for u8 and u32 operands",
        [(LIB, "            CAP_RTC_SET => {\n",
          "            CAP_RTC_SET => {\n"
          "                if matches!(self.stack[..self.stack_len].last(), Some(Slot::U8(_))) {\n"
          "                    let _ = self.hal.watchdog_kick();\n"
          "                }\n")],
    ),
    (
        "bridge-reports-placeholder-offset",
        "a fault keeps the offset the bridged arm was given",
        [(RUN, "Some(hit) => RuntimeError { ip: hit.ip, kind },",
          "Some(_) => RuntimeError { ip: PLACEHOLDER_IP, kind },")],
    ),
    (
        "handle-kind-untested",
        "a handle of any kind is accepted",
        [(LIB, "!slot.open || slot.generation != handle.generation || slot.kind != kind",
          "!slot.open || slot.generation != handle.generation || (slot.kind != kind && false)")],
    ),
    (
        "generation-may-be-zero",
        "a handle generation may wrap to the tombstone value",
        [(LIB, "slot.generation = slot.generation.wrapping_add(1).max(1);\n        slot.kind = kind;",
          "slot.generation = slot.generation.wrapping_add(1);\n        slot.kind = kind;")],
    ),
    (
        "retarget-across-a-waiting-call",
        "a waiting call writes straight into the local that takes its result",
        [
            (TRANSLATE, "self.emit(op::BRIDGE, self.home(base), flags, n)?;",
             "let dest = if row.result.is_some() {\n"
             "            self.retarget(base)?\n"
             "        } else {\n"
             "            self.home(base)\n"
             "        };\n"
             "        self.emit(op::BRIDGE, dest, flags, n)?;"),
            (TRANSLATE,
             "if row.result.is_some() {\n            self.ws.picture[base] = Entry::Home;\n        }",
             "if row.result.is_some() {\n            self.finish_producer(dest, base)?;\n        }"),
        ],
    ),
    (
        "fusion-across-a-jump-target",
        "NEZ fuses with a conditional jump that something jumps to",
        [(TRANSLATE, "if !self.ws.walk.is_target(from) {", "if true {")],
    ),
    (
        "count-dropped-at-join",
        "instructions pending when paths join are never counted",
        [(TRANSLATE, "// jump here does not run the words before.\n            self.flush_count()?;",
          "// Every path arrives owing no count.\n            self.since = 0;")],
    ),
    (
        "trailing-halt-omitted",
        "running off the end has no HALT",
        [(TRANSLATE, "self.emit(op::HALT, 0, depth as u8, 0)?;", "")],
    ),
    (
        "zero-count-trap-removed",
        "a backward jump that counts nothing is taken",
        [(RUN, "if offset < 0 && $n == 0 {", "if offset < 0 && $n == 0 && false {")],
    ),
    (
        "frame-not-zeroed",
        "a run starts with the last run's frame",
        [(RUN, "form.frame = [0; FRAME_SLOTS];", "")],
    ),
    (
        'join-fall-through-not-made-home',
        'the operands of a path that falls into a target stay where they are',
        [(TRANSLATE, 'if is_target && fell {', 'if false {')],
    ),
    (
        'picture-kept-after-dead-code',
        'code reached only by a jump believes the picture of the code before it',
        [(TRANSLATE, 'if !fell {\n            self.ws.picture = [Entry::Home; STACK];', 'if false {\n            self.ws.picture = [Entry::Home; STACK];')],
    ),
    (
        'epoch-never-bumped',
        'a rewritten cache has the key of the old one',
        [(MOD, 'self.key = None;\n        self.epoch = next_counter(self.epoch);', 'self.key = None;\n        self.epoch = self.epoch.max(1);')],
    ),
    (
        'halt-depth-unfiltered',
        "a halt whose depth is not the replay's still keeps a stack",
        [(RUN, 'replayed(workspace, word).filter(|hit| hit.depth == depth)', 'replayed(workspace, word)')],
    ),
    (
        'bridge-run-time-capability-untested',
        'the bridge calls what the board does not have',
        [(RUN, '.filter(|_| self.hal.capabilities().supports(id))', '')],
    ),
    (
        'check-size',
        'a cache of any length is taken',
        [(CHECK, '!size.is_power_of_two() || size > MAX_CODE_WORDS ||', 'size > MAX_CODE_WORDS ||')],
    ),
    (
        'check-port',
        'an unsupported port is taken',
        [(CHECK, '|| !port.is_supported() {\n        return Err(CheckError::Shape);', '{\n        return Err(CheckError::Shape);')],
    ),
    (
        'check-board-capabilities',
        'a call the board cannot make is taken',
        [(CHECK, 'if checker.calls.iter().any(|&id| !capabilities.supports(id)) {', 'if false {')],
    ),
    (
        'check-slot-limit',
        'a slot past the limit is taken',
        [(CHECK, 'if slot >= self.port.slot_limit() {', 'if false {')],
    ),
    (
        'check-read-temporary',
        'the temporary is read',
        [(CHECK, 'if slot == self.port.temporary() {', 'if false {')],
    ),
    (
        'check-constant-write',
        'a constant slot is written',
        [(CHECK, 'if slot >= self.port.constant_base() {', 'if false {')],
    ),
    (
        'check-swap-shape',
        'a torn swap is taken',
        [(CHECK, '|| third != op::word(op::MOV, y, t, 0)', '')],
    ),
    (
        'check-swap-fields',
        'a swap with used spare fields is taken',
        [(CHECK, 'Self::zero(u32::from(c) | u32::from(c2))?;', '')],
    ),
    (
        'check-swap-writes',
        'a swap moves a constant',
        [(CHECK, 'self.write(x)?;\n        self.write(y)?;', '')],
    ),
    (
        'check-count-fields',
        'spare COUNT fields',
        [(CHECK, 'op::COUNT => {\n                Self::zero(u32::from(b) | u32::from(c))?;', 'op::COUNT => {')],
    ),
    (
        'check-mov-field',
        'spare MOV field',
        [(CHECK, 'op::MOV | op::NEZ => {\n                Self::zero(u32::from(c))?;', 'op::MOV | op::NEZ => {')],
    ),
    (
        'check-loadk32-fields',
        'spare LOADK32 fields',
        [(CHECK, 'op::LOADK32 => {\n                Self::zero(u32::from(b) | u32::from(c))?;', 'op::LOADK32 => {')],
    ),
    (
        'check-literal-field',
        'spare literal-form field',
        [(CHECK, 'contains(&code) => {\n                Self::zero(u32::from(c))?;', 'contains(&code) => {')],
    ),
    (
        'check-jmp-field',
        'spare JMP field',
        [(CHECK, '} else {\n                    Self::zero(u32::from(a))?;\n', '} else {\n')],
    ),
    (
        'check-sleep-field',
        'a SLEEP records any depth',
        [(CHECK, 'self.depth(c)?;', '')],
    ),
    (
        'check-now-field',
        'spare NOW field',
        [(CHECK, 'self.calls_capability(CAP_TIME_NOW_MS)?;\n                Self::zero(u32::from(c))?;', 'self.calls_capability(CAP_TIME_NOW_MS)?;')],
    ),
    (
        'check-halt-field',
        'spare HALT field',
        [(CHECK, 'count = Self::counted(a)?;\n                Self::zero(u32::from(c))?;', 'count = Self::counted(a)?;')],
    ),
    (
        'check-halt-depth',
        'a HALT deeper than the stack',
        [(CHECK, 'if b > self.port.max_stack {', 'if false {')],
    ),
    (
        'check-final-halt',
        "the final HALT's fields",
        [(CHECK, 'if b > port.max_stack || c != 0 {', 'if false {')],
    ),
    (
        'check-prologue-fields',
        'spare prologue fields',
        [(CHECK, 'Checker::zero(u32::from(b) | u32::from(c))?;', '')],
    ),
    (
        'check-zero-count',
        'a counted word may count nothing',
        [(CHECK, 'if n == 0 {\n            return Err(CheckError::ZeroCount);', 'if false {\n            return Err(CheckError::ZeroCount);')],
    ),
    (
        'check-jmp-zero-count',
        'a JMP may count nothing',
        [(CHECK, 'Self::zero(u32::from(a))?;\n                }\n                count = Self::counted(b)?;',
          'Self::zero(u32::from(a))?;\n                }\n                count = u32::from(b);')],
    ),
    (
        'check-gpio-open-capability',
        'gpio-open without the module calling it',
        [(CHECK, 'self.calls_capability(CAP_GPIO_OPEN)?;', '')],
    ),
    (
        'check-gpio-write-capability',
        'gpio-write without the module calling it',
        [(CHECK, 'self.calls_capability(CAP_GPIO_WRITE)?;', '')],
    ),
    (
        'check-gpio-read-capability',
        'gpio-read without the module calling it',
        [(CHECK, 'self.calls_capability(CAP_GPIO_READ)?;', '')],
    ),
    (
        'check-gpio-close-capability',
        'gpio-close without the module calling it',
        [(CHECK, 'self.calls_capability(CAP_GPIO_CLOSE)?;', '')],
    ),
    (
        'check-sleep-capability',
        'sleep without the module calling it',
        [(CHECK, 'self.calls_capability(CAP_TIME_SLEEP_MS)?;', '')],
    ),
    (
        'check-now-capability',
        'now without the module calling it',
        [(CHECK, 'self.calls_capability(CAP_TIME_NOW_MS)?;', '')],
    ),
    (
        'check-bridge-capability',
        'a bridged call the module does not make',
        [(CHECK, 'self.calls_capability(id)?;\n        let dedicated', 'let dedicated')],
    ),
    (
        'check-mode-word',
        'spare bits of the mode word',
        [(CHECK, 'Self::zero(mode >> 8)?;', '')],
    ),
    (
        'check-mode-slot',
        'the mode slot is unchecked',
        [(CHECK, 'self.read(mode as u8)?;', '')],
    ),
    (
        'check-close-stack-mask',
        'a mask names no stack position',
        [(CHECK, 'if self.port.max_stack < 32 && mask >> self.port.max_stack != 0 {', 'if false {')],
    ),
    (
        'check-bridge-dedicated',
        'the bridge takes a dedicated id',
        [(CHECK, 'if dedicated.contains(&id) || arguments', 'if arguments')],
    ),
    (
        'check-bridge-arity',
        'the bridge takes any arity',
        [(CHECK, '|| arguments != row.operands.len() {\n            return Err', '{\n            return Err')],
    ),
    (
        'check-bridge-bytes-result',
        'the bridge takes a bytes result',
        [(CHECK, 'if matches!(row.result, Some(CallResult::Value(set)) if set == TypeSet::BYTES) {', 'if false {')],
    ),
    (
        'check-bridge-flags',
        'the bridge takes any flags',
        [(CHECK, 'if flags & !allowed != 0 || flags & required != required {', 'if false {')],
    ),
    (
        'check-bridge-result-slot',
        'a result is written anywhere',
        [(CHECK, 'self.write(dest)?;\n        } else', '} else')],
    ),
    (
        'check-bridge-depth-slot',
        'a result-less destination is anything',
        [(CHECK, '} else if !(Port::STACK_BASE..=self.port.constant_base()).contains(&dest) {', '} else if false {')],
    ),
    (
        'check-bridge-tag-range',
        'any tag code',
        [(CHECK, 'if tag >= op::TAG_BYTES\n                ||', 'if tag > 31 ||')],
    ),
    (
        'check-bridge-tag-accepted',
        'any tag the call refuses',
        [(CHECK, '|| !super::walk::Set(1 << tag).within(super::walk::Set::of(accepted))', '')],
    ),
    (
        'check-bytes-operand',
        'bytes for any operand',
        [(CHECK, 'if accepted != TypeSet::BYTES\n                    ||', 'if')],
    ),
    (
        'check-bytes-length',
        'bytes longer than a buffer',
        [(CHECK, '|| len > MAX_BYTE_BUFFER_LEN', '')],
    ),
    (
        'check-bytes-bounds',
        'bytes outside the pool',
        [(CHECK, '|| offset + len > self.module.const_pool.len()', '')],
    ),
    (
        'check-argument-field',
        'spare argument bits',
        [(CHECK, 'Self::zero(argument >> 16)?;', '')],
    ),
    (
        'check-argument-slot',
        'an argument slot is unchecked',
        [(CHECK, 'self.read((argument >> 8) as u8)?;', '')],
    ),
    (
        'check-close-local-mask',
        'spare local-mask bits',
        [(CHECK, 'Self::zero(self.word(index + length)? >> 8)?;', '')],
    ),
    (
        'check-bridge-stack-mask',
        'a bridged close mask names no position',
        [(CHECK, 'self.stack_mask(self.word(index + length + 1)?)?;', '')],
    ),
    (
        'check-return-depth',
        'RETURN at any depth',
        [(CHECK, 'if c >= self.port.max_stack || tag', 'if tag')],
    ),
    (
        'check-return-tag',
        'RETURN with any tag',
        [(CHECK, '|| tag >= u32::from(op::TAG_BYTES) {', '{')],
    ),
    (
        'check-check-point',
        'work follows a call with no check point',
        [(CHECK, 'if after_last_call && !matches!', 'if false && !matches!')],
    ),
    (
        'check-sleep-last',
        'a last sleep is not a last call',
        [(CHECK, 'code == op::SLEEP_LAST || (', '(')],
    ),
    (
        'check-bridge-last',
        'a bridged call with no check point is not a last call',
        [(CHECK, '|| (code == op::BRIDGE && flags & op::BRIDGE_CHECK_POINT == 0)', '|| (flags == 255)')],
    ),
    (
        'check-count-sum',
        'counts need not sum',
        [(CHECK, 'if counted != instructions {', 'if false {')],
    ),
    (
        'check-trap-margin',
        'the image may fill the cache',
        [(CHECK, 'halt + 2 >= size ||', '')],
    ),
    (
        'check-trailing-words',
        'anything may follow the HALT',
        [(CHECK, '|| words[halt + 1..].iter().any(|&w| w != u32::from(op::TRAP))', '')],
    ),
    (
        'check-jump-start',
        'a jump into literal words',
        [(CHECK, 't <= halt && marks.marked(t)', 't <= halt')],
    ),
    (
        "jmp-depth-lost",
        "a backward JMP records no stack depth",
        [(TRANSLATE, "let depth = if target > from { 0 } else { before as u8 };",
          "let depth = 0;")],
    ),
    (
        "condition-not-home",
        "a backward conditional jump reads its condition where it is",
        [(TRANSLATE, "        if backward {\n            self.make_home(top)?;\n        }\n",
          "        let _ = backward;\n")],
    ),
    (
        "sleep-depth-lost",
        "a sleep records no stack depth",
        [(TRANSLATE, "self.emit(opcode, duration, n, depth_after as u8)?;",
          "self.emit(opcode, duration, n, 0)?;")],
    ),
    (
        "bridge-result-not-counted",
        "a bridged call's result is left out of the pause depth",
        [(OP, ".saturating_add((b & BRIDGE_HAS_RESULT != 0) as u8),",
          ".saturating_add(0),")],
    ),
    (
        "depth-unchecked",
        "the image check accepts any recorded depth",
        [(CHECK, "if depth > self.port.max_stack {", "if depth > 255 - 1 + 1 {")],
    ),
    (
        "charge-unbounded",
        "a counted word takes every pending count",
        [(TRANSLATE, ".saturating_add(u32::from(op::charge(code)))\n                    .min(255)",
          ".saturating_add(255)\n                    .min(255)")],
    ),
    (
        "count-word-unbounded",
        "a COUNT word takes every pending count",
        [(TRANSLATE, "let n = self.since.min(allowed).min(255);",
          "let n = self.since.min(allowed.max(255));")],
    ),
    (
        "segment-runs-through-a-target",
        "the words before a jump target lend their charge to what follows it",
        [(TRANSLATE, "            self.flush_count()?;\n            self.allowance = 0;\n",
          "            self.flush_count()?;\n")],
    ),
    (
        "release-keeps-fast-run",
        "a release leaves the paused fast run resumable",
        [(LIB, "            self.fast_paused = None;\n        }\n    }\n",
          "        }\n    }\n")],
    ),
    (
        "stack-run-keeps-fast-run",
        "a stack interpreter run leaves the paused fast run resumable",
        [(LIB, "        self.fast_paused = None;\n        if cursor.fast == 0 {",
          "        if cursor.fast == 0 {")],
    ),
    (
        "stack-runs-a-fast-cursor",
        "the stack interpreter takes a fast cursor",
        [(LIB, "if cursor.fast == 0 {\n", "if true {\n")],
    ),
    (
        "resume-serial-unchecked",
        "a copy of an older cursor resumes",
        [(RUN, "paused.serial == cursor.fast\n", "true\n")],
    ),
    (
        "resume-frame-unchecked",
        "a frame holding another run's values is read",
        [(RUN, "&& paused.serial == form.holds", "&& true")],
    ),
    (
        "resume-key-unchecked",
        "a paused run goes on in another image",
        [(RUN, "&& Some(paused.key) == form.image.key()", "&& true")],
    ),
    (
        "backward-condition-slot-unchecked",
        "a backward conditional jump's slot may be outside the stack",
        [(CHECK, "&& !(Port::STACK_BASE..self.port.constant_base()).contains(&a)",
          "&& false")],
    ),
    (
        "check-charge-unbounded",
        "the image check accepts any charge",
        [(CHECK, "if count > allowed.saturating_add(may) {", "if count > u32::MAX {")],
    ),
    (
        "check-charge-target",
        "the image check lets a segment run through a jump target",
        [(CHECK, "if marks.marked(index) {\n                allowed = 0;\n            }\n", "")],
    ),
    # Step 5.3, timed slices.
    (
        "timed-last-sleep-not-owed",
        "a long last sleep does not pause the run",
        [(RUN, "waited!(CAP_TIME_SLEEP_MS, code == op::SLEEP);",
          "if code == op::SLEEP {\n                        waited!(CAP_TIME_SLEEP_MS, true);\n                    }")],
    ),
    (
        "timed-sleep-no-test",
        "no check point after a sleep",
        [(RUN, "waited!(CAP_TIME_SLEEP_MS, code == op::SLEEP);", "")],
    ),
    (
        "timed-bridge-no-test",
        "no check point after a waiting bridged call",
        [(RUN, "waited!(id, true);", "")],
    ),
    (
        "timed-bridge-wall-untested",
        "a waiting bridged call never reads the clock",
        [(RUN, "waited!(id, true);", "if counter <= headroom {\n                            break Stop::Budget { word: at };\n                        }")],
    ),
    (
        "timed-count-misses-the-block",
        "the after-call test counts from the slice's start",
        [(RUN, "let executed = start.wrapping_sub(counter);", "let executed = 0;")],
    ),
    (
        "timed-now-not-seen",
        "the program's own clock reading is not one the runtime saw",
        [(RUN, "slice.saw(now, count);", "let _ = (slice, count);")],
    ),
    (
        "timed-now-count-stale",
        "a clock reading is recorded at the slice's starting count",
        [(RUN, "let count = self.counter.wrapping_add(start.wrapping_sub(counter));",
          "let count = self.counter;")],
    ),
    (
        "timed-counter-not-kept",
        "a fast slice's instructions are not added to the runtime's count",
        [(RUN, "self.counter = self.counter.wrapping_add(counted);\n", "")],
    ),
    (
        "timed-sleeps-twice",
        "a timed sleep is slept in the loop as well",
        [(RUN, "slice.asked_sleep_ms = duration;",
          "slice.asked_sleep_ms = duration;\n                        call!(self.hal.sleep_ms(duration).map_err(hal_error_kind));")],
    ),
    (
        "timed-woke-late-ignored",
        "a sleep that used up the wall time does not end the slice",
        [(RUN, ") if !at_end => {", ") if !at_end && false => {")],
    ),
    (
        "timed-last-sleep-pauses-again",
        "a run woken from its last sleep pauses once more",
        [(RUN, ") if !at_end => {", ") => {")],
    ),
    (
        "timed-last-sleep-spent",
        "a run resumed after its last sleep needs a budget to halt",
        [(RUN, "if counter <= headroom && !at_end {", "if counter <= headroom {")],
    ),
    (
        "timed-budget-not-cut",
        "a resumed slice may exceed the counter's headroom",
        [(RUN, "let budget = budget.min(u32::MAX - form.headroom());", "")],
    ),
    (
        "timed-error-offset-unreplayed",
        "a fault at slice entry keeps its placeholder offset",
        [(RUN, "if error.ip != PLACEHOLDER_IP && error.ip != NEXT_IP {", "if true {")],
    ),
    (
        "timed-stuck-names-the-call",
        "a clock found stopped at slice entry names the paused call",
        [(RUN, "ip: hit.resume_ip,", "ip: hit.ip,")],
    ),
    (
        "untimed-resume-cuts-a-sleep",
        "an untimed resume forgets what is owed of a sleep",
        [(RUN, "if let Err(error) = self.leave_timing(cursor) {",
          "if let Err(error) = Ok::<(), RuntimeError>(()) {")],
    ),
    (
        "program-slot-unchecked",
        "another program's image is run",
        [(RUN, "key.slot == self.slot && key.generation == self.generation",
          "key.generation == self.generation")],
    ),
    (
        "program-generation-unchecked",
        "an older upload's image is run",
        [(RUN, "key.slot == self.slot && key.generation == self.generation",
          "key.slot == self.slot")],
    ),
    (
        "resume-program-unchecked",
        "a paused run goes on as another program",
        [(RUN, "&& program.is(paused.key)", "")],
    ),
    (
        "fallback-reason-lost",
        "a fallback records no reason",
        [(RUN, "self.ran_in = Some(RanIn::Stack(refusal));", "let _ = refusal;")],
    ),
    (
        "stack-run-still-says-fast",
        "a stack interpreter run leaves the record saying fast",
        [(LIB, "self.ran_in = Some(fast::RanIn::Stack(None));", "")],
    ),
    (
        "refused-run-keeps-record",
        "an entry that refused keeps the last record",
        [(LIB, "            self.ran_in = None;\n        }\n    }\n",
          "        }\n    }\n")],
    ),
    (
        "timed-entry-keeps-record",
        "a timed fast entry that refuses keeps the last record",
        [(RUN, "self.ran_in = None;\n        let flagged", "let flagged")],
    ),
]

# A helper only the frame-scan mutants call: the wrong design, written out.
SCAN = """
    #[allow(dead_code)]
    fn scan(&mut self, handle: Handle) {
        let closed = encode_handle(handle);
        for slot in self.frame.iter_mut() {
            if *slot == closed {
                *slot = u32::from(handle.index);
            }
        }
    }

    /// "Closing rewrites the copies":"""
SCAN_ANCHOR = """
    /// "Closing rewrites the copies":"""

CRATES = ("board-vm-ir", "board-vm-asm", "board-vm-runtime")
# The suite at both ports' stack depths.
TESTS = ("fast16", "fast32")


CHECKED_ENV = {
    **os.environ,
    "CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS": "true",
    "CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS": "true",
}


def copy_crates(rust_root: Path, scratch: Path) -> Path:
    for name in CRATES:
        shutil.copytree(rust_root / name, scratch / name,
                        ignore=shutil.ignore_patterns("target", ".git"))
    manifest = scratch / "board-vm-runtime" / "Cargo.toml"
    manifest.write_text(manifest.read_text(encoding="utf-8") + "\n[workspace]\n",
                        encoding="utf-8")
    return scratch / "board-vm-runtime"


def apply(crate: Path, edits: list[tuple[str, str, str]]) -> dict[Path, str]:
    """Apply the edits; return the original texts so they can be restored."""
    originals: dict[Path, str] = {}
    texts: dict[Path, str] = {}
    for relative, anchor, replacement in [(RUN, SCAN_ANCHOR, SCAN), *edits]:
        path = crate / relative
        if path not in texts:
            originals[path] = texts[path] = path.read_text(encoding="utf-8")
        found = texts[path].count(anchor)
        if found != 1:
            raise ValueError(f"anchor found {found} times in {relative}: {anchor!r}")
        texts[path] = texts[path].replace(anchor, replacement)
    for path, text in texts.items():
        path.write_text(text, encoding="utf-8")
    return originals


def run_tests(crate: Path, toolchain: str | None) -> tuple[int, str]:
    argv = ["cargo"]
    if toolchain:
        argv.append(f"+{toolchain}")
    argv += ["test", "--offline", "--release", "--no-fail-fast",
             "--features", "fast-test-hooks",
             "--manifest-path", str(crate / "Cargo.toml"),
             "--target-dir", str(crate.parent / "target")]
    for test in TESTS:
        argv += ["--test", test]
    try:
        done = subprocess.run(argv, cwd=crate, capture_output=True, text=True,
                              timeout=600, check=False, env=CHECKED_ENV)
    except subprocess.TimeoutExpired:
        # A mutant that hangs the tests is noticed, but it is not evidence of
        # a named failing test.
        return -1, "timed out"
    return done.returncode, done.stdout + done.stderr


def failed_tests(output: str) -> list[str]:
    return sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED$", output, re.MULTILINE)))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--only", help="run one mutant by name")
    parser.add_argument("--toolchain", help="a rustup toolchain, e.g. 1.100.0")
    parser.add_argument("--scratch-parent", help="where to make the scratch copy")
    args = parser.parse_args()
    if not args.check:
        parser.error("--check is required")
    chosen = [m for m in MUTANTS if args.only in (None, m[0])]
    if not chosen:
        parser.error(f"no mutant named {args.only}")

    rust_root = Path(__file__).resolve().parents[1] / "packages" / "rust"
    with tempfile.TemporaryDirectory(prefix="board-vm-fast-mutants-",
                                     dir=args.scratch_parent) as name:
        crate = copy_crates(rust_root, Path(name).resolve(strict=True))
        code, output = run_tests(crate, args.toolchain)
        if code != 0:
            print(output[-4000:])
            print("the unmutated copy does not pass", file=sys.stderr)
            return 1
        survivors = []
        for mutant, description, edits in chosen:
            originals = apply(crate, edits)
            try:
                code, output = run_tests(crate, args.toolchain)
            finally:
                for path, text in originals.items():
                    path.write_text(text, encoding="utf-8")
            failures = failed_tests(output)
            if code > 0 and failures:
                print(f"CAUGHT   {mutant}: {description}; "
                      f"{len(failures)} failed, e.g. {failures[0]}")
            else:
                survivors.append(mutant)
                print(f"SURVIVED {mutant}: {description} (exit {code})")
                print(output[-3000:])
            sys.stdout.flush()
    if survivors:
        print(f"survivors: {', '.join(survivors)}", file=sys.stderr)
        return 1
    print(f"all {len(chosen)} mutants caught")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
