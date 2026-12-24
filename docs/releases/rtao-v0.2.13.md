# rtao 0.2.13

## Changes by decision

D-694 reconciles the generated read namespaces, blocking facade signatures,
and scalar query defaults with the authenticated Finney 602 catalog. The
basket redemption preview is a pinned one-block read and preserves the
runtime's exact account and decimal shapes.

D-695 matches Finney 602 EVM precompile byte arguments and accepts uppercase
`0X` address prefixes while retaining the existing width and sign checks. The
change is at the ABI boundary and does not alter transaction wire formats.

D-696 adds the typed basket redemption intent after its preview read and
catalog metadata. The intent carries exact previewed arguments through nested
policy checks and refuses when the reviewed runtime operation is unavailable.

D-697 keeps imported notices and EVM test provenance tied to the authenticated
source tree and excludes the CLI license fixture from semver manifest
discovery. D-698 gives the doctor test its own outer
workspace so it exercises the same exclusions in any temporary directory. These are source and release
verification changes.

## Journal compatibility

There are no persisted journal format changes. The operation journal reads
schemas 1 through 4 and newer schemas with a `readable_by` value of 4 or
lower. It writes schema 3. Explicit compaction can upgrade a finished record
to schema 4. Weight work, attempt material, and scheduler checkpoints use
format 1.

rtao 0.2.12 can reopen records written by 0.2.13, including compacted
records. A reader that encounters an unsupported schema refuses to open the
journal and preserves its contents.
