# Keep v2 fixture controls aligned with their checked inputs

The synthetic reach tests now use exact R9 feature declarations while preserving
canonical CRC reference expressions. Kit tests separately check a noncanonical
path and a missing canonical category file. The sparse subject test's tracked
ct-compare binding and declared source input are now materialized for the full
package run.
