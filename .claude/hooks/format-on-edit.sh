#!/usr/bin/env bash
# PostToolUse (Edit|Write): format the edited file with the same tools the
# Lefthook pre-commit hook checks, so `cargo fmt --check` / `oxfmt --check`
# never fail at commit time.
set -uo pipefail

payload=$(cat)
file=$(printf '%s' "$payload" | jq -r '.tool_response.filePath // .tool_input.file_path // empty')
[ -n "$file" ] && [ -f "$file" ] || exit 0

root="${CLAUDE_PROJECT_DIR:-$(git -C "$(dirname "$file")" rev-parse --show-toplevel 2>/dev/null)}"

case "$file" in
  *.rs)
    # rustfmt picks up the workspace rustfmt.toml by walking up from the file.
    rustfmt "$file" >/dev/null 2>&1
    ;;
  "$root"/companion-app/*.ts | "$root"/companion-app/*.js | "$root"/companion-app/*.svelte | \
  "$root"/companion-app/*.json | "$root"/companion-app/*.css)
    case "$file" in
      */node_modules/*) exit 0 ;;
    esac
    (cd "$root/companion-app" && PATH="$HOME/.bun/bin:$PATH" bunx oxfmt --write "$file") >/dev/null 2>&1
    ;;
esac
exit 0
