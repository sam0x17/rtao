# rtao 0.2.8

This patch improves transaction preparation, receipts and weight reveal scheduling.

## Changes

- Raw multisig approval requires Shield when it contains a capped burned
  registration, including nested calls. Current runtimes reject uncapped
  registration during preparation.
- JSON transaction receipts flag unknown submission outcomes and direct
  callers to check the chain before resubmitting.
- Multisig commands resolve eligible EVM aliases at the same finalized block
  used for the rest of the operation. The CLI accepts `--wallet.name` and
  `--wallet-name` as wallet selectors.
- Lending error guidance uses runnable `rtao` commands.
- The weight reveal predictor starts after commit inclusion, including for
  a zero-period schedule.

## Journal compatibility

This release retains the operation journal and weight checkpoint formats used by 0.2.7.
