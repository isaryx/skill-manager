# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.9.2](https://github.com/isaryx/skill-manager/releases/tag/v0.9.2) - 2026-12-29

### Changed

- **`AGENTS.md` and `docs/DEPLOY.md`** — documented the mandatory PR-first release flow (`branch → PR → wait for PR Checks → merge to master → tag vX.Y.Z`) and trimmed `AGENTS.md` to essential guardrails and external links (~50% smaller).

## [0.9.1](https://github.com/isaryx/skill-manager/releases/tag/v0.9.1) - 2026-12-29

### Added

- **`AGENTS.md` and `docs/DEPLOY.md`** — concise agent guide and release/deployment checklist (linked from `README.md`), including downstream Homebrew tap instructions.

### Changed

- **GitHub workflows** — renamed `ci.yml` (`CI`) to `pr-checks.yml` (`PR Checks`) with `verify (<os>)` job naming; added `concurrency` and `timeout-minutes` across `pr-checks.yml` and `release.yml`; upgraded `actions/checkout@v6`, `actions/upload-artifact@v6` (7-day retention), and `actions/download-artifact@v7`; hardened `verify-tag` with SemVer, `origin/master` ancestry, and dated `CHANGELOG.md` checks; passed dynamic matrix values through `env:`; and added a `$GITHUB_STEP_SUMMARY` checksum block on release publish.

### Fixed

- **macOS CI `shellcheck` failure** — ran `shellcheck` only on the Linux runner where it is installed (`bash -n`, parity diff, `install.sh`, and `check-update.sh` checks continue on both OSes).
- **`check-update.sh` CI `SIGPIPE` flake** — captured JSON output to `/tmp/check-update-current.json` before running `grep -q` under `pipefail`.

## [0.9.0](https://github.com/isaryx/skill-manager/releases/tag/v0.9.0) - 2026-12-29

### Added

- **`skm init --user`** — initializes user-level `~/.skm.toml` and validates user-level agent skills directories.
- **`skm freeze`** — writes a reproducible `skm.lock` (or stdout with `--output -`) capturing target agents, active profiles, resolved skill IDs, and remote pack URLs, pins, commits, and `skills_root`.
- **`skm pack rm --dry-run`** — previews pack removal (skill count, checkout path, referencing profiles) without modifying disk.
- **Cross-device `pack import --move` (`EXDEV`)** — falls back to copy + delete when `fs::rename` crosses filesystems.
- **TOML version validation** — rejects unsupported `version` values in `SetupFile`, `AppConfig`, `PackRegistration`, and `DisabledSkillsFile`.

### Changed (breaking)

- **`skm search --json`** — wrapped results in an object envelope (`{ "results": [...] }`) for consistency with `ls`, `pack ls`, `status`, and `doctor`.
- **Exit codes aligned by error class** — `*NotFound` variants (including `PackNotFound`) exit `1`; validation/usage/reference-conflict errors (`InvalidSetup`, `InvalidAppConfig`, `InvalidProfile`, `ActiveProfileRemoval`, `ExtendedProfileRemoval`, `PackReferencedByProfiles`) exit `2`.
- **`skm pack add` duplicate URLs** — conflicting `--pack` or `--pin` flags on an already-registered remote URL now fail (exit `2`) instead of being silently ignored.
- **Agent commands stderr consistency** — `use-agents`, `add-agent`, and `remove-agent` now report `target agents:` on stderr via `progress::step`.

### Changed

- **Scoped remote sync metadata** — `sync` now calls `record_active_remote_skill_syncs`, updating per-skill remote sync metadata only for remote packs referenced by active placements.
- **SQLite index schema** — dropped unused `skills.kind` and `skills.sha` columns from `src/db/schema.sql` and queries (remains compatible with existing `index.db` tables).
- **Module boundaries & CI** — moved `PackJson` into `src/cli/output.rs`, moved `pack add` stdout printing out of `store/remote/register.rs` into `cli/pack.rs`, reused `resolve_link_target` in `doctor/checks.rs`, ran `verify-tag` once in `release.yml`, and added a `resolve_latest_github_release` drift check in `ci.yml`.
- **Dependencies** — replaced `serde_yaml` (`0.9`) with `serde-saphyr` (`3`), replaced `chrono` with `jiff` (`0.2`), bumped `rusqlite` (`0.40` → `0.41`), removed unused `assert_fs` dev-dependency and redundant `package.homepage`, and refreshed transitive crates in `Cargo.lock` (`rustls`, `rustls-webpki`, `webpki-roots`, `rustix`, `serde_json`, `url`, `libsqlite3-sys`).
- **Read-only inspection** — `skm doctor`, `skm search`, and `validate_initialized_store` open `index.db` read-only (`open_index_readonly` with 5s `busy_timeout`) and no longer recreate a missing `index.db`; `search` skips profile flattening when no rows match.
- **Performance & cleanup** — cached `git_available()` via `OnceLock`, eliminated duplicate `read_skill_meta` reads in remote sync, skipped `.git` and tracked symlink canonical targets in skill discovery, cached bundle meta in `rebuild_from_store`, shared pre-discovered `skill_ids` / `disabled` across `refresh_store_index` and `doctor`, reused `collect_repo_library_links` in `check_remotes`, stopped mutating global `RUST_LOG` in `init_logging`, deduplicated `set_repo_pin`/`clear_repo_pin` and `move_meta_with_alias`, removed unused helpers and duplicate `serde_json` dev-dependency.
- **Tests** — added shared `src/test_support.rs` env guard lock, isolated command/git test helpers (reused `common::git` in `tests/remote.rs`), `#[cfg(unix)]` guards on symlink tests, tightened JSON/behavior assertions, and regression coverage across unit and integration tests.

### Security

- **Remote URL, ref, and path hardening** — stricter GitHub `owner`/`repo` and `resolve_url` validation, URL userinfo redaction across stored registry/meta (`pack add` and `pack pull`) and errors, strict `validate_git_ref` checks with `--` separators, `GIT_TERMINAL_PROMPT=0`, `-c protocol.ext.allow=never`, `GIT_ALLOW_PROTOCOL=https:http:ssh:git:file`, `validate_checkout_rel`/`safe_checkout_path` containment checks (using `paths_equal`), and uniquely staged atomic clones that preserve pre-existing checkouts on failure.
- **Store, sync, and symlink containment** — fail-closed ancestor canonicalization for dangling store-owned symlinks, `ensure_no_symlinks` on `TransferMode::Move`, symlink-only cleanup for remote library links, bounded symlink discovery, and strict `is_path_inside` / `validate_store_skill_id` checks.
- **Atomic file writes & terminal sanitization** — hardened `atomic_write` (unique temp file, `sync_all`, permission preservation, cleanup on error), `.https_only(true)` for `ureq` requests in `pack browse`, and control-character sanitization via `progress::sanitize_text` across human CLI/error/doctor output.
- **Install & update scripts** — inlined `resolve_latest_github_release` in `scripts/install.sh` (fixes piped `curl | bash` under `set -euo pipefail`), enforced `--proto '=https' --tlsv1.2`, validated redirects/version/checksum/non-symlink binary, scoped tarball extraction, strict SemVer prerelease comparison, and full control-character JSON escaping in `scripts/check-update.sh`.
- **CI workflows** — restricted default `permissions: contents: read` in `ci.yml` and `release.yml`, added `macos-latest` matrix, `--locked --all-targets` clippy, completions drift & `#compdef skm` check, piped install dry-run check, tag-vs-`Cargo.toml` check, and tag-gated release publishing with `contents: write`.

### Fixed

- **`skm doctor` on remote packs** — checks skill bundle boundaries against `store_root` (`is_skill_bundle_in`), preventing false `skill.missing_skill_md` diagnostics on symlinked remote packs; reports corrupt `.skm.toml` as `config.invalid` and isolates per-profile/per-remote errors.
- **Local pack counts and renames** — added `collect_pack_skill_ids` so `pack ls` and pack rename count real skill directories for local packs and symlinks only for remote packs, and keep `disabled.toml` updated on rename/remove.
- **Zsh completions** — fixed `examples/generate-completions.rs` passing `"_skm"` instead of `"skm"` to `clap_complete::generate_to(Zsh, ...)`; replaced broken `completions/__skm` with `completions/_skm` (`#compdef skm`).
- **`SKM_STORE` & `init --force`** — removed `env = "SKM_STORE"` from the clap `--store` flag so `SKM_STORE=... skm init` no longer overwrites `~/.config/skm/config.toml`; `init --force` now uses `read_setup_raw` to preserve fields and avoids double-inspecting the store; `try_read_app_config` propagates corruption/IO errors instead of silently falling back.
- **`skill rm`, `rename_pack`, and `use-profiles`** — `skill rm` removes on disk before stripping profile refs, cleans up orphaned `.skm/packs/<name>.toml` for local pack roots, and warns on remote-pack symlinks; `rename_pack` rolls back profiles, disabled IDs, pack registry, meta, symlinks, and local dirs on failure and prunes empty `.skm/meta/<old>/`; `use-profiles` propagates non-cancel `MultiSelect::interact()` errors.
- **Skill spec & `sync --dry-run`** — `check_skill_specs` no longer hard-fails on name/directory mismatch when `strict == false` and parses `SKILL.md` once on renamed imports; `sync --dry-run` exclude preview matches real containment checks; handled bare `SKILL.md`, CRLF, UTF-8 BOM, full-line `---`, char-count limits, and digit-leading names; fixed `hash_directory` to skip `.git/`, propagate walk errors, and stream length-delimited input.
- **Remote URLs, `pack show`, and `skills.sh`** — fixed `github_owner_repo` for userinfo/`ssh://`, `name_from_url` query/fragment stripping, and uppercase schemes in `normalize_url`; cleaned stale bundle meta when a remote has no skills root; expanded & sanitized `pack show` (`pin`, `skills_root`, `last_pull_error`, `updated_at`); fixed `format_installs`, shared `ureq::Agent`, preserved API fallback errors, and fixed missing-`</a>` scoping in `skills_sh`.
- **Linked worktrees, doctor hints, CLI, and TUI** — keyed worktree exclude blocks (`# BEGIN skm-managed:<name>`), shell-quoted paths in `link.tracked` hints, kept `destroy` quiet when `active` is empty, preserved `pack ls` JSON compactness and UTF-8-safe commit truncation, checked stdin+stderr TTY for `pack browse`, and improved TUI styling/error propagation/filtering.
- **Docs** — updated `README.md`, `docs/SPEC.md`, `docs/DESIGN.md`, and `guides/cli-guidelines.md` to match `0.9.0` (including missing doctor codes, `destroy`/`skill validate` behavior, linked-worktree keyed blocks, `pack add`/`pull` behavior, `select_command_setup` callers, and self-contained installer note).

## [0.7.3](https://github.com/isaryx/skill-manager/releases/tag/v0.7.3) - 2026-12-10

### Added

- **`antigravity` agent adapter** — supports Antigravity 2.0 in `skm init`, `skm sync`, `skm use`, `skm destroy`, and shell completions (`.agents/skills` for projects, `~/.gemini/config/skills` with `--user`).

## [0.7.2](https://github.com/isaryx/skill-manager/releases/tag/v0.7.2) - 2026-12-10

### Security

- Updated transitive **`rustls`** dependency from `0.23.43` to `0.23.48` in `Cargo.lock` (resolves `GHSA-c8m5-c952-6cm4`, `GHSA-w44r-93j7-qv28`, and `GHSA-h2v8-394m-p7vv`).

## [0.7.1](https://github.com/isaryx/skill-manager/releases/tag/v0.7.1) - 2026-09-14

### Changed

- **`.skm.toml`**, profile files, and app config — written atomically so a crash mid-save is less likely to leave truncated config.

### Fixed

- **`skm pack pull`** with a branch or tag pin — fails when the checkout cannot fast-forward, instead of reporting success on a stale tree.
- **`skm pack pull`** — when skill links or metadata cannot be refreshed after a successful git pull, records the failure in the pack registry and leaves the skill index unchanged.
- **Remote pack registration** — rejects skill directories whose paths escape the git checkout via symlinks (could previously wire agents to paths outside the store).
- **Profile sync** — skills whose store paths escape the library are skipped as conflicts instead of linking outside the store; **`skm doctor`** reports them as `skill.symlink_in_tree`.
- **Skill index rebuild** — crash or I/O failure mid-rebuild no longer leaves an empty search index.
- **`--json` output** — piping JSON to a tool that closes early (e.g. `head`) no longer prints a spurious I/O error on stderr.

## [0.7.0](https://github.com/isaryx/skill-manager/releases/tag/v0.7.0) - 2026-09-14

### Removed (breaking)

- **`skm import`**, **`skm repo`**, and **`skm update`** — use **`skm pack`** instead (`pack import`, `pack add`, `pack pull`, `pack pin`, `pack browse`, `pack ls`, `pack show`, `pack rename`, `pack rm`).
- **`skm sync --no-pull`** — `sync` never pulls remote packs. Run **`skm pack pull`** first when upstream skills may have changed.
- **`.skm/repos/<name>.toml`** — remote and local collections register in **`.skm/packs/<name>.toml`** (`kind = local|remote`).
- **`remote.referenced_by_profiles` error code** — use **`pack.referenced_by_profiles`** when `--json` reports a pack removal blocked by profiles.

### Added

- **`skm pack`** — one namespace for local imports and remote git collections.
- **Local pack imports** — importing a skill tree creates a pack named after the source directory; **`--pack`** overrides. **`--as`** names a single skill only (not a tree).

### Changed

- **`skm pack import`** — copies into the store by default; pass **`--move`** to remove the original (**`--copy`** stays explicit).
- **`skm pack import github:…`** — no longer registers remotes; use **`skm pack add`** instead.
- **`skm pack add`** — **`--pack`** sets the library prefix (replaces **`repo add --name`**).
- **`skm sync`**, **`add-profile`**, **`remove-profile`**, and **`use-profiles`** — reconcile agent symlinks only; they do not run **`git pull`**. Update remotes with **`skm pack pull`**, then sync or change profiles.
- **Remote checkout path** — **`.skm/remotes/<owner>/<repo>/`** for GitHub URLs (stable fallbacks for other hosts).
- **`RUST_LOG`** — if already set in the environment, **`skm`** no longer overwrites it when enabling **`--verbose`**.

### Fixed

- **`pack ls --json`** — library link errors fail the command instead of reporting **`skill_count: 0`**.
- **`pack pull`** and **`pack pin`** — reject local pack names with a clear usage error.

## [0.6.0](https://github.com/isaryx/skill-manager/releases/tag/v0.6.0) - 2026-09-07

### Removed (breaking)

- **Legacy setup config formats** — `placement.agent = "…"` (use `agents = ["…"]`), `[profile].active = "work"` (use `active = ["work"]`), and the `codex` agent id (use `generic`). Setups still on the old shapes must be updated before upgrading.

### Changed

- **Docs** — [SPEC.md](docs/SPEC.md) and [DESIGN.md](docs/DESIGN.md) no longer describe the removed shims.

## [0.5.1](https://github.com/isaryx/skill-manager/releases/tag/v0.5.1) - 2026-09-07

Remote repo lifecycle, skills.sh browse, per-skill sync tracking, and structured CLI messaging.

### Added

- **`skm repo rm <name>`** — remove a registered remote (checkout, registry, library symlinks, bundle meta). Refuses when profiles reference skills under the repo unless `--force`; TTY confirm by default.
- **`skm repo pin <name> [ref]`** — pin a remote to a branch, tag, or commit; `skm repo pin <name> --clear` tracks the default branch again. `skm repo add --pin` sets the initial pin.
- **`skm import github:owner/repo`** — shorthand for `skm repo add` (no `--copy` / `--move`).
- **Non-GitHub git hosts** — any HTTPS/SSH URL that `git clone` accepts (e.g. GitLab) works; `owner/repo` shorthand remains GitHub-only.
- **Per-skill remote sync meta** — `commit` and `synced_at` in `.skm/meta/<repo>/<skill>.toml`, updated on `update` and `sync`. Doctor reports `remote.stale` when checkout content has moved on.
- **`skm repo browse`** — interactive skills.sh leaderboard (JSON API with HTML fallback); filter and multi-select repos to register via `repo add`.
- **Stable error codes** — every fatal `SkmError` has a machine-readable `code` (dot notation, same style as `doctor` issue codes). With `--json`, failures emit one JSON envelope on stderr: `{ ok, error: { code, message, retryable, operation? } }`. Branch on `error.code`, not `error.message`.

### Changed

- Docs consolidated into [SPEC.md](docs/SPEC.md) and [DESIGN.md](docs/DESIGN.md); removed `SPEC-REMOTE.md` and `SPEC-AGENTS.md`.
- **User-facing messages** — unified stderr prefixes (`error:`, `warning:`, indented progress via `progress::step`). Remote/git warnings and no-op messages (`active profiles unchanged`, `target agents unchanged`) use the same helpers instead of ad-hoc `eprintln!`.

### Fixed

- `repo pin --clear` checks out the default branch and refreshes library symlinks (not just registry metadata).
- `repo rm --force` removes skills under the repo from affected profiles so doctor does not leave `profile.missing_ref` warnings.
- `repo pin` rejects `--clear` together with a ref argument.
- `import github:…` rejects `--as` (use `skm repo add --name`).

## [0.5.0](https://github.com/isaryx/skill-manager/releases/tag/v0.5.0) - 2026-09-07

Remote GitHub skill repositories: register upstream repos, symlink skills into the library, and pull updates on `skm update` / `skm sync`.

### Added

- **`skm repo add <ref>`** — clone a GitHub repo (or local path / `file://` URL) into the store, discover skills under standard paths, and symlink them into the library (`owner/repo` shorthand supported). `--name` sets the registry prefix; `--strict` fails on invalid `SKILL.md`.
- **`skm repo ls [--json]`** — list registered remotes with URL, commit, and skill count.
- **`skm update [name]`** — pull registered remotes and refresh library symlinks without changing agent wiring. Supports `--dry-run`.
- **`skm sync --no-pull`** — skip the remote pull phase before reconcile (offline / pinned workflow).
- **Remote pull before sync** — `sync`, `add-profile`, and `remove-profile` pull remotes first (warn and continue on per-repo failure).
- **`skm doctor`** — reports `remote.checkout_missing`, `remote.pull_failed`, `remote.library_broken`, and `remote.no_skills`.
- **`status --json`** — linked skills include `source_type` from store meta.

### Fixed

- Profile commands (`add-profile`, `remove-profile`, `use-profiles`) pull remotes before reconcile, matching `sync`.
- `update` / pull refresh removes stale library symlinks when upstream drops skills or checkout content is missing locally.
- `repo ls` skill counts and `doctor` `remote.library_broken` use checkout/library symlink scans instead of store skill discovery (avoids stale symlinks slipping through).
- `skm skill validate` accepts a store skill id (e.g. `myskills/deploy`) when the path is not found in the current directory.
- `repo add` rolls back the checkout when skill validation fails after clone.
- Git clone failures for missing or private repos report a clearer message than raw `git` auth errors.

## [0.4.1](https://github.com/isaryx/skill-manager/releases/tag/v0.4.1) - 2026-09-07

Bug fixes for import validation, search, doctor, and status.

### Fixed

- **`skm import`** — fails when `name` in `SKILL.md` does not match the source directory (or `--as` target when renaming); no longer warns and imports under a different store id.
- **`skm search`** — skips profiles with broken `extends` graphs instead of failing the whole command.
- **`skm doctor`** — reports `config.active_profile_not_found` when `[profile].active` names a missing profile.
- **`skm status`** — clearer `profile not found` error suggesting `skm profile ls`.

## [0.4.0](https://github.com/isaryx/skill-manager/releases/tag/v0.4.0) - 2026-09-07

Search, validation, repo-qualified imports, and release install/update scripts.

### Added

- **`skm search <terms...>`** — case-insensitive AND search of indexed skill IDs and `SKILL.md` descriptions; shows enabled state and profile membership. `--json` emits full descriptions for scripts. Index updates on `scan` / `import` / `sync`.
- **`skm skill validate <path>`** — check `SKILL.md` frontmatter against the Agent Skills spec; supports `--json` (exit 0 valid, 1 invalid).
- **`--strict` on `import` and `sync`** — fail instead of warn when frontmatter is invalid.
- **`--repo` on `skm import`** — store skills under a repo-qualified id (e.g. `agent-skills/deploy`) with `repo_name` in meta; `source_type` stays `local` until git remote import lands.
- **`status --json`** — linked skills include `store_id` (qualified store path) alongside the flat placement `name`.
- **`skm doctor`** — reports `profile.resolve_conflict` when active profiles cannot resolve a shared placement name, and `profile.disambiguated_placement` when leaf-name collisions are wired as `repo__leaf`.
- **Install script** — `scripts/install.sh` detects OS/arch, downloads the matching GitHub release binary, verifies `SHA256SUMS` by default, and installs to a configurable path (`--install-dir` / `SKM_INSTALL_DIR`). Resolves the latest release via `gh` when available, otherwise curl.
- **Update check script** — `scripts/check-update.sh` compares the running `skm` to the latest GitHub release, prints upgrade hints, and exits **1** when an update is available (`--json` for scripts). Shares release resolution with the install script in `scripts/lib/github-release.sh`.

### Changed

- Index rebuild now records `description` and `enabled` so disabled skills remain searchable.
- **`skm search`** — profile membership includes skills inherited through `extends`; prints a stderr hint when nothing matches (reminder to run `skm scan` after editing `SKILL.md` on disk).
- **`skm ls`** — human output labels the skill store path at the top so listings are clearly global, not project-local.
- **`skm status`** — human output shows the qualified store id in parentheses when it differs from the flat placement name.
- **`skm init` / `skm use-agents`** — agent picker pre-checks agents whose skills directory already exists in the project root (`--user`: under `$HOME`).

## [0.3.3](https://github.com/isaryx/skill-manager/releases/tag/v0.3.3) - 2026-09-03

CLI refactor: multi-active profiles and split agent/profile commands for interactive vs scripting.

### Changed

- **`skm use-agents`** replaces **`skm setup-agents`** / **`skm switch-agent`**; use **`skm add-agent`** / **`skm remove-agent`** for scripting.
- **`skm use-profiles`** is interactive-only; use **`skm add-profile`** / **`skm remove-profile`** for scripting.
- **`skm use-profile`** removed (no alias).
- **Active profiles** are stored as a list in `.skm.toml` (`active = ["work"]`); legacy `active = "work"` is still read. Skills from all active profiles are merged when wiring links.
- **`skm status --json`** reports `profiles` (array) instead of `profile`.
- **`add-profile`**, **`remove-profile`**, **`add-agent`**, and **`remove-agent`** are no-ops with a message when the target is already in (or not in) the set.
- **`remove-agent`** on the last target agent fails before making changes.
## [0.3.2](https://github.com/isaryx/skill-manager/releases/tag/v0.3.2) - 2026-09-03

Project commands require `./.skm.toml` by default, and root help groups commands by project vs store.

### Changed

- `skm sync`, `skm use-profile`, and `skm setup-agents` require `./.skm.toml` in the current directory (same as `skm status`); use `--user` / `-u` for `~/.skm.toml`.
- Root `--help` groups commands under `PROJECT COMMANDS` and `STORE COMMANDS`.



## [0.3.1](https://github.com/isaryx/skill-manager/releases/tag/v0.3.1) - 2026-09-01

Prune safety, missing-home error, and a cheaper disabled-list read on index rebuild.

### Changed

- Index rebuild and meta adoption read the disabled-skill list once per pass instead of once per skill.



### Fixed

- Unwiring no longer deletes empty directories inside a project or hand-installed skill (`SKILL.md`).
- A missing home directory is an error instead of treating `/` as `$HOME`.



## [0.3.0](https://github.com/isaryx/skill-manager/releases/tag/v0.3.0) - 2026-09-01

Multiple target agents per setup, profile inheritance, local git excludes, and `skm destroy`.

### Changed

- **Multiple target agents per config (breaking)** — `[placement]` now takes a list:
`agents = ["claude-code", "cursor"]`. Every listed agent gets its own symlinks, so one profile
can serve several tools at once. Setups written with the old single `agent = "…"` are still
read, and rewritten as a list the next time skm writes the file. `--agent` on `skm init` is
repeatable and comma-separated (`--agent claude-code,cursor`); repeats and ids that resolve to
the same directory (`codex` and `generic`) are collapsed, so no directory is placed into twice.
- `skm switch-agent` **is now** `skm setup-agents` (the old name remains as an alias). Without
`--agent` it opens the same full-screen checkbox list as `skm init`, pre-checked with the
current agents. Agents added to the set get skills synced into their directory (TTY prompt;
auto off-TTY when a profile is active); agents removed from it have their store-owned links
unwired, and the managed git exclude block is rebuilt from the links still on disk. Dropping
agents alone no longer triggers a sync, and reordering the same set is treated as unchanged.
- `skm status` heads its output with `Target agents:` and one line per agent. With more than
one agent, **Linked** and **Conflicts** are grouped under a per-agent heading, since a name can
be conflicted in one agent's directory and linked in another's.
- `--json` **(breaking)** — `status` now reports
`{ agents: [{ agent, skills_path, skills, conflicts }], profile }` instead of a single flat
agent, and `doctor` reports `agents: [...]` in place of `agent`. Doctor issues raised against
one agent's skills directory carry that agent in a new `agent` field.
- `skm doctor` reports `config.unknown_agent` once per unknown agent, and the new
`config.no_agents` error when the list is empty.
- `skm profile setup` **and** `skm skill setup` — replaced the inline `dialoguer` multi-select
with a full-screen picker on the alternate screen: `/` search filter, `[x]` checkboxes, a
bottom hint bar, arrow **and** vim (`k`/`j`, `g`/`G`) navigation, `a` to toggle every matching
row, and paging. The filter is a case-insensitive AND over whitespace-separated terms and never
disturbs the selection. A status line reports the selection, the list size (`27 items`, or
`12 of 27 match` while filtering) and `↑n` / `↓n` for rows off screen. `q` / `Esc` / `Ctrl-C`
cancel without writing, and restore the terminal.
- `profile setup` now titles the list with the profile name
- `skm init` refuses an existing `./.skm.toml` before the agent picker or store work. The
error points at `skm setup-agents` and `skm use-profile`. `--force` still overwrites.
- `skm use-profile` accepts an optional profile name. Without one, a TTY opens a simple
single-select list of available profiles, marking and defaulting to the active profile.



### Added

- `skm destroy` — tear down this project's `./.skm.toml`: confirm on a TTY (`--force`
off-TTY), unwire store-owned skill links in every known project agent directory (not only
agents listed in the file), remove the managed git exclude block, then delete the setup file.
The skill store, profiles, and foreign skills are not touched. `--dry-run` previews without
writing. A missing `[profile].active` (or a name with no profile in the store) prints
`warning: profile not found`.
- **Local Git excludes for linked skills** — project syncs maintain a clone-local managed block in
`.git/info/exclude`, preventing store-owned symlinks from being committed without changing the
project `.gitignore`. Enabled by default; set `[placement].ignore_links = false` to opt out.
When the exclude actually changes, `sync` / `use-profile` / `setup-agents` log
`updating local git exclude`. Patterns are anchored to the worktree root, so they never match a
same-named path elsewhere in the repo. If the managed block has been edited into something skm
cannot parse, it is left alone with a warning and reconcile continues — the links still get
wired. `skm doctor` reports already tracked links as `link.tracked`.
- `skm profile extend <profile>` — pick which profiles a profile inherits skills from, in the
same full-screen picker. Creates the profile if it does not exist, like `setup`. `extends` is a
live reference: the skill list is flattened at sync time, so editing a base profile updates
everything extending it. Own skills come first, then
inherited depth-first, deduplicated by ID. A profile whose skills all come from `extends` is
valid. Cycles, chains deeper than 8, self-extension and duplicate entries are rejected both when
written and when resolved; the picker never offers a profile that would close a cycle, and a
selection that would break the graph is rejected before anything is written.
`skm profile rm` now refuses while another profile extends the target, and `skm doctor` reports
a broken graph as `profile.extend_broken`
- `skm profile show` — marks inherited skills as `git (from base)`, combining with the
disabled marker as `git (from base, disabled)`
- `skm profile show <profile> --tree` — prints the extend graph instead of the flat list, so
the *path* a skill arrived by is visible, not just its origin. `(*)` marks a profile subtree or
skill already accounted for above, and the resolved count is reported alongside how many of
those are disabled and therefore not wired. Unlike the flat listing it renders a broken graph,
marking each `(cycle)`, `(not found)` or `(too deep)` in place before exiting with the same code
the flat listing would
- `src/tui/` — reusable full-screen widgets. `tui::MultiSelect` backs both setup commands and is
the intended base for future pickers (see [docs/DESIGN.md](docs/DESIGN.md)). Text it draws is
stripped of control characters, so a skill name cannot emit terminal escapes; the IDs written
back to the profile are unchanged



### Fixed

- A `--user` sync from a git project no longer deletes that project's managed exclude block.
Empty patterns still remove the block when `ignore_links = false`; they no longer mean "this
command had no in-worktree targets".
- `skm setup-agents` writes the new agent list before unwiring dropped directories, so a failed
config write cannot resurrect those links on the next sync. A failed sync still leaves the
previous list in place.



## [0.2.2](https://github.com/isaryx/skill-manager/releases/tag/v0.2.2) - 2026-08-31

Engineer-oriented CLI help, and drop the `skm add` alias.

### Removed

- `skm add` — use `skm import`



### Changed

- `skm -h` **/** `--help` — store, profiles, and symlink model; examples; automation (`SKM_STORE`, `--json` stdout vs stderr, `--dry-run`, exit codes); docs URL
- `skm status --help` — read-only; Linked vs Conflicts (non-skm name clash); requires `./.skm.toml` unless `--user`; missing or broken links are `skm doctor`
- `--agent` **values** — skills directory per agent, including Copilot project vs `--user`
- **README** — store wording, scripting/CI, Copilot user path
- Completions regenerated from clap



## [0.2.1](https://github.com/isaryx/skill-manager/releases/tag/v0.2.1) - 2026-08-28

Agent adapter cleanup and `switch-agent` fix when agents share a skills directory.

### Changed

- `codex` **agent removed** — use `generic` instead (same `.agents/skills` path). Existing configs with `placement.agent = "codex"` still resolve.
- `generic` **agent** — help and docs now list supported clients: Codex, Cursor, Gemini CLI, Copilot CLI ([docs/SPEC.md](docs/SPEC.md#agent-adapters))



### Fixed

- `skm switch-agent` — when old and new agents resolve to the same target directory, only updates `placement.agent` (no sync, no cleanup of existing symlinks). Fixes `codex` → `generic` and any future agents that share a path.



## [0.2.0](https://github.com/isaryx/skill-manager/releases/tag/v0.2.0) - 2026-08-28

Health checks, scriptable JSON output, Tier 1 agent adapters, and CLI polish.

### Added

- `skm doctor` — read-only health report for the store, profiles, and skill links (`--json` supported)
- **Global** `--json` — machine-readable output for `status`, `ls`, `skill ls`, and `doctor`
- **Agent adapters** — `codex`, `gemini-cli`, `copilot-cli` (see [docs/SPEC.md](docs/SPEC.md#agent-adapters))
- `--color auto|always|never` — global flag; `auto` respects `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`
- `--dry-run` — preview link changes for `sync` and `use-profile`; preview removal for `skill rm`
- **Shell completions** — `completions/` (bash, zsh, fish); regenerate with `cargo run --example generate-completions`
- **Foreign skill handling** — reconcile skips profile placements blocked by non-skm entries; `status` and `doctor` report conflicts; `init --accept-existing-skills` for non-empty agent dirs off-TTY



### Changed

- `skm init` and `skm switch-agent` accept the three new agent ids
- `skm init` — prompts when the agent skills directory is not empty; refuses off-TTY unless `--accept-existing-skills`
- `skm sync` **/** `use-profile` — skip conflicted placement names instead of failing; other skills still link
- `skm status` — Linked and Conflicts sections; JSON includes `conflicts` with `reason: "conflicted"`
- `skm doctor` — `link.conflict` info when a profile skill is blocked by a foreign entry
- `skm scan` **/** `skm sync` — adopt on-disk skills that have no provenance meta (writes `.skm/meta/<bundle>.toml` or `<id>.toml` with `source_type = "store"`, `transfer = "adopted"`; never overwrites existing meta from `skm import`)
- `--json` on unsupported commands exits 2 with a clear error (no silent ignore)
- `--dry-run` cannot be combined with `--json`
- `skm --help` long description lists all shipped agents



### Dependencies

- `serde_json` — JSON output for `--json` commands



## [0.1.0](https://github.com/isaryx/skill-manager/releases/tag/v0.1.0) - 2026-08-28

First public release of `skm` — one skill library, named profiles, and symlink-based installs for AI agent folders.

### Added

- `skm init` — set up a skill store and project config in one step
- `skm import` — import a skill or nested skill tree with `--copy` or `--move`; rename with `--as` (`skm add` is an alias)
- `skm skill ls` **/** `setup` **/** `rm` — list, enable/disable, or permanently remove library skills (`rm` also updates profiles; `--force` required when not on a TTY)
- `skm ls` — list skills and profiles (`skill/…`, `profile/…`); `-s` / `--skill` or `-p` / `--profile` to filter
- `skm profile setup` **/** `ls` **/** `show` **/** `rm` — create and manage profiles
- `skm use-profile` — activate a profile and link its skills into the agent folder
- `skm sync` — refresh skill links without changing the active profile
- `skm status` — show target agent, active profile, and linked skills
- `skm scan` — rescan the skill store when files change on disk
- `skm switch-agent` — switch between `generic`, `claude-code`, and `cursor`
- **Store override** — `--store` or `SKM_STORE`
- **User-level config** — `~/.skm.toml` via `--user` / `-u` on supported commands
- **Interactive prompts** — store location, agent, library skills, and profile skills on a TTY
- **Colored output** — highlighted `status`; sync shows `+`/`-` like `git diff`
- **Safe sync** — manually installed skills in the agent folder are left untouched
- **MIT license** — see [LICENSE](LICENSE)

