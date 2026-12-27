//! D-752. Keep the v490 key and signing interfaces when applying upstream
//! validation fixes. The archived extrinsic source must reproduce the same
//! two edits from the reviewed parent and child.
use super::*;

pub(super) const REV: &str = "60c51c2f12dac8b2590bd954bf8c3e4ea73d1068";
pub(super) const PARENT: &str = "2e0fddf5fbf470f6bcfe067973fc49ae7d2a6af4";
pub(super) const ENCODE: &str = "src/codec/encode.rs";
pub(super) const DELAY: &str = "src/timelock/mod.rs";
const EXTRINSIC: &str = "src/codec/extrinsic.rs";
const PATHS: [&str; 3] = [ENCODE, DELAY, EXTRINSIC];

pub(super) fn enabled(fork: &Fork, version: &str) -> Result<bool> {
    let v = semver::Version::parse(version)?;
    Ok(fork.origin == Origin::Core && v.major == 0 && v.minor == 490 && v.patch >= 6)
}

pub(super) fn check_pin(pins: &DocumentMut, fork: &Fork) -> Result<bool> {
    let active = enabled(fork, version(pins, fork)?)?;
    let pin = entry(pins, fork)?.get("validation_rev");
    ensure!(
        if active {
            pin.and_then(Item::as_str) == Some(REV)
        } else {
            pin.is_none()
        },
        "unexpected or missing validation revision for {}",
        fork.package()
    );
    Ok(active)
}

fn check(bytes: &[u8], digest: &str, path: &str) -> Result<()> {
    ensure!(
        hex::encode(Sha256::digest(bytes)) == digest,
        "unreviewed content for {path}"
    );
    Ok(())
}

// Both versions of the upstream file are pinned. Require the complete diff
// to consist of exactly two single-line replacements with unique targets.
fn apply_era(base: &str, before: &str, after: &str) -> Result<Vec<u8>> {
    let lines = |text: &str| text.split_inclusive('\n').count();
    ensure!(lines(before) == lines(after), "unexpected era patch length");
    let mut result = base.to_owned();
    let mut changes = 0;
    for (old, new) in before
        .split_inclusive('\n')
        .zip(after.split_inclusive('\n'))
    {
        if old != new {
            let mut matches = result
                .match_indices(old)
                .filter(|(pos, _)| *pos == 0 || result[..*pos].ends_with('\n'));
            let (pos, _) = matches.next().context("missing era patch target")?;
            ensure!(matches.next().is_none(), "ambiguous era patch target");
            result.replace_range(pos..pos + old.len(), new);
            changes += 1;
        }
    }
    ensure!(changes == 2, "unexpected era patch size");
    Ok(result.into_bytes())
}

pub(super) fn reviewed(store: &Path, relative: &str, base: &[u8]) -> Result<Vec<u8>> {
    let path = format!("sdk/bittensor-core/{relative}");
    let fixed = show(store, REV, &path)?;
    match relative {
        ENCODE => {
            check(
                base,
                "5a2a8bae7c761cea43663a9bb300f2e69e640e7b646f264802334294d3534fdf",
                relative,
            )?;
            check(
                &fixed,
                "3d428c2f3049a6bbcec8f1cd0da3e8abda6823e01c3d325abbd78544fa584da2",
                relative,
            )?;
            Ok(fixed)
        }
        DELAY => {
            check(
                base,
                "4af219f4b2faeefb19d48add595b1a23982ad4515695c094420b636721e7aa47",
                relative,
            )?;
            check(
                &fixed,
                "57fc6e9cb4678a5814e8571e2d367f43f94b63cff4fadb13ebc2505a6de94292",
                relative,
            )?;
            Ok(fixed)
        }
        EXTRINSIC => {
            let parent = show(store, PARENT, &path)?;
            check(
                base,
                "77e87479652fa6d564a9e9d3634b99d204ddb259ecf7a04daad8707ba02d1bef",
                relative,
            )?;
            check(
                &parent,
                "2ad32392dc6995ba131aedd8e627e86125c3829173366659835d77def1d4a803",
                relative,
            )?;
            check(
                &fixed,
                "ab804fe3eb5ec7f1528ffa8c68c1e965e3ccc3f6934f4b5a386d975fd5d48d8d",
                relative,
            )?;
            let result = apply_era(
                std::str::from_utf8(base)?,
                std::str::from_utf8(&parent)?,
                std::str::from_utf8(&fixed)?,
            )?;
            check(
                &result,
                "33630a722abda74a29e51bf489743932a650cafe95cb92a231b6756458802e94",
                relative,
            )?;
            Ok(result)
        }
        _ => bail!("unexpected validation backport path {relative}"),
    }
}

pub(super) fn applies(relative: &str) -> bool {
    PATHS.contains(&relative)
}

pub(super) fn backport(store: &Path, files: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    for rev in [REV, PARENT] {
        ensure_commit(
            store,
            &Source {
                repo: UPSTREAM.into(),
                rev: rev.into(),
            },
        )?;
    }
    // Shallow caches can hide parents from rev-parse.
    let commit = String::from_utf8(git(store, &["cat-file", "commit", REV])?)?;
    let parents: Vec<_> = commit
        .lines()
        .take_while(|l| !l.is_empty())
        .filter_map(|l| l.strip_prefix("parent "))
        .collect();
    ensure!(parents == [PARENT], "unexpected validation parent");
    for path in PATHS {
        let current = files
            .get_mut(path)
            .with_context(|| format!("missing {path}"))?;
        *current = reviewed(store, path, current)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_reviewed_line_accepts_the_pin() -> Result<()> {
        let core = fork("core")?;
        let mut pins: DocumentMut =
            "[core]\ntag='v490'\n[publish.core]\nversion='0.490.5'".parse()?;
        assert!(!check_pin(&pins, core)?);
        pins["publish"]["core"]["validation_rev"] = value(REV);
        assert!(check_pin(&pins, core).is_err());
        pins["publish"]["core"]["version"] = value("0.490.6");
        assert!(check_pin(&pins, core)?);
        assert!(!enabled(fork("hashed")?, "0.490.6")?);
        assert!(!enabled(core, "0.602.0")?);
        pins["publish"]["core"]["validation_rev"] = value(PARENT);
        assert!(check_pin(&pins, core).is_err());
        pins["publish"]["core"]["validation_rev"] = Item::None;
        assert!(check_pin(&pins, core).is_err());
        Ok(())
    }

    #[test]
    fn era_patch_needs_both_edits_and_unique_complete_lines() -> Result<()> {
        let a = "one\ntwo\n";
        let b = "three\nfour\n";
        assert_eq!(apply_era("one\nkeep\ntwo\n", a, b)?, b"three\nkeep\nfour\n");
        for wrong in ["one\n", "one\nfour\n", "one\ntwo\nmore\n"] {
            assert!(apply_era(a, a, wrong).is_err());
        }
        for wrong in ["prefixone\ntwo\n", "one\none\ntwo\n", "one\n"] {
            assert!(apply_era(wrong, a, b).is_err());
        }
        Ok(())
    }
}
