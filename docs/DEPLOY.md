# Release & Deployment

`skm` releases directly from `master` via Git tags (`vX.Y.Z`). GitHub Actions builds binaries for macOS and Linux, publishes the GitHub Release, and downstream channels consume those artifacts.

| Workflow | Trigger | Behavior |
|----------|---------|----------|
| `.github/workflows/pr-checks.yml` | PR (non-docs) | Runs `clippy --locked`, `test --locked`, `bash -n`, `install.sh` / `check-update.sh` checks, `resolve_latest_github_release` parity diff, and `rustsec/audit-check`; `ubuntu-latest` also runs `fmt --check`, completions drift (`_skm`), and `shellcheck` |
| `.github/workflows/release.yml` | Tag `v*` or `workflow_dispatch` | On `v*` tags, `verify-tag` validates SemVer tag, `origin/master` ancestry, `Cargo.toml` version, and dated `CHANGELOG.md` entry; builds 4 targets with `--release --locked` and smoke-tests native binaries; publishes tarballs + `SHA256SUMS` (tags only — `workflow_dispatch` uploads artifacts without releasing) |

---

## Release flow (mandatory)

**branch → PR → wait for `PR Checks` → merge to `master` → tag `vX.Y.Z`**

> Do **not** commit or push directly to `master`, and do **not** tag a release before the PR has passed **PR Checks** and been merged into `master`. `release.yml` does not re-run the test suite — it trusts that **PR Checks** already passed on the merged PR.

1. **Create a branch** from `master`:
   ```bash
   git checkout master
   git pull --ff-only origin master
   git checkout -b release/v<X.Y.Z>
   ```
2. **Bump version consistently** across:
   - `Cargo.toml` (refresh `Cargo.lock` with `cargo check`)
   - `README.md` (pinned `install.sh` examples)
   - `docs/SPEC.md` and `docs/DESIGN.md` (header version + roadmap row)
   - `CHANGELOG.md` — add a dated entry matching `^## \[X\.Y\.Z\].* - YYYY-MM-DD$` (linked or plain Keep a Changelog header)
3. **Regenerate completions** if CLI flags or subcommands changed:
   ```bash
   cargo run --locked --example generate-completions
   ```
4. **Verify locally** before pushing the branch:
   ```bash
   cargo fmt --check
   cargo clippy --locked --all-targets -- -D warnings
   cargo test --locked
   bash -n scripts/install.sh scripts/check-update.sh scripts/lib/github-release.sh
   ```
5. **Open a PR targeting `master` and wait for `PR Checks` to pass** (`verify (ubuntu-latest)`, `verify (macos-latest)`, `audit`). Draft PRs skip CI until marked **Ready for review**. Do not merge or tag while checks are pending or failing. Poll at 60-second intervals (macOS runners can queue for several minutes):
   ```bash
   gh pr checks <pr-number> --watch --interval 60
   ```
6. **Merge the PR into `master`.**
7. **Tag and push only after merge:**
   ```bash
   git checkout master
   git pull --ff-only origin master
   git tag v<X.Y.Z>
   git push origin v<X.Y.Z>
   ```
   *(To dry-run builds without publishing, trigger **Actions → Release → Run workflow**.)*

---

## Downstream channels

- **Install & update scripts:** `scripts/install.sh` and `scripts/check-update.sh` read the latest GitHub Release automatically and verify downloads against `SHA256SUMS` — no repo edit required.
- **Homebrew (`isaryx/collection`):** After the GitHub Release finishes publishing, update the tap formula from `homebrew-collection`:
  ```bash
  bash scripts/update-skm-formula.sh <X.Y.Z>
  ```
  Commit and push `Formula/skm.rb`. Pass `<X.Y.Z>` without a leading `v` (the script prepends `TAG="v${VERSION}"`). Requires Bash 4+ for `declare -A`; on macOS install Homebrew bash (`brew install bash`) if only `/bin/bash` 3.2 is present.
- **Local binary (optional):** Install via `scripts/install.sh` or `install -m 755 target/release/skm ~/.local/bin/skm`.

---

## Notes

- **Tag rules:** `verify-tag` rejects tags that are not SemVer, are not ancestors of `origin/master`, disagree with `Cargo.toml`, or lack a dated `CHANGELOG.md` entry.
- **Release targets:** `macos-arm64`, `macos-x86_64`, `linux-arm64` (cross-compiled), and `linux-x86_64`. Artifacts expire after 7 days; permanent binaries live on the GitHub Release.
- **Keep `install.sh` self-contained:** When editing `resolve_latest_github_release` in `scripts/lib/github-release.sh`, update the inlined copy in `scripts/install.sh` in the same PR (enforced by PR Checks).
