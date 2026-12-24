# Sharding the test job

Not applied on this branch: it changes CI cost and the shape of the required checks, so it is a
decision for the maintainer. Today the `test` job is one runner and 851 s of `cargo nextest run`
(run `51567551793`).

`cargo-nextest` can split one workspace run into N shards that do not overlap:

```yaml
  test:
    name: test (${{ matrix.shard }}/3)
    needs: changes
    if: needs.changes.outputs.code == 'true'
    runs-on: windows-latest
    strategy:
      fail-fast: false
      matrix:
        shard: [1, 2, 3]
    env:
      CARGO_PROFILE_DEV_DEBUG: line-tables-only
      CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER: rust-lld
      RUSTC_WRAPPER: sccache
      SCCACHE_GHA_ENABLED: "true"
    steps:
      # checkout, rust-cache, sccache-action and the nextest install as today
      - name: test
        run: cargo nextest run --locked --workspace --profile ci --partition count:${{ matrix.shard }}/3
```

What to watch:

- `count:N/M` splits by test count; `hash:N/M` splits by name, which is stable when tests are added.
  Use `hash` if a re-run of one shard should always run the same tests.
- The JUnit report path in `.config/nextest.toml` is one file per shard; give each shard its own
  artifact name or the uploads overwrite each other.
- Each shard builds the test binaries it needs, so three shards on a cold cache cost more runner
  minutes in total than one. sccache makes that mostly free after the first run.
- A required check that becomes a matrix needs the aggregate job name, or branch protection will wait
  on a name that no longer exists.

Cheaper alternative if the wall clock is not the problem: leave one job and only shard on
`workflow_dispatch` or on a nightly, so pull requests stay cheap.
