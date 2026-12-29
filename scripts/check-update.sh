#!/usr/bin/env bash
#
# Compare the installed skm version to the latest GitHub release.
#
# Usage:
#   scripts/check-update.sh
#   scripts/check-update.sh --json
#
# Exit codes:
#   0  up to date (or running a newer build than the latest release)
#   1  update available
#   2  usage error
#   3  could not determine current or latest version
set -euo pipefail

{ # Prevent execution if this script was only partially downloaded

GITHUB_REPO="isaryx/skill-manager"
BINARY_NAME="skm"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/github-release.sh
source "${SCRIPT_DIR}/lib/github-release.sh"
INSTALL_SCRIPT_URL="https://raw.githubusercontent.com/${GITHUB_REPO}/master/scripts/install.sh"
RELEASES_URL="https://github.com/${GITHUB_REPO}/releases"

usage() {
  cat <<'EOF'
Check whether skm is up to date with the latest GitHub release.

Usage:
  check-update.sh [options]

Options:
      --json              Emit machine-readable JSON on stdout
      --current <version> Override the running version (for tests)
      --latest <version>  Override the latest release (for tests; skips network)
  -h, --help              Show this help

Exit codes:
  0  up to date
  1  update available
  2  usage error
  3  could not determine current or latest version
EOF
}

log() {
  printf '%s\n' "$*" >&2
}

die() {
  log "error: $*"
  exit 3
}

usage_error() {
  log "error: $*"
  log "run with --help for usage"
  exit 2
}

validate_version() {
  local version="$1"
  if [[ ! "$version" =~ ^[0-9]+(\.[0-9]+)*(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$ ]]; then
    die "invalid version string"
  fi
}

strip_v() {
  local version="$1"
  version="${version#v}"
  [[ -n "$version" ]] || usage_error "empty version"
  validate_version "$version"
  printf '%s' "$version"
}

resolve_latest() {
  local version

  if version="$(resolve_latest_github_release "${GITHUB_REPO}")"; then
    validate_version "$version"
    printf '%s' "$version"
    return 0
  fi

  if ! command -v curl >/dev/null 2>&1 && ! command -v gh >/dev/null 2>&1; then
    die "missing required command: curl or gh"
  fi
  die "could not fetch latest release from GitHub"
}

detect_current() {
  local version

  if ! command -v "$BINARY_NAME" >/dev/null 2>&1; then
    die "${BINARY_NAME} is not on PATH"
  fi

  if ! version="$("$BINARY_NAME" --version 2>/dev/null)"; then
    die "failed to read ${BINARY_NAME} version"
  fi

  version="$(printf '%s' "$version" | awk 'NR==1 {print $NF}')"
  [[ -n "$version" ]] || die "could not parse ${BINARY_NAME} --version output"
  strip_v "$version"
}

# Return 0 if semver string $1 < $2 (handles prereleases per SemVer 2.0 without `sort -V`).
version_lt() {
  awk -v left="$1" -v right="$2" '
    function split_ver(v, core, pre,    plus_idx, dash_idx) {
      plus_idx = index(v, "+")
      if (plus_idx > 0) v = substr(v, 1, plus_idx - 1)
      dash_idx = index(v, "-")
      if (dash_idx > 0) {
        core[0] = substr(v, 1, dash_idx - 1)
        pre[0] = substr(v, dash_idx + 1)
      } else {
        core[0] = v
        pre[0] = ""
      }
    }
    function is_num(s) { return s ~ /^[0-9]+$/ }
    BEGIN {
      split_ver(left, lc, lp)
      split_ver(right, rc, rp)
      ln = split(lc[0], la, ".")
      rn = split(rc[0], ra, ".")
      max_n = ln > rn ? ln : rn
      for (i = 1; i <= max_n; i++) {
        lv = (i <= ln ? la[i] + 0 : 0)
        rv = (i <= rn ? ra[i] + 0 : 0)
        if (lv != rv) exit (lv < rv ? 0 : 1)
      }
      if (lp[0] == "" && rp[0] == "") exit 1
      if (lp[0] == "") exit 1
      if (rp[0] == "") exit 0
      lpn = split(lp[0], lpa, ".")
      rpn = split(rp[0], rpa, ".")
      max_p = lpn > rpn ? lpn : rpn
      for (i = 1; i <= max_p; i++) {
        if (i > lpn) exit 0
        if (i > rpn) exit 1
        a = lpa[i]; b = rpa[i]
        if (a == b) continue
        an = is_num(a); bn = is_num(b)
        if (an && bn) exit ((a + 0) < (b + 0) ? 0 : 1)
        if (an && !bn) exit 0
        if (!an && bn) exit 1
        exit (a < b ? 0 : 1)
      }
      exit 1
    }
  '
}

json_escape() {
  printf '%s' "$1" | awk '
    BEGIN { ORS = "" }
    {
      if (NR > 1) printf "\\n"
      for (i = 1; i <= length($0); i++) {
        c = substr($0, i, 1)
        if (c == "\\") printf "\\\\"
        else if (c == "\"") printf "\\\""
        else if (c == "\r") printf "\\r"
        else if (c == "\t") printf "\\t"
        else if (c ~ /[[:cntrl:]]/) printf "?"
        else printf "%s", c
      }
    }
  '
}

print_upgrade_hints() {
  log ""
  log "Upgrade options:"
  log "  curl -fsSL ${INSTALL_SCRIPT_URL} | bash"
  log "  brew upgrade ${BINARY_NAME}   # if installed via isaryx/collection"
  log "  ${RELEASES_URL}"
}

emit_json() {
  local current latest update_available="$3"
  current="$(json_escape "$1")"
  latest="$(json_escape "$2")"
  printf '{"current":"%s","latest":"%s","update_available":%s}\n' \
    "$current" "$latest" "$update_available"
}

main() {
  local current="" latest="" json=false update_available=false

  while [[ $# -gt 0 ]]; do
    case "$1" in
      --json)
        json=true
        shift
        ;;
      --current)
        [[ $# -ge 2 ]] || usage_error "$1 requires a version"
        current="$(strip_v "$2")"
        shift 2
        ;;
      --latest)
        [[ $# -ge 2 ]] || usage_error "$1 requires a version"
        latest="$(strip_v "$2")"
        shift 2
        ;;
      -h | --help)
        usage
        exit 0
        ;;
      *)
        usage_error "unknown option: $1"
        ;;
    esac
  done

  if [[ -z "$current" ]]; then
    current="$(detect_current)"
  fi

  if [[ -z "$latest" ]]; then
    latest="$(resolve_latest)"
  fi

  if version_lt "$current" "$latest"; then
    update_available=true
    log "${BINARY_NAME} ${current} → latest ${latest}"
    print_upgrade_hints
  elif version_lt "$latest" "$current"; then
    log "${BINARY_NAME} ${current} (latest release is ${latest})"
  else
    log "${BINARY_NAME} ${current} is up to date"
  fi

  if [[ "$json" == true ]]; then
    emit_json "$current" "$latest" "$update_available"
  fi

  if [[ "$update_available" == true ]]; then
    exit 1
  fi
  exit 0
}

main "$@"

} # End partial-download guard
