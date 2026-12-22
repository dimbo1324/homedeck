# Task Checklist

**Task:** upgrade `git2` from 0.21 to 0.22, because RUSTSEC-2026-0706 ("Potential undefined behavior
when calling `DiffBinaryFile::data()`") fails `cargo deny check` on `main`, and with it the full
gate. (The previous filled checklist is commit `444ad5e3`.)

**Date:** started 2026-12-22T17:18-03:00
**Branch:** `security/git2-0.22`, from `main`. Not merged and not pushed: both wait for the owner.

## Preparation

- [ ] This checklist committed
- [ ] The changelog of `git2` 0.22 and the advisory read; every `git2` call of the product checked
      against them, `DiffBinaryFile::data()` in particular

## Implementation

- [ ] `git2` 0.22 in the root `Cargo.toml`; `Cargo.lock` changed only for `git2` and what it needs
- [ ] What the new version breaks in `homedeck-diff`, `homedeck-engine`, `homedeck-reports` and
      `homedeck-cli` repaired
- [ ] Reading the status of a project still never writes to its git index (invariant I2): libgit2 2.0
      refreshes the index by default, so it is switched off, and a test holds it

## Verification

- [ ] `cargo deny check` passes, with no ignore entry for the advisory
- [ ] The tests of the four crates pass
- [ ] `cargo xtask gate`, full, is green

## Completion

- [ ] `CHANGELOG.md` if users are affected; documents that name the version or the behaviour
- [ ] Diff reviewed; committed on the branch; report to the owner (Russian)
