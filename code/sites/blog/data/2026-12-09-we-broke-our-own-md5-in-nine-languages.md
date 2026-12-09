---
title: We broke our own MD5 in nine languages
date: 2026-12-09
excerpt: We wrote MD5 from scratch, then pointed three classic attacks at it: a published collision pair, a length-extension forgery and a birthday attack. The same demo exists in nine languages, and you can run it in seconds.
---

# We broke our own MD5 in nine languages

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

There is a particular joy in building a thing and then hitting it with a hammer. We implemented MD5 from scratch in many languages, following RFC 1321, and then wrote a small program called `hash-breaker` that attacks that same MD5 three different ways. Every attack works. That is the point: MD5 is broken, and it is more convincing to watch it break than to be told.

This post explains the three attacks for people who have never met a hash function, shows real output from running the demo, and is careful about what the demo does and does not show. Everything is as of `a96be59c993` on main (2026-12-08), and the commands are ones we ran for this post.

## What a hash function promises

A hash function turns any pile of bytes into a short, fixed-size fingerprint. MD5's fingerprint is 16 bytes (128 bits), written as 32 hex characters. The MD5 of the three letters `abc` is `900150983cd24fb0d6963f7d28e17f72`; that is one of the RFC 1321 test vectors, and the Python package's tests check it (`code/packages/python/md5/tests/test_md5.py`).

A good fingerprint makes two promises. Change one byte of the input and the fingerprint changes completely. And nobody can find two *different* inputs with the *same* fingerprint. That second promise is called collision resistance, and it is what lets you treat a fingerprint as a stand-in for the file itself. If I can show you two files with one fingerprint, then a signature on the fingerprint is a signature on both files.

## Attack 1: a collision you can hold in your hand

In 2004, Xiaoyun Wang and Hongbo Yu published the first practical way to find MD5 collisions. The demo's header attributes its pair to that work (the file says "Wang & Yu, 2004"); we have not re-derived the pair, and the post treats it as the published artefact the program says it is. It is two 128-byte messages that differ in only six bytes. From `code/programs/python/hash-breaker/main.py`, run with `python3 main.py`:

```
Blocks differ at 6 byte positions: [19, 45, 59, 83, 109, 123]
  Byte 19: A=0x87  B=0x07
  Byte 45: A=0x71  B=0xf1
  ...
MD5(A) = 79054025255fb1a26e4bc422aef54eb4
MD5(B) = 79054025255fb1a26e4bc422aef54eb4
Match?   YES — COLLISION!

SHA-1(A) = a34473cf767c6108a5751a20971f1fdfba97690a
SHA-1(B) = 4283dd2d70af1ad3c2d5fdc917330bf502035658
SHA-1 distinguishes them? YES
```

Two different inputs, one fingerprint. The demo also shows that SHA-1 tells the pair apart, which is a nice reminder that "broken" is a property of one specific function, not of hashing. (SHA-1 has its own, later, collision story. We are not claiming it is safe.)

How do we know our MD5 is not the thing that is wrong? We did not take our own code's word for it. We fed the same two 128-byte blocks, extracted from that output, to Python's standard `hashlib.md5`. It printed `79054025255fb1a26e4bc422aef54eb4` for both. A hand-written MD5 and the library MD5 agree, so the collision belongs to MD5 and not to our code.

Notice what this attack is not. We did not find a new collision. We took a published one and checked it. Finding such pairs from scratch is a research-grade job, and the demo's closing text claims they "can be generated", which is true in the literature but is not something this program does.

## Attack 2: forging a message you were never allowed to sign

This one is my favourite, because it exploits how MD5 is built rather than a numerical accident.

MD5 reads its input in 64-byte blocks. It keeps a running state of four 32-bit numbers, folds each block into that state, and at the end *the final state is the fingerprint*. That design is called Merkle-Damgård, and it has a consequence: if you know a fingerprint, you know the machine's state at the end of that message. You can restart the machine from that state and keep feeding it.

Now imagine a server that signs messages with `MAC = md5(secret || message)`, where `||` means "stuck together". An attacker who sees one message and its MAC, and who knows how long the secret is, can append their own data and compute a valid MAC for the longer message, without ever learning the secret. The one complication is padding: MD5 pads every message out to a block boundary with a `0x80` byte, zeros, and the length in bits. The attacker's forged message has to include that padding in the middle of it, which is fine, because they can compute it.

The demo runs exactly this. The server's MAC covers `supersecretkey!!` (16 bytes the attacker never sees) plus `amount=100&to=alice`. The attacker appends `&amount=1000000&to=mallory`:

```
MAC = md5(secret || message): fddd6285f69a31ccd176db8f10a701d8
Length of (secret || message): 35 bytes

Step 1: Extract MD5 internal state from the hash
  A = 0x8562ddfd, B = 0xcc319af6, C = 0x8fdb76d1, D = 0xd801a710

Step 2: Compute MD5 padding for the original message
  Padding (29 bytes): 8000000000000000000000000000000000000000001801000000000000

Step 4: Initialize hasher with extracted state, feed evil_data
  Forged hash: bea93fa43b08cc26efbbe81fa6aebd8f

Step 5: Verify — compute actual md5(secret || message || padding || evil_data)
  Actual hash: bea93fa43b08cc26efbbe81fa6aebd8f
  Match?       YES — FORGED!
```

Read the padding line: `80`, a run of zeros, then `1801000000000000`. That tail is 0x118 = 280 little-endian, which is 35 bytes times 8 bits. The 35-byte input plus 29 bytes of padding makes exactly one 64-byte block. The attacker's forgery starts from those four numbers, never touching the secret, and lands on the same fingerprint as the honest computation in step 5.

Two details are worth being honest about. The demo's "attacker" is a function in the same file as the "server", so it cheats by *knowing* the secret's length (the real attack assumes you know or can guess it, since there are only so many plausible lengths) and, for step 5, by actually having the secret to verify against. And to restart the hash from a chosen state the Python demo reaches into our package's private `_compress` function, because a well-behaved MD5 API will not let you set its state. That is not a flaw in the attack; it is the whole reason the attack needs the hash's internals. The fix, as the demo says, is HMAC, which wraps the hash in two layers so that the attacker cannot extend past the outer one.

## Attack 3: the birthday attack, on a deliberately weakened hash

The birthday paradox says that in a room of 23 people, two probably share a birthday, which feels wrong until you count pairs. The same arithmetic means that for a hash with `N` possible outputs you find a collision after only about `√N` tries, instead of `N`.

Full MD5 has 2^128 outputs, so a plain birthday attack costs around 2^64 hashes: far too many for a demo. So the program truncates MD5 to its first 32 bits and looks for two random 8-byte messages whose truncated fingerprints match. With 2^32 outputs, the square root is 2^16 = 65,536.

```
COLLISION FOUND after 105751 attempts!

  Message 1: 2f2c0aacb3821567
  Message 2: e383af67ce06e37d
  Truncated MD5 (4 bytes): 5d58cd48
  Full MD5 of msg1: 5d58cd48114c397712388898d64b4fb0
  Full MD5 of msg2: 5d58cd480527fa394fc47619c319d1b9

  Expected ~65536 attempts (2^16), got 105751
  Ratio: 1.61x the theoretical expectation
```

The two full fingerprints share their first four bytes and nothing else. Two caveats the program's own output glosses over.

**The attempt count is a seeded random walk, not a constant.** The Python lane calls `random.seed(42)`, so on our machine (Python 3.13.18) two consecutive runs printed byte-identical output including `105751`. But each language seeds its own generator, and the lanes do not all use the same one, so the count differs between languages. We ran five lanes at this commit and got 105,751 (Python), 90,555 (Go, `math/rand` seed 42; two runs, same number), 120,733 (Ruby, `srand(42)`), and 126,443 for both Perl and Rust, which hand-roll the same xorshift32 generator with seed 42. We did not run the Elixir, Lua, Swift or TypeScript lanes, so we make no claim about their numbers. Different seeds or a different Python version would give different counts.

**"Expected 65,536" is the scale, not the average.** For the standard birthday calculation the mean number of draws is about 1.25 times √N, so roughly 82,000 here, and 50 percent of runs finish by about 77,000. A ratio of 1.38x to 1.93x over 65,536 is an unlucky-ish but unremarkable sample, not a bug. The demo's text calls 65,536 "the theoretical expectation", which is loose, and we would tighten the message.

## Nine languages, one demo

The count is right: `ls -d code/programs/*/hash-breaker` at this commit lists nine directories, for Elixir, Go, Lua, Perl, Python, Ruby, Rust, Swift and TypeScript. Each lane's source file contains all three attack sections (a search for `ATTACK 1`, `ATTACK 2` and `ATTACK 3` finds six matching lines in every lane), and each lane depends on the repository's own MD5 package for its language: for example `mix.exs`, `Gemfile`, `package.json` and `Package.swift` point at `code/packages/<lang>/md5`. A search of the nine sources for the standard libraries' hash APIs (`hashlib`, `crypto/md5`, `:crypto`, `CryptoKit`, `createHash`, `Digest::MD5`, `OpenSSL`) found none outside a comment in the Python file saying it is not used. The sources run from roughly 320 to 425 lines each.

Each lane is a separate program, not one program ported by a tool. That is the real value of the exercise. Writing the same three attacks nine times shakes out every place where a language's integers differ, since MD5 lives on 32-bit wraparound arithmetic and each language handles that its own way. If our MD5 had a byte-order or overflow bug in any of those, the length-extension step would not match, because the forgery has to be bit-exact.

We ran the Python, Go, Ruby, Perl and Rust demos for this post. In each, the collision printed `Match?   YES — COLLISION!` and the forgery printed `Match?       YES — FORGED!`. The other four we have read but not executed, so treat "all nine work" as "all nine are present and consistent in structure, five verified by running".

## What this proves, and what it does not

It shows three things, each with a different cause: MD5's compression function can be attacked (collision), MD5's structure leaks its state (length extension), and 128 bits is too few to be comfortable (birthday). The first two are specific to MD5 and designs like it; the third is generic.

It does not show that our MD5 is *secure*, because MD5 is not. It also does not show that every MD5 we ship is correct on every input. The repository's own README says "MD5 is cryptographically broken... Do NOT use for passwords, digital signatures, or TLS" (`code/packages/python/md5/README.md`). What the demo does give you is a good set of cross-checks: a published collision pair, an RFC test vector, an agreement with `hashlib`, and a forgery that only works if the compression function is implemented bit-exactly.

## Try it yourself

```sh
cd code/programs/python/hash-breaker
PYTHONPATH=../../../packages/python/md5/src:../../../packages/python/sha1/src \
  python3 main.py
```

The `BUILD` file uses `uv` to install the md5 package into a virtual environment; the `PYTHONPATH` form above is the quick way. If a number in this post does not match your run, the seed or interpreter differs, and that is expected for the birthday count. The collision hash `79054025255fb1a26e4bc422aef54eb4` and the forged MAC `bea93fa43b08cc26efbbe81fa6aebd8f` are deterministic and should not change.
