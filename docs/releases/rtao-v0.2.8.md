# rtao 0.2.8

This patch improves transaction preparation, receipts and weight reveal scheduling.

## Changes by decision

- D-327 requires Shield for raw multisig approval of capped burned registration,
  including nested calls. Current runtimes refuse uncapped registration during
  preparation.
- D-350 flags unknown submission outcomes in JSON receipts and directs callers
  to check the chain before resubmitting.
- D-343 resolves eligible EVM aliases for multisig commands at one finalized block.
- D-360 accepts `--wallet.name` and `--wallet-name` as wallet selectors.
- D-340 uses runnable `rtao` commands in Lending error guidance.
- D-359 starts weight reveal prediction after commit inclusion, including for a
  zero-period schedule.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas with
`readable_by` of 4 or lower. It writes schema 3 until explicit compaction raises
a finished record to schema 4. Weight work, attempt material and scheduler
checkpoints keep format 1, as in 0.2.7.
