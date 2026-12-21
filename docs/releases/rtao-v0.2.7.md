# rtao 0.2.7

This patch corrects root-claim fee estimates and reduces redundant runtime
adoption issue updates.

## Changes by decision

- D-357 quotes dynamic root-claim fees against the same finalized state used
  for preflight and reads that state's applied multiplier. The spent-fee
  estimate follows the runtime's combined claim weight allowance from spec 488.
- D-358 refreshes the upcoming-runtime issue only when its title or body
  changes. The notice identifies Finney and Testnet as the observed networks.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas with
`readable_by` of 4 or lower. It writes schema 3 until explicit compaction
of a finished operation raises it to schema 4. Weight work, attempt material,
and scheduler checkpoints use format 1.

Version 0.2.6 can reopen journals written by 0.2.7. An unsupported
`readable_by` value produces a version error and preserves the file.
