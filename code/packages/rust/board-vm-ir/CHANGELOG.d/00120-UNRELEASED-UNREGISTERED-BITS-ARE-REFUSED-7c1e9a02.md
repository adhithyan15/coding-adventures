### Unregistered feature bits are a broken rule

`FeatureSet::first_broken_rule` now refuses a set with any bit the registry
does not name (`FeatureRule::UnregisteredBit`, bits 24 to 63 today), as well as
the reserved bits. `FeatureSet::REGISTERED` is the mask. This is a firmware
build check; hosts still ignore such bits in a board reply (BVM22).
