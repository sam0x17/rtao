# rtao 0.2.6

This patch corrects currency labels in the Lending and basket swap CLI,
bounds wallet registration reads, and improves signer and Shield diagnostics.

## Changes by decision

- D-356 labels Lending and basket swap inputs according to their currency.
- D-346 reads wallet registration status from one finalized snapshot with
  saved public wallet data.
- D-354 gives focused recovery guidance for Shield timing errors.
- D-355 reconciles Ledger signing-purpose handling and Vault tab reconnection.
- D-352 covers both collateral-all stake caps and the refusal when conviction
  locks the full position.
- EVM ABI integer inputs accept uppercase hexadecimal prefixes and negative
  hexadecimal values for signed integer types.

## Journal compatibility

The operation journal reads schemas 1 through 4 and newer schemas with
`readable_by` of 4 or lower. It writes schema 3 until explicit compaction
of a finished operation raises it to schema 4. Weight work, attempt material,
and scheduler checkpoints use format 1.

Version 0.2.5 can reopen journals written by 0.2.6. An unsupported
`readable_by` value produces a version error and preserves the file.
