# Issues inherited from upstream

Problems this project found in the base it is built on, which it does not fix. They are recorded
so that anyone looking at a failing check knows where the failure comes from, and so that a later
update does not carry a fix for someone else's bug.

## `cargo xtask gpui-patches check` fails on v0.15.0

On v0.15.0 the check reports two crates out of step with their patches:

```
gpui-pre 0.3.14: does not match the patches
  removed.txt: benches/ is not in the package
  0001-cargo-toml.patch: doesn't apply
  0026-file-drop-is-mouse-input.patch: already in the package

gpui-pre-windows 0.3.14: does not match the patches
  0053-cjk-symbols-in-any-locale.patch: doesn't apply
```

None of it comes from this project: `git log v0.15.0..HEAD` over those four files is empty, and the
same check fails on v0.15.0 with nothing applied on top. The four patches describe a package that
differs from the `gpui-pre 0.3.14` crate the check downloads.

**It does not affect a build.** The patched source is vendored: `Cargo.toml` maps `gpui-pre` and
its siblings to `third_party/gpui-pre*` through `[patch.crates-io]`, and those directories hold
the patched code itself. The patch files are a record of how that code was made, applied only when
gpui is upgraded, never at build time. Nothing in the build reads them.

**What not to do.** Do not run `cargo xtask gpui-patches export` to silence it: that rewrites the
four patches, which are upstream's, and the next update from upstream brings the same drift back.
Leave them as they are, and mention the failure to upstream instead.
