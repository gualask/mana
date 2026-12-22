# Mana development — preparation of 15 November 2026, scope live streams on a rooted TV since 16 November

## Next steps

- [ ] Once rustc's `-Zllvm-target-feature` is stable, move the TV's ARM flags (`+vfp3,+neon,-soft-float`) to it from `-C target-feature`, in `.cargo/config.toml` and `dev/tv/opbench.py` — done when: the TV build no longer warns about unstable features, the package's checks pass and the app plays on the TV ([rust#157753](https://github.com/rust-lang/rust/issues/157753), the flag; [rust#162235](https://github.com/rust-lang/rust/issues/162235), the warning)

The desktop app is a beta, its screens doing what the TV's do; its packages come later.

## Open questions

None for now.
