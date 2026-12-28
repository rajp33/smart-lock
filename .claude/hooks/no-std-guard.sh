#!/usr/bin/env bash
# PreToolUse (Edit|Write): enforce the workspace no_std boundary at edit time
# instead of waiting for a slow riscv32imac clippy build to catch it.
#
#   firmware/**        -> deny. #![no_std], no exceptions.
#   smart-lock-core/** -> ask.  Legal only inside #[cfg(test)] blocks, since the
#                        crate is #![cfg_attr(not(test), no_std)].
set -uo pipefail

payload=$(cat)
file=$(printf '%s' "$payload" | jq -r '.tool_input.file_path // empty')
case "$file" in
  *.rs) ;;
  *) exit 0 ;;
esac

# Only the text being introduced matters, not the whole file.
added=$(printf '%s' "$payload" | jq -r '[.tool_input.content, .tool_input.new_string] | map(select(. != null)) | join("\n")')
printf '%s' "$added" | grep -Eq '(^|[^[:alnum:]_])(use[[:space:]]+(::)?std::|extern[[:space:]]+crate[[:space:]]+std)' || exit 0

root="${CLAUDE_PROJECT_DIR:-$(git -C "$(dirname "$file")" rev-parse --show-toplevel 2>/dev/null)}"
rel="${file#"$root"/}"

emit() {
  jq -n --arg d "$1" --arg r "$2" \
    '{hookSpecificOutput:{hookEventName:"PreToolUse",permissionDecision:$d,permissionDecisionReason:$r}}'
  exit 0
}

case "$rel" in
  firmware/*)
    emit deny "no_std violation: $rel is part of the #![no_std] firmware crate, which must never import std. Use core::, alloc:: (esp-alloc is available), or move the logic into smart-lock-core."
    ;;
  smart-lock-core/*)
    emit ask "smart-lock-core is #![cfg_attr(not(test), no_std)]. std is only legal inside a #[cfg(test)] block — if this import is production code, use core:: instead."
    ;;
esac
exit 0
