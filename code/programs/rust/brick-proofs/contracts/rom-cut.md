# Contract: `rom-cut` (a cut, not a brick)

**This file is the one definition of the ROM cut contract.**  ING05, ING04 and ING07 point here
and do not restate it.  A *cut* is the named boundary where a memory that is not our gates (a ROM
image, an external EEPROM, a boot ROM) attaches to a chip.  It has **no rung**: nothing here is a
checked result, because there is nothing of ours to check.

```text
            chip (our gates)                 |          attached memory (not ours)
   address  ---------------- addr[addr_w] ---+--->  a function  f : address -> word
   data     <--------------- data[data_w] ---+----  data = f(address)
                                           the cut
```

## Assumption id

`cut.rom.function-of-address` (**proposed**: it is in
`code/assumptions/ingot4-ids.proposed.json`, and the `cut.*` family is not yet in VER13's family
list, so the owner must add the family or rename the id before signing).  It is the id a chip's
evidence cites for this contract.

## Assumes (of the attached memory)

- Its output depends **only on the current address**.  For the `sync1` form, on the **registered
  address**: the address the `read-reg` brick captured at the last enabled edge.
- The address reaches the cut unchanged and stable for the access.
- The answer arrives within the access.  How long an access is, and how a slow memory is waited
  for, is the chip's bus, not this contract.

## Guarantees

Nothing.  The contract is what a chip proof may **assume**: it may treat the read data as
`f(address)` for an arbitrary `f`, so it must hold for every ROM content unless the chip states a
particular image.

## Which function

The contract does not choose `f`.  A deployment does, by declaring what is attached (an image
file, an EEPROM's contents).  A chip that depends on particular words, or on unprogrammed words
reading 0, states the image; the model is then `rom_model(image)`.

## Model

`brick-models/src/models/rom_model.rs`: `RomModel`, an array of `2^addr_w` words read as a
function, where an address past the listed words reads 0.  It is a model for simulation and for
checking `rom-image`; it says nothing about a real memory.

## Related ids

`gate.memory.external-rom-combinational` (ING00 section 6.2) is the chip-level statement that the
program memory is **outside the netlist and answers in the same clock**.  It is about one chip's
timing; this contract is about what the memory's answer depends on.  A chip with an external
combinational ROM cites both.  `gate.rom.latency-zero` is the special case this generalises.

## The one brick in the cut family

`read-reg` (contract `read-reg.md`) is the `sync1` address or data register.  The ROM built from
our own gates is `rom-image` (contract `rom-image.md`), which is *not* a cut: its contents are
checked.
