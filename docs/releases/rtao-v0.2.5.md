# rtao 0.2.5

This release adds the Finney lending CLI and improves runtime lookups at pinned
blocks and mnemonic validation during wallet creation.

## Changes by decision

- D-345 exposes Lending market parameters, positions, quotes, and open and close
  commands through `rtao lending`.
- D-348 preserves the lending pallet identity in quote refusals so the CLI can
  explain the matching Lending error.
- D-347 reads the state runtime spec at the pinned block hash. Block decoding
  still uses the parent runtime, including at an activation boundary.
- D-353 validates the word count for every wallet key being created before
  preparing hashed registration. Wallet help describes the scheme-specific
  word counts.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas that declare
`readable_by` of 4 or lower. It writes schema 3 until explicit compaction of a
finished operation raises that journal to schema 4. Weight work, attempt material,
and scheduler checkpoints use format 1.

Version 0.2.4 can reopen journals written by 0.2.5. An unsupported `readable_by`
value produces a version error and preserves the file.
