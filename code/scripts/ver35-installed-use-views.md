# Original installed source, import, loader and use views

`ver35_installed_use_views` admits the closed core/alloc source/export once
before tools, passes all native use fixture premises, then stages those exact
original members and the re-admitted native executable in one immutable image.
Four separate isolated invocations produce source-map, extern, confined-loader
and use snapshots. Package source is never executed; compiler-local IDs are
not joined between invocations.

Each original raw stream is admitted independently. Existing source/import/
loader checks are shared without changing the earlier assembler's public
contract. The use snapshot supplies its own nested inventory and loaded crates,
and its own core import policy must pass. A passing standalone import view
cannot clear a known-std or unresolved obligation in that nested snapshot.
Unknown use resolutions, glob members, tree edges and callable effects remain
explicit gaps, even when the finite known-import policy is satisfied.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_installed_use_views.py

The CLI accepts only the established trusted package/version/revision/archive/
Git/toolchain/metadata/support/native-source-pin inputs. It accepts no source,
profile or receipt override. Detailed diagnostic output belongs in local
evidence storage. The same-input relation and byte hashes do not authenticate
the compiler, owner approval or an execution receipt. Native coverage,
complete dependency/effect closure, consumer build contexts and F13 remain
unavailable or unresolved; no package is qualified by this entry.

See [VER35bh](../specs/VER35bh-installed-use-views.md).
