# rtao 0.2.20

## Changes by decision

### Bulk stake removal

Use `rtao stake remove --all --all-positions --wallet NAME` to review
all eligible positions in one wallet. Use `--all --all-wallets` for
a review by wallet. Exclusions apply to every alias of a coldkey.
The CLI checks the scope before wallet discovery and shows which
positions must stay staked and why (D-723, D-724, D-725).

The review shows exact stake amounts and the price limit for each
exit. An overweight batch stops before signing. Each wallet submits
one transaction. If you interrupt a sweep, check the confirmed exits,
any unresolved transaction and the untouched wallets before starting
another one. A later root claim has its own approval and result
(D-727, D-728, D-729).

### Encrypted hotkeys

The CLI now honors `--wallet-password-file` when signing or decrypting
with an encrypted hotkey (D-730). Explicit and wallet-wide passwords
take priority. The hotkey’s encoded password variable comes before
the coldkey fallback, followed by the password file and enabled native
providers. A wrong password stops the attempt. Library users can opt
in with `Wallet::with_hotkey_unlock_sources`. This leaves the password
used to write new hotkeys under separate control.

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.19 can reopen records written by 0.2.20, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
