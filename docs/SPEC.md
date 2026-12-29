# Spec: `skm`

**Version:** 0.9.1 · Architecture: [DESIGN.md](DESIGN.md)

CLI for managing AI agent skills: one library, named profiles, symlink-based installs.

---

## Commands

Global flags:

| Flag | Notes |
|------|--------|
| `--verbose` / `-v` | Debug logs on stderr |
| `--store <path>` | Override store (`SKM_STORE`) |
| `--json` | **Only** `status`, `ls`, `search`, `skill ls`, `skill validate`, `doctor`, `pack ls` — otherwise exit 2 |
| `--dry-run` | **Only** `sync`, `pack pull`, `pack rm`, `add-profile`, `remove-profile`, `skill rm`, `destroy` — preview; no writes |
| `--color auto\|always\|never` | Human output styling (`auto` respects `NO_COLOR`) |

`--dry-run` and `--json` cannot be combined.

Many commands accept `--user` / `-u` for `~/.skm.toml`.

```bash
skm init [--agent AGENT]... [--force] [--accept-existing-skills] [--user]
skm pack import <dir> [--copy | --move] [--as NAME] [--pack NAME] [--strict]
skm pack add <ref> [--pack NAME] [--pin REF] [--strict]
skm pack pull [name]
skm pack browse [--strict]
skm pack ls [--json]
skm pack show <name>
skm pack rename <old> <new>
skm pack rm <name> [--force] [--dry-run]
skm pack pin <name> [ref] [--clear]

skm profile setup|extend|ls|show [--tree]|rm <name>
skm skill setup|ls|rm <id> [--force]|validate <path>
skm search <query>...
skm ls [-s|--skill | -p|--profile]

skm use-profiles
skm add-profile <profile>
skm remove-profile <profile>
skm use-agents
skm add-agent <agent>
skm remove-agent <agent>
skm destroy [--force]
skm freeze [-o|--output <path>] [--user]
skm sync [--strict]
skm status
skm scan
skm doctor [--json]
```

Agents: `generic` (Codex, Cursor, Gemini CLI, Copilot CLI, Antigravity), `claude-code`, `cursor`, `gemini-cli`, `copilot-cli`, `antigravity`.

### Command layers

Commands fall into two layers (also shown in `skm --help`):

| Layer | Commands | `./.skm.toml` |
|-------|----------|----------------|
| **Store** | `pack`, `profile`, `skill`, `ls`, `scan`, `search`, `doctor` | Not required |
| **Project** | `init`, `sync`, `status`, `use-profiles`, `add-profile`, `remove-profile`, `use-agents`, `add-agent`, `remove-agent`, `destroy` | Required unless `--user` |

Store commands mutate the skill library, pack registry, and index. Project commands read or write `./.skm.toml` and agent symlinks. Update remote checkouts with **`skm pack pull`** (store); wire agents with **`skm sync`** or profile commands (project). See [Pull and symlink refresh](#pull-and-symlink-refresh).

`--agent` is repeatable and comma-separated (`--agent claude-code,cursor`); repeats are collapsed. Omitted on a TTY, the agents are picked from a checkbox list pre-checked with agents whose skills directory already exists in the project root (`--user`: under `$HOME`). `--agent` overrides; off-TTY unchanged.

---

## Configuration

**App** (`~/.config/skm/config.toml`): `[store].path`

**Setup** (`./.skm.toml` or `~/.skm.toml`):

```toml
version = 1
[placement]
agents = ["claude-code", "cursor"]   # one entry per target agent
# ignore_links = true   # default when omitted; set false to opt out
[profile]
active = ["work"]
```

**Profile** (`$STORE/.skm/profiles/work.toml`):

```toml
[[skill]]
id = "agent-skills/deploy"
```

Remote and pack-qualified skills use a **pack-qualified id**: pack name, `/`, then the skill path inside that pack. Local single-skill imports without `--pack` keep a single-segment id (e.g. `docx`). Skill trees auto-create a pack from the source directory name. Profiles, `skm ls`, meta, `status`, and `doctor` use the full qualified id; agent directories still get flat placement names (`deploy`, or `agent-skills__deploy` when the leaf collides).

Store path: `--store` → `SKM_STORE` → app config → `~/.skill-store`.

| Command | Setup file |
|---------|------------|
| Store commands (`pack`, `profile`, `skill`, `ls`, `scan`, `search`, `doctor`) | Not required (`doctor` reads `./.skm.toml` if present, else `~/.skm.toml`; `--user` selects `~/.skm.toml`) |
| Project commands (see [Command layers](#command-layers)) | Requires `./.skm.toml` (unless `--user`) |

---

## Command behavior

### `skm init`

Creates/validates store, writes app config if needed, writes `./.skm.toml` with `placement.agents`. Refuses an existing `./.skm.toml` **before** prompting for agents or touching the store, unless `--force`. The error names `skm use-agents` (change agents) and `skm use-profiles` (activate a profile). `--force` overwrites the file and preserves `[profile].active` (if the existing file is corrupt, `--force` overwrites it with defaults).

If any target agent's skills directory already has entries (project-bundled or hand-installed skills), `init` prompts once on a TTY, naming those directories, to continue. Off-TTY, pass `--accept-existing-skills` to proceed. `skm` only manages its own symlinks and will not remove foreign entries; names already taken are skipped during sync.

### `skm destroy`

Requires `./.skm.toml` in the current directory (does not fall back to `~/.skm.toml`). Unwires store-owned skill links in **every known project agent directory** (not only `placement.agents`), so an empty or stale agent list cannot leave links behind. Then removes the managed git exclude block (user lines in `info/exclude` stay) and deletes `./.skm.toml`. Foreign / project-bundled skills, the skill store, and app config are left alone.

TTY: confirm, default no. Off-TTY: `--force`. `--dry-run` prints the plan and writes nothing. Missing or empty `[profile].active` is silent; an active name that fails validation or has no matching profile in the store prints `warning: profile not found` (same wording as the error). Unknown agent names in the file are warned about; their directories are not cleaned because skm cannot resolve them.

### `skm pack`

Pack commands manage skill collections (local copies and remote git sources). Store commands do not require `./.skm.toml`.

#### `pack import`

Requires initialized store. Default is copy; pass `--move` to remove the original. `--copy` and `--move` are mutually exclusive.

- Single skill: `SKILL.md` at root, no nested trees; `--as` sets the skill name
- Skill tree: one or more `SKILL.md` at any depth; auto-creates a pack named after the source directory (override with `--pack`)
- `--pack <name>` stores under a pack-qualified id (`my-tools/deploy`)
- Rejects `github:…` paths (use `pack add`)
- Writes `.skm/packs/<name>.toml` for collections, `.skm/meta/…`, rebuilds index
- Rejects overwrite and reserved names (`.skm`, leading `.`)

#### `pack add` / `pack pull` / remote management

Register git repositories as remote packs. `owner/repo` resolves to GitHub HTTPS; any other `git clone` URL (GitLab, SSH, `file://`, local path) passes through. Skills are symlinked into the library under a pack-qualified id (`my-tools/deploy`). Requires `git` on `PATH` for clone and pull.

- `pack add` — clone into `.skm/remotes/<owner>/<repo>/`, symlink skills into `$STORE/<pack>/…`, no agent wiring (`--pin` for branch/tag/commit)
- `pack pull [name]` — pull remote packs and refresh library symlinks; does not change agent links (`--dry-run` supported)
- `pack browse` — interactive [skills.sh](https://skills.sh) leaderboard (TTY)
- `pack ls` — list all packs, local and remote (`--json`)
- `pack show` / `pack rename` / `pack rm` — inspect and manage collections
- `pack pin` — remote only: pin to branch/tag/commit; `--clear` tracks default branch again; rejects local packs
- `pack pull` and `pack pin` with a **local** pack name → usage error (exit 2)

Library entries for remotes are symlinks into `.skm/remotes/…`; auth via SSH keys or `GITHUB_TOKEN` / `gh` — no tokens in store files. `skm scan` does not pull; remote updates are `pack pull` only. Layout, discovery, and schemas: [Git remote sources](#git-remote-sources).

Profile and sync commands reconcile agent symlinks only — run `pack pull` first when upstream remote skills may have changed.

### Profiles & library skills

- `profile setup` — pick a profile's skills from the **enabled** library
- `profile extend` — pick which **profiles** this profile inherits skills from (creates the profile if missing, like `setup`)
- `use-profiles` — choose active profiles from a checkbox list (TTY only) and sync
- `add-profile <profile>` / `remove-profile <profile>` — add or remove one profile from the active set and sync. Re-adding a profile already active is a no-op (`active profiles unchanged: …`). `remove-profile` may clear every active profile (unwiring all store-owned links); unlike agents, an empty active set is allowed.
- **Multiple active profiles** — skills from every active profile are merged when wiring links; duplicate skill IDs are deduplicated in `active` list order (first profile wins)
- `skill setup` — hide skills via `.skm/disabled.toml` (still in profiles; skipped when wiring)
- `skill rm` — delete from store and all profiles; TTY confirm or `--force`
- `skill validate <path>` — check `SKILL.md` frontmatter against the [Agent Skills](https://agentskills.io) spec; supports `--json` (exit 0 valid, 1 invalid)
- Disabled skills show `(disabled)` on `profile show`; sync unwires them

`profile setup` also offers any **disabled** skill the profile already references, marked
`(disabled)`, so editing a profile never silently drops a hidden skill.

#### Profile inheritance (`extends`)

`skm profile extend <profile>` opens the same picker over profile names and writes
`extends = ["base", …]` into the profile file. It creates the profile if missing, like `setup`.

`extends` is a **live reference, not a copy.** The skill list is flattened every time the profile
is resolved, so editing a base profile immediately changes everything extending it.

Flattening rules:

- Own skills first, then inherited depth-first in `extends` order
- Deduplicated by skill ID; the first occurrence wins, so a directly declared skill is attributed
  to the profile itself even when a base also lists it
- A diamond (two profiles extending a common base) contributes that base's skills once
- A profile with no skills of its own is valid; `use-profiles` and `doctor` judge emptiness on the
  **flattened** set

Rejected, at write time and again at resolve time since profile files are hand-editable:

| Condition | Error | Exit |
|---|---|---|
| Profile extends itself | `profile \`a\` cannot extend itself` | 2 |
| Same profile listed twice | `duplicate extended profile: a` | 2 |
| Cycle | `extend cycle between profiles: a → b → a` | 2 |
| Chain deeper than **8** hops | `extend chain is deeper than 8: …` | 2 |
| Extends a profile that does not exist | `profile \`a\` extends missing profile \`b\`` | 1 |

The depth limit is a comprehension guard, not what makes resolution terminate — cycle detection
does that. Realistic hierarchies (`base → org → team → personal`) are about three hops.

**Conflicting skills.** Flattening resolves ID-level duplicates but not placement-name
collisions, which are handled by the existing flat-naming rules:

| Case | Behavior |
|---|---|
| Same skill ID declared directly and inherited | One placement; attributed to the profile itself |
| Same ID inherited from two bases (diamond) | One placement |
| Different IDs sharing a leaf (`a/tdd` + `b/tdd`) | Both disambiguate to `a__tdd` / `b__tdd` |
| Two IDs that disambiguate to the same name | Exit 2, `resolve conflict for <name>` |
| Inherited skill that is disabled | Reported `(from base, disabled)`; not wired |
| Placement name taken by a non-skm entry | That placement is skipped; reported as `link.conflict` |

Two consequences specific to `extends`:

- **Placement names depend on profile composition.** `eng` alone places `engineering/tdd` as
  `tdd`; a profile extending both `eng` and an `ops` profile places `engineering__tdd` and
  `ops__tdd`. Extending a second profile can therefore rename skills already in the agent
  directory.
- **Two profiles that each resolve can be unresolvable together.** The conflict names the
  colliding placement but not the profiles that contributed it; `skm profile show <name>` gives
  the origin of each skill.

There is **no way to exclude a skill inherited from a base** — `extends` is union-only, with no
negation or override.

The picker does not offer profiles that already reach this one, since extending them would close
a cycle. `skm profile rm` refuses while another profile extends the target, naming the extenders,
mirroring the existing refusal to remove the active profile.

`skm profile show` prints the flattened list and marks inherited entries: `git (from base)`,
combining with the disabled marker as `git (from base, disabled)`. The `extends` line itself goes
to stderr so stdout stays one skill per line.

#### `profile show --tree`

`--tree` prints the extend graph instead of the flat list. The flat view marks *which* profile a
skill came from; the tree also shows the **path** — whether `work` extends `shared` directly or
inherits it through `base`, which the flat view cannot express.

```
work
├── pdf
├── base
│   ├── docx
│   └── shared
│       ├── git
│       └── writing/adr (disabled)
└── infra
    ├── tf
    └── shared (*)

5 skills resolved, 1 disabled and not wired
```

The graph is a DAG, not a tree, so:

- `(*)` marks a node already accounted for above — a profile subtree rendered elsewhere, or a
  skill an earlier profile already contributed. Those are not counted twice.
- The count equals the line count of the flat listing. It is **not** the number of symlinks
  created: disabled skills resolve but are never wired, which is why they are counted separately.

Unlike the flat listing, `--tree` **renders a broken graph** before failing, marking each problem
in place — `(cycle)`, `(not found)`, `(too deep)`, `(unreadable)` — and continuing through the
siblings. Markers are short fixed labels; the full error (a TOML parse failure, say) is printed
after the tree rather than inside a node, so the tree keeps its shape. This is
the view to reach for when `use-profiles` refuses a profile. It then exits with the same code the
flat listing would for that graph (2 for a cycle or over-deep chain, 1 for a missing profile).

`--tree` replaces the one-skill-per-line stdout with the tree and its count, so scripts should not
pass it. The `(extends …)` stderr note is suppressed, since the tree already shows it.

#### Interactive picker

`profile setup`, `profile extend`, `skill setup`, `use-profiles`, `use-agents`, `init` (when `--agent` is omitted), and `pack browse` take over the terminal with a searchable checkbox list, and
restore the previous screen on exit. All require a TTY on stdin (`pack browse` also checks stderr; `SKM_STORE`/`--store`, `--agent`, and a
hand-written profile TOML cover automation). Checked means *in the profile* for `profile setup`,
*enabled* for `skill setup`.

Two modes, shown in the bottom hint bar:

| Mode | Keys |
|------|------|
| **List** | `↑`/`↓` or `k`/`j` move (wraps) · `PgUp`/`PgDn` page · `Home`/`g`, `End`/`G` jump · `Space` toggle · `a` toggle all matching rows · `/` search · `Enter` confirm · `Esc` clear the filter, or quit when there is none · `q` quit |
| **Search** | type to filter · `Backspace` / `Ctrl-U` edit · `↑`/`↓` move · `Tab` toggle · `Enter` or `Esc` leave search, keeping the filter |

The filter is a case-insensitive AND over whitespace-separated terms, matched against the skill
ID and its `(disabled)` marker. It never changes the selection, so you can search, toggle, search
again, and confirm once. Quitting (`q`, `Esc`, `Ctrl-C`) writes nothing and exits 1.

The status line above the hint bar reads `<n> selected`, then the list size — `27 items`
unfiltered, or `12 of 27 match` while filtering — then `↑<n>` / `↓<n>` for the rows off screen
above and below. Each arrow is dropped when there is nothing that way, so no arrows means the
whole list is visible.

### `skm use-profiles` / `skm sync`

Both call `reconcile()` to refresh agent symlinks. They do not pull remote packs — run `skm pack pull` first when upstream skills may have changed. See [Git remote sources](#git-remote-sources).

Pass `--strict` on `sync` to fail (instead of warn) when active profile skills have invalid `SKILL.md` frontmatter.

Reconcile: validate → fix (rebuild index, adopt missing meta) → sync the managed
local exclude (when `ignore_links` is on) → clean stale `skm` symlinks → apply links. The exclude
is written before symlinks change, so a write failure cannot leave newly linked skills unignored.

`use-profiles` writes `[profile].active` only after reconcile succeeds. `sync` does not change the active profile set.

`add-profile` and `remove-profile` support `--dry-run` (preview link changes on stderr without writing symlinks, exclude, or updating `[profile].active`). Interactive `use-profiles` does not accept `--dry-run`.

Flat names in agent dir: unique leaf → leaf; collisions → `__` between path segments. Unresolvable collision → exit 2.

**Foreign skills:** a top-level entry in the agent skills dir that is not a store-owned symlink is left untouched. If a profile placement targets an occupied name, that placement is **skipped** (stderr: `skipped <name> (conflicted)`); reconcile continues and exits **0**. That name is **not** added to the managed exclude list, so a project-bundled skill stays committable.

#### Local exclude for store-owned links (`placement.ignore_links`)

Git records a symlink as the link itself. skm placements are absolute paths into the store, so `git add` on a wired skill commits a machine-local target that is dangling for everyone else.

`placement.ignore_links` (bool, **default `true`** when omitted) keeps those paths out of `git add` **without editing any committed file**. Set `ignore_links = false` to opt out. `skm init` does not write the key.

When on, reconcile maintains a **managed block** in the repo's **local** exclude file (not in the tree, never committed):

```
# BEGIN skm-managed
/.claude/skills/docx
/.claude/skills/git
# END skm-managed
```

Linked worktrees use a keyed block (`# BEGIN skm-managed:<name>` / `# END skm-managed:<name>`) so worktrees sharing `$GIT_COMMON_DIR/info/exclude` do not overwrite each other.

Path: `git rev-parse --git-path info/exclude` (usually `.git/info/exclude`; `$GIT_COMMON_DIR/info/exclude` for linked worktrees). Patterns are relative to the worktree root and **anchored** with a leading `/` — an unanchored pattern with no separator in it matches at every depth, so a bare `docx` would also ignore an unrelated `vendor/docx`.

skm does **not** write `<skills-dir>/.gitignore` or the project `.gitignore`. Those stay entirely the user's.

| Rule | Behavior |
|------|----------|
| What is listed | Worktree-relative paths of store-owned placements this reconcile **wires** (not skipped conflicts, not disabled) |
| What is not listed | Foreign occupants; never `*` or the whole skills directory |
| Same file, other content | User lines outside the block are left alone; only the block is rewritten |
| `ignore_links = false` | Remove the managed block; stop updating. Do not delete `info/exclude` if other lines remain |
| Where | Only if the skills directory is inside a git worktree. Typical `~/.claude/skills` is skipped |
| `git` missing | Skip exclude management; do not fail reconcile |
| Already tracked | Exclude does not unstage. Never run `git rm` / `git add` |
| `--dry-run` | Print the planned block; write nothing |
| Special characters in a path | Escape so the pattern matches the literal placement |
| Path a pattern cannot express | A line break has no gitignore escape: skip that path with a `warning:` naming it, and list the rest |
| Malformed managed block | Not exactly one `BEGIN` … `END` pair (something else edited the file): leave the file byte-for-byte alone, `warning:` naming its **absolute path**, and **continue reconciling**. The links are the command; the exclude is a convenience, and `ignore_links = false` already supports wiring without one |
| Other clones / teammates | Each machine gets this on its own `sync` / `use-profiles`. Nothing to commit |

**Tests.** Integration tests in `tests/exclude.rs` cover this behavior — including **two independent git projects** that share one store. Exclude is per-repo; a bug that writes into `HOME` or a global gitignore would only show up with more than one project.

| Test | Assert |
|------|--------|
| Git project, default on | After `use-profiles` / `sync`, that repo's `info/exclude` has the managed block with **worktree-relative** wired paths. No `.gitignore` created or edited at the project root or in the skills dir |
| **Two git projects, one store** | Separate `git init` dirs, same `HOME` + `SKM_STORE`, `use-profiles` in each. A's exclude lists only A's skills paths; B's only B's. A's file is unchanged by a later sync in B. Neither project's `.gitignore` is touched |
| Not a git repo | Project without `.git`: no `info/exclude` created, no `.gitignore` added |
| Opt-out is per project | `ignore_links = false` in A removes A's managed block only; B's exclude is unchanged |
| `--dry-run` | Planned exclude `+`/`-` on stderr; `info/exclude` not written |
| Progress | When the managed block is written or removed, stderr: `updating local git exclude`. No line if unchanged |
| User lines preserved | Pre-existing lines in `info/exclude` outside the block survive a rewrite |
| `--user` / no git at home | User-level skills dir not in a worktree: **no exclude write**. That includes a later `--user` sync from a git project that already has a managed block — do not remove it. Only `ignore_links = false` removes the block |
| `link.tracked` | Store-owned symlink is `git add`ed: `doctor` reports `link.tracked` (human + `--json`) |
| `use-agents` / `remove-agent` | Exclude block in **that** project lists the paths of every current agent; a dropped agent's paths are gone. Other projects untouched |
| Malformed block | Break the block by hand, then `sync`: exits **0**, links still wired, `warning:` names the exclude's absolute path, and the file is byte-for-byte unchanged |
| Anchoring | Emitted patterns start with `/`, and a same-named path elsewhere in the repo (`vendor/skills/<id>`) is **not** ignored (assert via `git check-ignore`) |

Init `git` **in the project tempdir**, not in `HOME`, so user-level tests stay non-git. Skip the git-backed cases if `git` is not on `PATH` (same as runtime).

### `skm use-agents` / `skm add-agent` / `skm remove-agent`

`use-agents` replaces the full `placement.agents` list from a checkbox picker pre-checked with the current set (TTY only). On `init`, when no agents are configured yet, the same picker pre-checks agents whose skills directory already exists under the project root (`--user`: under `$HOME`).

`add-agent` appends one agent; `remove-agent` drops one. Both update the setup file the same way as `use-agents`. Re-adding an agent already in the set is a no-op (`target agents unchanged: …`). `remove-agent` on the last target agent is rejected before any changes are made.

When the new set adds a target directory, skills are optionally synced into it (TTY prompt; auto on off-TTY when a profile is active). Store-owned symlinks are removed from every directory that leaves the set. Dropping agents alone needs no sync — the directories that remain are already wired — and with `ignore_links` on, the managed exclude block is rebuilt from the links still on disk, so a dropped agent's paths drop out of the list.

A selection that names the same agents in a different order is treated as unchanged.

### `skm skill rm`

`--dry-run` prints planned skill IDs, store path, and affected profiles without deleting.

`--force` required off-TTY (unchanged).

### `skm skill validate`

Checks `SKILL.md` frontmatter against the Agent Skills spec (same rules as [myskills `validate.Spec`](https://github.com/jverhoeks/myskills/blob/main/internal/validate/validate.go)): required `name` and `description`, `name` matches the directory and `[a-z0-9][a-z0-9]*(-[a-z0-9]+)*` (allows digit-leading names like `2fa`), length limits (`name` ≤ 64, `description` ≤ 1024, `compatibility` ≤ 500 when present). Human output lists each issue; `--json` emits `{ "path", "valid", "issues" }`. Exit 0 when valid, 1 when invalid.

`skm pack import` and `skm sync` warn on spec violations by default; pass `--strict` to fail instead.

### `skm scan`

Rebuilds `index.db` from every on-disk skill, including disabled ones. Stores the `SKILL.md` frontmatter `description` and enabled flag. Adopts skills copied into the store without meta (create-if-missing only; `source_type = "store"`, `transfer = "adopted"`). Never overwrites import meta.

### `skm search`

Searches the index, not the live files. All query terms must match case-insensitively in the skill ID or description. Human output is one row per hit: id, enabled/disabled, comma-separated profile names (`-` if none), and a truncated description. `--json` emits `{ "results": [{ "id", "enabled", "profiles", "description" }] }` with the full description. Re-run `skm scan` (or any command that rebuilds the index, such as `pack import` / `sync`) after editing `SKILL.md`.

### `skm doctor`

Read-only health report. Setup selection same as `sync`.

| Code | Sev | Condition |
|------|-----|-----------|
| `store.missing` / `store.invalid` | error | Store layout |
| `config.unknown_agent` | error | Unknown agent in `placement.agents` (one issue per agent, `agent` field names it) |
| `config.no_agents` | error | `placement.agents` is empty |
| `config.invalid` | error | Config file exists but failed to read or parse |
| `config.active_profile_not_found` | error | Active profile in config does not exist in store |
| `profile.invalid` | error | Profile file could not be loaded |
| `profile.missing_ref` | error | Profile references missing skill |
| `profile.resolve_conflict` | error | Active profiles share a placement name that cannot be disambiguated |
| `profile.disambiguated_placement` | info | Leaf name collision; skill wired as `my-tools__deploy` instead of `deploy` |
| `profile.extend_broken` | error | Cycle, over-deep chain, or missing profile in `extends` |
| `skill.symlink_in_tree` | error | Active profile references a skill whose path escapes the store |
| `index.stale` | warn | Index missing, unreadable, outdated schema, or out of sync with disk |
| `skill.missing_skill_md` | warn | Dir looks like skill, no `SKILL.md` |
| `meta.orphan` / `link.broken` / `link.stale` | warn | Orphan meta or bad symlinks |
| `profile.empty` | warn | Zero skills after flattening `extends` |
| `meta.missing` | info | No meta — run `skm scan` |
| `profile.disabled_ref` | info | Profile includes disabled skill |
| `link.extra` | info | Store-owned symlink not in active profiles |
| `link.conflict` | info | Profile placement blocked by a non-skm entry at that name |
| `link.tracked` | warn | `ignore_links` on, skills dir in a git worktree, and a store-owned symlink is tracked (`git ls-files`). Message names the path and hints `git rm --cached <path>` — skm never untracks |
| `remote.checkout_invalid` | error | Registered pack has an invalid or escaping `checkout` path |
| `remote.checkout_missing` | error | Registered pack has no checkout under `.skm/remotes/` |
| `remote.pull_failed` | warn | Last pull for a registered pack failed |
| `remote.library_broken` | warn | Library symlink for a remote pack skill does not resolve |
| `remote.sync_meta_invalid` | warn | Remote skill metadata could not be read or parsed |
| `remote.sync_meta_missing` | info | Remote pack skill lacks per-skill sync meta (pre-0.5.x store or not yet synced) |
| `remote.git_error` | warn | Could not inspect git history for a remote skill |
| `remote.stale` | warn | Remote pack checkout changed since last recorded `commit` (JSON includes `recorded_commit`, `current_commit`) |
| `remote.no_skills` | info | Registered pack, zero skills discovered in checkout |
| `config.no_active_profile` | info | No active profiles (skips link checks) |

Exit **1** on any `warn` or `error`; **0** on success or `info` only.

### `skm ls` / `skm status`

Human output on stdout; progress on stderr. `status` shows every target agent with its skills directory, the active profiles, **Linked** skills with paths, and **Conflicts** (profile skills blocked by a non-skm entry at that name). With more than one agent, Linked and Conflicts are grouped under a per-agent heading, since a name can be conflicted in one agent's directory and linked in another's.

`ls` lists `profile/…` and `skill/…` under headings (or filtered with `-s`/`-p`).

---

## JSON output (`--json`)

Data on stdout only; no ANSI on stdout. On failure, see [Structured failures](#structured-failures-json) below.

**`status`:** `{ agents: [{ agent, skills_path, skills: [{ name, store_id, source, source_type? }], conflicts: [{ name, store_id, reason: "conflicted" }] }], profiles }`

**`pack ls`:** `{ packs: [{ name, kind, url?, source_path?, commit?, skills_root?, skill_count, updated_at, pin? }] }`

**`ls` / `skill ls`:** `{ skills: [...] }` and/or `{ profiles: [...] }` depending on filters.

**`doctor`:** `{ ok, store, agents: [...], profiles, issues: [{ code, severity, message, agent?, ... }] }` — `ok` matches exit code. Issues belonging to one agent's skills directory carry its `agent`.

---

## I/O & exit codes

| Stream | Content |
|--------|---------|
| stdout | Data (`status`, `ls`, `pack import` tree IDs, `--json` success payloads) |
| stderr | Progress, warnings, errors, logs (`--verbose` / `RUST_LOG`; `RUST_LOG` is respected when already set) |

### Human message prefixes

| Prefix | Stream | Meaning |
|--------|--------|---------|
| *(indented line)* | stderr | Progress narration via `progress::step` — dim when color is on |
| `warning:` | stderr | Non-fatal problem; command continues or partially succeeds |
| `error:` | stderr | Fatal failure; process exits non-zero |

Warnings and errors share the same stream so scripts can ignore stderr for data-only `--json` runs, or capture it for diagnostics.

### Structured failures (`--json`) {#structured-failures-json}

When `--json` is set and a command fails before or instead of emitting success JSON, stderr gets one line:

```json
{"ok":false,"error":{"code":"profile.not_found","message":"…","retryable":false}}
```

- `code` — stable identifier (same style as `doctor` issue codes). Branch on this, not on `message`.
- `message` — human-readable leaf error (what `error: …` would show without `--json`).
- `retryable` — `true` only for transient external failures (e.g. skills.sh fetch).
- `operation` — present with `--verbose` when the error was wrapped with context (top-level operation only).

Interactive TTY use without `--json` still gets `error: …` on stderr.

| Code | Meaning |
|------|---------|
| 0 | Success |
| 1 | Failure (I/O, store, placement, doctor warn/error) |
| 2 | Usage or resolve conflict |

Respect `NO_COLOR`.

---

## Agent adapters

Each id in `placement.agents` maps to a skills directory. All adapters use flat symlink names and absolute links into the store. A config may list several agents; each gets its own copy of the links. Duplicate ids in the list are collapsed on write.

| Agent | Project | User |
|-------|---------|------|
| `generic` | `.agents/skills` | `~/.agents/skills` |
| `claude-code` | `.claude/skills` | `~/.claude/skills` |
| `cursor` | `.cursor/skills` | `~/.cursor/skills` |
| `gemini-cli` | `.gemini/skills` | `~/.gemini/skills` |
| `copilot-cli` | `.github/skills` | `~/.copilot/skills` |
| `antigravity` | `.agents/skills` | `~/.gemini/config/skills` |

`generic` is the [Agent Skills](https://agentskills.io) layout (`.agents/skills`). Codex, Cursor, Gemini CLI, Copilot CLI, and Antigravity document that path; each also has a native adapter (`cursor`, `gemini-cli`, `copilot-cli`, `antigravity`) when you want the tool-specific directory (for Antigravity, user-level skills live in `~/.gemini/config/skills`). Claude Code uses `claude-code` only.

**Planned (not shipped):** Tier 2 — `windsurf`, `cline`, `opencode`, `goose`, `roo-code`, `openclaw`. Tier 3 on demand — `kilocode`, `aider`, `amazon-q`, `augment`, `tabnine`, `sourcegraph-cody`, `pi`.

---

## Git remote sources

Register git repos as skill sources ([myskills](https://github.com/jverhoeks/myskills)-aligned URL shorthand and discovery). Remote skills appear in the library immediately; agent dirs change only after profile + `sync`.

### Store layout

```
~/.skill-store/
├── .skm/
│   ├── remotes/owner/repo/     # git checkout
│   ├── packs/myskills.toml     # pack registry (kind, url?, checkout?, pin?, source_path?)
│   ├── meta/myskills.toml      # bundle provenance (source_type=remote)
│   ├── meta/myskills/deploy.toml  # per-skill commit + synced_at
│   └── …
├── myskills/deploy/  →  ../.skm/remotes/<owner>/<repo>/skills/deploy
└── docx/SKILL.md               # local import (real files)
```

Discovery walks `$STORE/` (`.skm/` skipped). Scan does not walk `.skm/remotes/` directly.

| | Local `pack import` | Remote `pack add` |
|--|---------------------|-------------------|
| Library path | `$STORE/<pack>/<skill>/` files | `$STORE/<pack>/<skill>/` symlink |
| `source_type` | `local` / `local-bundle` | `remote` |
| `commit` / `remote_url` | absent | set |
| Update | re-import | `pack pull` |

### Skill discovery in checkouts

First directory under the checkout root with an immediate child containing `SKILL.md`, in order: `skills/`, `.agents/skills/`, `.cursor/skills/`, `.github/skills/`, `.claude/skills/`, `.copilot/skills/`. If none match and `SKILL.md` is at the repo root, the repo is a single-skill source (library id = pack name). Nested skills: `<pack-name>/<path-within-root>`.

### Registry and meta

`.skm/packs/<name>.toml`: `version`, `name`, `kind` (`local` | `remote`), `updated_at`, plus kind-specific fields. Remote packs: `url`, `checkout`, `commit`, `skills_root`, `cloned_at`, optional `last_pull_error`, optional `pin`. Local packs: `source_path`, `transfer`, `imported_at`.

Bundle `.skm/meta/<name>.toml`: `source_type = "remote"`, `repo_name`, `remote_url`, `path`, `commit`, `hash`, `imported_at`, `transfer = "clone"`.

Per-skill `.skm/meta/<pack>/<skill>.toml`: same fields plus `synced_at` (updated on `pack pull` and project `sync` / `use-profiles`).

### `pack add` behavior

1. `owner/repo` → `https://github.com/owner/repo.git`; other HTTPS/SSH/`file://`/paths pass through.
2. Re-adding an already registered URL prints the existing pack's skills and exits 0; conflicting `--pack` or `--pin` flags are rejected (exit 2).
3. `git clone` into a staging directory → rename into place → discover → write registry + meta → library symlinks → rebuild index. No profile or agent changes. Stored URLs redact userinfo, and git runs with `GIT_TERMINAL_PROMPT=0`, `-c protocol.ext.allow=never`, and `GIT_ALLOW_PROTOCOL=https:http:ssh:git:file`.
4. Clone failure rolls back staging/checkout without removing a pre-existing checkout (exit 1). Zero skills: exit 0 with warning; registry kept.

### `pack browse`

TTY required. Fetches `https://skills.sh/api/skills` (JSON); on failure scrapes homepage HTML (`href="/owner/repo/skill"`, weekly install counts). Multi-select registers via `pack add`. Already registered GitHub repos: `registered`, not selectable. Fetch failure: `failed to fetch skills.sh leaderboard: …` (exit 1).

### Pull and symlink refresh

`pack pull`: `git pull --ff-only` per remote pack (skipped for tag and commit pins); warn and continue on failure; refresh library symlinks (add/remove/repoint); update registry, bundle meta, and per-skill `commit` / `synced_at`. `pack pull` does not call `reconcile()` (no agent symlink changes).

| Command | Pull | Library symlinks | Agent symlinks |
|---------|------|------------------|----------------|
| `scan` | No | No | No |
| `pack pull` | Yes | Yes | No |
| `sync` / `add-profile` / `remove-profile` / `use-profiles` | No | No | Yes |

### Remote errors

| Situation | Behavior |
|-----------|----------|
| Duplicate URL | Exit 0, prints existing pack's skills |
| Conflicting pack name | Exit 2 |
| Pack referenced by profiles (`pack.referenced_by_profiles`) | Exit 2 unless `--force` on `pack rm` |
| `git clone` fails | Exit 1, rollback checkout |
| `git pull` fails | Warn, skip repo, continue |
| skills.sh fetch fails | Exit 1 |
| Library path occupied by non-skm dir | Skip skill, warn |

---

## Deferred

- **Later:** Windows release binary
- **Later:** Tier 2 agents, skill groups, variants (`skm fork`), copy-mode placements and copy-mode remote import
