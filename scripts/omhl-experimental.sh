#!/bin/sh
# Installs the experimental omhl (the binary and the plugin of develop) in one project, or takes it back to stable.
# Usage, inside the project: omhl-experimental.sh [install|stable]
set -eu

URL=${OMHL_EXPERIMENTAL_URL:-https://github.com/gabrielh-silvestre/oh-my-hexflow/releases/download/experimental}
PACKAGE=omhl-experimental.tar.gz
DATA=${XDG_DATA_HOME:-$HOME/.local/share}
BASE=$DATA/omhl-experimental
SHARED_HOOKS=$DATA/omhl/hooks
LAUNCHER=$HOME/.local/bin/omhl
STABLE=$BASE/stable/omhl
PROJECTS=$BASE/projects
SELECTOR_MARK='omhl experimental selector'
CONFIG_KEY=omhl.experimental
STABLE_PLUGIN=oh-my-hexflow@oh-my-hexflow
PLUGIN=oh-my-hexflow@oh-my-hexflow-e

die() {
  printf 'omhl-experimental: %s\n' "$1" >&2
  exit 1
}

# With `curl | sh` the standard input is this script, so no child may read it.
claude_plugin() {
  claude plugin "$@" </dev/null >/dev/null
}

# enable and disable fail when the plugin is already in the wanted state, so the current one is read first.
stable_plugin_state() {
  list=$(claude plugin list --json </dev/null) || die "cannot list the Claude Code plugins"
  # The layout of the JSON is not guaranteed: without whitespace, each object starts its own line.
  entries=$(printf '%s' "$list" | tr -d ' \t\r\n' | tr '{' '\n' | grep -F "\"id\":\"$STABLE_PLUGIN\"") || return 0
  case $entries in
    *'"enabled":true'*) echo enabled ;;
    *) echo disabled ;;
  esac
}

is_selector() {
  [ -f "$LAUNCHER" ] && head -n 2 "$LAUNCHER" | grep -aq "$SELECTOR_MARK"
}

# The stable omhl warns about outdated hooks when the scripts do not hold its own path.
repoint_shared_hooks() {
  for hook in "$SHARED_HOOKS"/*; do
    [ ! -f "$hook" ] || sed -i "s|$1|$2|g" "$hook"
  done
}

install_selector() {
  ! is_selector || return 0
  mkdir -p "$BASE/stable"
  cp -p "$LAUNCHER" "$STABLE"
  cat >"$LAUNCHER.new" <<SELECTOR
#!/bin/sh
# $SELECTOR_MARK: each project chooses its binary in the git config key $CONFIG_KEY.
binary=\$(git config --local --get $CONFIG_KEY 2>/dev/null)
[ -x "\$binary" ] || binary='$STABLE'
exec "\$binary" "\$@"
SELECTOR
  chmod 755 "$LAUNCHER.new"
  mv -f "$LAUNCHER.new" "$LAUNCHER"
  repoint_shared_hooks "$LAUNCHER" "$STABLE"
}

forget_project() {
  [ -f "$PROJECTS" ] || return 0
  grep -Fxv "$ROOT" "$PROJECTS" >"$PROJECTS.new" || true
  mv -f "$PROJECTS.new" "$PROJECTS"
}

remove_unused_versions() {
  for dir in "$BASE"/*-e+*; do
    [ -d "$dir" ] || continue
    used=
    while IFS= read -r project; do
      [ "$(git -C "$project" config --local --get "$CONFIG_KEY" 2>/dev/null)" != "$dir/omhl" ] || used=1
    done <"$PROJECTS"
    [ -n "$used" ] || (cd "$BASE" && rm -r "./${dir##*/}")
  done
}

restore_stable() {
  # A stable omhl installed meanwhile already took the place of the selector.
  ! is_selector || mv -f "$STABLE" "$LAUNCHER"
  repoint_shared_hooks "$STABLE" "$LAUNCHER"
  claude_plugin marketplace remove oh-my-hexflow-e || true
  (cd "$DATA" && rm -r ./omhl-experimental)
}

# Every removal names a folder of the experimental, so a wrong variable cannot reach another one.
remove_download() {
  [ ! -d "$BASE/download" ] || (cd "$BASE" && rm -r ./download)
}

uses_omhl_hooks() {
  case $(git config --local --get core.hooksPath) in
    "$SHARED_HOOKS" | "$BASE"/*) return 0 ;;
  esac
  return 1
}

install_experimental() {
  [ -x "$LAUNCHER" ] || die "no stable omhl in $LAUNCHER; install it first, as the README teaches"
  tmp=$BASE/download
  remove_download
  mkdir -p "$tmp"
  trap remove_download EXIT
  for file in "$PACKAGE" "$PACKAGE.sha256"; do
    curl -fsSL -o "$tmp/$file" "$URL/$file" || die "cannot download $URL/$file"
  done
  (cd "$tmp" && sha256sum -c --status "$PACKAGE.sha256") ||
    die "the checksum of the package does not match; nothing changed, try again"
  tar -xzf "$tmp/$PACKAGE" -C "$tmp"
  version=$(cat "$tmp/package/VERSION")
  case $version in
    '' | *[!0-9A-Za-z.+-]*) die "the package has an invalid version" ;;
    *-e+*) ;;
    *) die "the package is not an experimental version: $version" ;;
  esac

  target=$BASE/$version
  if [ ! -d "$target" ]; then
    # omhl uses the git-hooks folder next to its binary instead of the shared one.
    mkdir -p "$tmp/version/git-hooks"
    cp "$tmp/package/omhl" "$tmp/version/omhl"
    mv "$tmp/version" "$target"
  fi
  [ ! -d "$BASE/marketplace" ] || (cd "$BASE" && rm -r ./marketplace)
  cp -R "$tmp/package/marketplace" "$BASE/marketplace"

  claude_plugin marketplace add "$BASE/marketplace"
  claude_plugin marketplace update oh-my-hexflow-e
  if git config --local --get "$CONFIG_KEY" >/dev/null; then
    claude_plugin uninstall "$PLUGIN" --scope local || true
  fi
  claude_plugin install "$PLUGIN" --scope local
  state=$(stable_plugin_state)
  if [ "$state" = enabled ]; then
    claude_plugin disable "$STABLE_PLUGIN" --scope local
  fi

  install_selector
  git config --local "$CONFIG_KEY" "$target/omhl"
  forget_project
  printf '%s\n' "$ROOT" >>"$PROJECTS"
  if uses_omhl_hooks; then
    "$target/omhl" hooks install --force </dev/null >/dev/null
  fi
  remove_unused_versions
  echo "omhl $version is installed in $ROOT; restart the Claude Code session"
}

back_to_stable() {
  git config --local --get "$CONFIG_KEY" >/dev/null || die "this project does not use the experimental"

  claude_plugin uninstall "$PLUGIN" --scope local
  state=$(stable_plugin_state)
  if [ "$state" = disabled ]; then
    claude_plugin enable "$STABLE_PLUGIN" --scope local
  fi
  had_hooks=
  ! uses_omhl_hooks || had_hooks=1
  git config --local --unset "$CONFIG_KEY"
  forget_project
  if [ -s "$PROJECTS" ]; then
    remove_unused_versions
  else
    restore_stable
  fi
  if [ -n "$had_hooks" ]; then
    "$LAUNCHER" hooks install --force </dev/null >/dev/null
  fi
  echo "the stable omhl is back in $ROOT; restart the Claude Code session"
}

main() {
  action=${1:-install}
  case $action in
    install | stable) ;;
    *) die "usage: omhl-experimental.sh [install|stable]" ;;
  esac
  [ "$(uname -sm)" = "Linux x86_64" ] || die "the package exists only for Linux x86_64"
  for tool in git curl tar sha256sum claude; do
    command -v "$tool" >/dev/null 2>&1 || die "$tool is not on the PATH"
  done
  # The local settings of Claude Code live in the main checkout, also for a worktree.
  ROOT=$(git worktree list --porcelain 2>/dev/null | sed -n '1s/^worktree //p')
  [ -n "$ROOT" ] || die "run it inside a git repository"
  cd "$ROOT"

  if [ "$action" = install ]; then
    install_experimental
  else
    back_to_stable
  fi
}

main "$@"
