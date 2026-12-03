## What and why

<!-- What does this change, and why? Link the issue it closes, if any. -->

## How I tested it

<!-- Commands you ran, and the system they ran on. Mention if you could not run something (for example the integration tests). -->

## Checklist

- [ ] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass
- [ ] `pnpm -C app lint`, `pnpm -C app check` and `pnpm -C app test` pass
- [ ] Tests added or updated (a bug fix has a test that fails without it)
- [ ] Tests only write to temporary folders (nothing in `/Applications`, the real store or `~/.local/bin`)
- [ ] No personal data: no certificate names, e-mails, team ids or absolute paths of my machine
- [ ] `CHANGELOG.md` updated under "Unreleased" (for user-visible changes)
- [ ] Docs updated (README, `docs/`) if behavior changed
- [ ] `README.pt-BR.md` updated together with `README.md` (if the README changed)
