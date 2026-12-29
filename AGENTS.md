# AGENTS.md

Agent guide for **skill-manager (`skm`)** — Unix-only Rust CLI managing a local Agent Skills library via profiles and symlinks.

- Specs & CLI contracts: `docs/SPEC.md`
- Architecture & module map: `docs/DESIGN.md`
- Release flow & downstream channels: `docs/DEPLOY.md`
- CI & script checks: `.github/workflows/pr-checks.yml`

## Invariants

- **`#![deny(unsafe_code)]`** — `#[allow(unsafe_code)]` only on `#[cfg(test)] mod test_support`.
- **Ownership:** Only remove/replace symlinks resolving inside the canonical store root; never touch foreign/project-bundled skills.
- **Symlink mutators:** All agent symlink mutations live in `src/sync/` (`reconcile_with_setup`, `unwire_all`). `sync` never pulls; `pack pull` never touches agent dirs.
- **Exclude blocks:** Managed git excludes live only in `info/exclude` (never `.gitignore`, `*`, or `git rm --cached`). Linked worktrees use keyed blocks (`# BEGIN skm-managed:<name>`).
- **Read-only inspection:** `doctor` and `search` open `index.db` read-only and must not create/mutate a missing `index.db`.
- **Security:** Redact URL userinfo in stored metadata/errors; enforce containment (`is_path_inside`, `safe_checkout_path`, `validate_checkout_rel`, `validate_git_ref`); use `util::atomic_write`; sanitize untrusted text (`progress::sanitize_text`, `tui::sanitize`).
- **Self-contained installer:** `scripts/install.sh` must inline `resolve_latest_github_release` identically to `scripts/lib/github-release.sh` (checked by PR Checks).
- **Completions:** After CLI changes, run `cargo run --locked --example generate-completions` (`completions/_skm` must start with `#compdef skm`).

## Testing

- Env-var mutations in unit tests must hold `test_support::lock_env()` / `EnvGuard`.
- Integration tests (`tests/*.rs`) use `tests/common/mod.rs` (`with_env`, `git`, `git_init`) for isolation.
- Guard symlink tests with `#[cfg(unix)]`.

## Before opening a PR or releasing

**Mandatory flow** (`docs/DEPLOY.md`): **branch → PR → wait for `PR Checks` to pass → merge to `master` → tag `vX.Y.Z`**.

- Never commit or push directly to `master`.
- Never create or push a release tag (`vX.Y.Z`) until the release PR passes **PR Checks** and merges into `master` (`release.yml` relies on this rather than re-running tests).
- Verify before pushing:

```bash
cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked
```
