# AGENTS.md

Agent guide for **skill-manager (`skm`)** — a Unix-only Rust CLI managing a canonical local library of Agent Skills via profiles and symlinks.

## Quick facts

- Rust 2021 single crate (`src/lib.rs` + thin `src/main.rs` binary `skm`), sync I/O only
- `#![deny(unsafe_code)]` (`#[allow(unsafe_code)]` only on `#[cfg(test)] mod test_support`)
- Supported platforms: macOS and Linux (symlink-based; Windows not supported yet)
- Store metadata lives only under `$STORE/.skm/`; project config is `./.skm.toml` (`~/.skm.toml` with `--user`)
- Authoritative specs: `docs/SPEC.md` (CLI behavior & contracts) and `docs/DESIGN.md` (architecture)

## Commands

```bash
cargo build
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --check
cargo run --locked --example generate-completions   # writes completions/{skm.bash,skm.fish,_skm}
```

Shell scripts (also checked in CI):

```bash
bash -n scripts/install.sh scripts/check-update.sh scripts/lib/github-release.sh
bash scripts/install.sh --dry-run --version <version>
bash scripts/check-update.sh --json --current <version> --latest <version>
```

## Code map

| Area | Location |
|------|----------|
| Entry & error mapping | `src/main.rs`, `src/lib.rs`, `src/error.rs` |
| CLI & help | `src/cli/` (`mod.rs`, `help.rs`, `output.rs`, one module per command) |
| Config & setup | `src/config.rs`, `src/config/app.rs`, `src/setup.rs` |
| Store & packs | `src/store/` (`pool.rs`, `profiles.rs`, `extends.rs`, `skills.rs`, `validate.rs`), `src/store/packs/` |
| Git remotes & browse | `src/store/remote/` (`url.rs`, `paths.rs`, `discover.rs`, `git.rs`, `register.rs`, `update.rs`, `pin.rs`, `link.rs`, `meta.rs`, `registry.rs`, `skills_sh.rs`) |
| Index (SQLite cache) | `src/db/` (`mod.rs`, `schema.sql`) |
| Resolution & sync | `src/resolver/mod.rs` (I/O-free), `src/sync/` (`mod.rs`, `links.rs`, `exclude.rs`) |
| Health checks | `src/doctor/` (`mod.rs`, `checks.rs`) |
| Agents & TUI | `src/adapters/mod.rs`, `src/tui/` (`mod.rs`, `multi_select.rs`) |
| Utilities & tests | `src/util/` (`mod.rs`, `skill_id.rs`, `skill_spec.rs`), `src/progress.rs`, `src/color.rs`, `src/test_support.rs`, `tests/` |
| Packaging & CI | `scripts/`, `examples/generate-completions.rs`, `completions/`, `.github/workflows/{pr-checks,release}.yml` |

## Invariants

- **Ownership:** `skm` only removes or replaces symlinks whose targets resolve inside the canonical store root. Never delete or overwrite foreign/project-bundled skills.
- **Symlink mutators:** All agent symlink mutations live in `src/sync/` (`reconcile_with_setup` for sync/profiles; `unwire_all` for `destroy` and dropped agents in `use_agents`). `sync` never runs `git pull`; `pack pull` never touches agent directories.
- **Exclude blocks:** Managed git excludes live only in `info/exclude` (never `.gitignore`, never `*`, never `git rm --cached`). Linked worktrees use keyed blocks (`# BEGIN skm-managed:<name>`).
- **Read-only inspection:** `doctor` and `search` open `index.db` read-only and must not create or mutate a missing `index.db`.
- **Security:** Redact URL userinfo in stored metadata and errors; enforce path containment (`is_path_inside`, `safe_checkout_path`, `validate_checkout_rel`, `validate_git_ref`); write configs/meta atomically (`util::atomic_write`); sanitize untrusted text via `progress::sanitize_text` / `tui::sanitize`.
- **Self-contained installer:** `scripts/install.sh` must inline `resolve_latest_github_release` identically to `scripts/lib/github-release.sh` so `curl | bash` works without sibling files (checked by PR Checks).
- **CLI contracts:**
  - Data on stdout; progress, warnings, and errors on stderr.
  - Exit codes: `0` success, `1` runtime/health/`*NotFound`, `2` usage/validation/resolve/reference conflict.
  - `--json`: `status`, `ls`, `search` (`{ "results": [...] }`), `skill ls`, `skill validate`, `doctor`, `pack ls`.
  - `--dry-run`: `sync`, `pack pull`, `pack rm`, `add-profile`, `remove-profile`, `skill rm`, `destroy`.
- **Completions:** After changing CLI flags/subcommands, re-run `cargo run --example generate-completions` (`completions/_skm` must begin with `#compdef skm`).

## Testing

- Unit tests live in `#[cfg(test)]` modules; env-var mutations must hold `test_support::lock_env()` / `EnvGuard`.
- Integration tests live in `tests/*.rs` using `tests/common/mod.rs` (`with_env`, `git`, `git_init`) to isolate `HOME`, `XDG_CONFIG_HOME`, `SKM_STORE`, and git config.
- Guard symlink tests with `#[cfg(unix)]`.

## Before opening a PR or releasing

**Mandatory flow** (details in `docs/DEPLOY.md`): **branch → PR → wait for `PR Checks` to pass → merge to `master` → tag `vX.Y.Z`**.

- Never commit or push directly to `master`.
- Never create or push a release tag (`vX.Y.Z`) until the release PR has passed **PR Checks** on GitHub and been merged into `master` (`release.yml` relies on this flow rather than re-running tests).
- Before opening a PR or releasing, run:

```bash
cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked
```
