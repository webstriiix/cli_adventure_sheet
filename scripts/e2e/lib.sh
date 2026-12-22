#!/usr/bin/env bash
# E2E driver library for the cli_adventure_sheet TUI.
#
# Sourced by run.sh. Every assertion prints the screen it failed on instead of
# a bare "assert failed", and every step waits for the text it is about to
# assert (never a blind sleep), then waits for the screen to settle.
#
# Requires: tmux, curl.
# Never touches ~/.cache, ~/.config or ~/.local/share: the caller must point
# XDG_*_HOME at a temp dir (see setup_env in run.sh).

SESSION="cli_e2e"
WIDTH=160
HEIGHT=45

# ── Assertion bookkeeping ────────────────────────────────────────────────────
FAILS=0
STEPS=0

_say() { printf '%s\n' "$*"; }

# ── Session lifecycle ────────────────────────────────────────────────────────

# start <command...> — launch the TUI in a detached tmux session.
start() {
  tmux kill-session -t "$SESSION" 2>/dev/null || true
  tmux new-session -d -s "$SESSION" -x "$WIDTH" -y "$HEIGHT" "TERM=xterm-256color $*"
  wait_for "Login" 20
}

# stop — kill the session if it exists.
stop() {
  tmux kill-session -t "$SESSION" 2>/dev/null || true
}

# screen — print the current pane contents.
screen() {
  tmux capture-pane -t "$SESSION" -p
}

# Keys are rate-limited: tmux coalesces back-to-back sends into one redraw and
# the TUI then processes a single keypress. A short pause keeps each keystroke
# a separate event.
_KEY_DELAY="${E2E_KEY_DELAY:-0.25}"

# send <text> — send literal text (no Enter).
send() {
  tmux send-keys -t "$SESSION" -l -- "$*"
  sleep "$_KEY_DELAY"
}

# key <name> — send a special key (Enter, Escape, Tab, BTab, Up, Down, Space...).
key() {
  tmux send-keys -t "$SESSION" "$1"
  sleep "$_KEY_DELAY"
}

# wait_for <text> [timeout_s] — poll capture-pane until the text appears.
wait_for() {
  local text="$1" timeout="${2:-10}"
  local waited=0
  while [ "$waited" -lt $((timeout * 10)) ]; do
    if screen | grep -qF -- "$text"; then
      return 0
    fi
    sleep 0.1
    waited=$((waited + 1))
  done
  _say "TIMEOUT waiting for: $text"
  _dump
  return 1
}

# wait_gone <text> [timeout_s] — wait until the text disappears.
wait_gone() {
  local text="$1" timeout="${2:-10}"
  local waited=0
  while [ "$waited" -lt $((timeout * 10)) ]; do
    if ! screen | grep -qF -- "$text"; then
      return 0
    fi
    sleep 0.1
    waited=$((waited + 1))
  done
  _say "TIMEOUT waiting for text to disappear: $text"
  _dump
  return 1
}

# wait_stable [timeout_s] — two consecutive identical captures = settled screen.
wait_stable() {
  local timeout="${1:-5}"
  local waited=0 prev="" cur=""
  while [ "$waited" -lt $((timeout * 10)) ]; do
    cur="$(screen)"
    if [ -n "$prev" ] && [ "$cur" = "$prev" ]; then
      return 0
    fi
    prev="$cur"
    sleep 0.15
    waited=$((waited + 1))
  done
  _say "TIMEOUT waiting for a stable screen"
  _dump
  return 1
}

# after <text> [timeout_s] [stable_s] — wait for the text of THIS step, then settle.
after() {
  wait_for "$1" "${2:-10}" || return 1
  wait_stable "${3:-5}"
}

# ── Assertions ───────────────────────────────────────────────────────────────

_dump() {
  _say "──── screen dump ────"
  screen
  _say "─────────────────────"
}

# assert_screen_contains <text> [label]
assert_screen_contains() {
  local text="$1" label="${2:-$1}"
  STEPS=$((STEPS + 1))
  if screen | grep -qF -- "$text"; then
    _say "PASS  contains: $label"
    return 0
  fi
  _say "FAIL  expected on screen: $label"
  FAILS=$((FAILS + 1))
  _dump
  return 1
}

# assert_screen_not_contains <text> [label]
assert_screen_not_contains() {
  local text="$1" label="${2:-$1}"
  STEPS=$((STEPS + 1))
  if ! screen | grep -qF -- "$text"; then
    _say "PASS  absent: $label"
    return 0
  fi
  _say "FAIL  must NOT appear on screen: $label"
  FAILS=$((FAILS + 1))
  _dump
  return 1
}

# assert_true <condition-exit-code> <label>
assert_true() {
  local ok="$1" label="$2"
  STEPS=$((STEPS + 1))
  if [ "$ok" -eq 0 ]; then
    _say "PASS  $label"
    return 0
  fi
  _say "FAIL  $label"
  FAILS=$((FAILS + 1))
  _dump
  return 1
}

# assert_equal <expected> <actual> <label>
assert_equal() {
  local want="$1" got="$2" label="$3"
  STEPS=$((STEPS + 1))
  if [ "$want" = "$got" ]; then
    _say "PASS  $label"
    return 0
  fi
  _say "FAIL  $label: expected '$want', got '$got'"
  FAILS=$((FAILS + 1))
  return 1
}

# ── Modal helpers ────────────────────────────────────────────────────────────

# modal_box <title-substring> — print the lines of the box whose top border
# contains the given title. Fails (non-zero) when no such box is visible.
# Used so a picker assertion can never be satisfied by the pane *behind* it.
modal_box() {
  screen | awk -v pat="$1" '
    BEGIN { inside = 0; found = 0 }
    index($0, "┌") && index($0, pat) { inside = 1; found = 1; print; next }
    inside && index($0, "└") { print; exit }
    inside { print }
    END { exit(found ? 0 : 1) }
  '
}

# assert_modal_contains <title> <text> [label]
assert_modal_contains() {
  local title="$1" text="$2" label="${3:-$2 in $1}"
  STEPS=$((STEPS + 1))
  local box
  if box="$(modal_box "$title")" && printf '%s\n' "$box" | grep -qF -- "$text"; then
    _say "PASS  modal '$title' contains: $text"
    return 0
  fi
  _say "FAIL  modal '$title' does not contain: $text"
  FAILS=$((FAILS + 1))
  _dump
  return 1
}

# assert_modal_not_contains <title> <text> [label]
assert_modal_not_contains() {
  local title="$1" text="$2" label="${3:-$2 not in $1}"
  STEPS=$((STEPS + 1))
  local box
  if box="$(modal_box "$title")" && ! printf '%s\n' "$box" | grep -qF -- "$text"; then
    _say "PASS  modal '$title' absent: $text"
    return 0
  fi
  _say "FAIL  modal '$title' still shows: $text"
  FAILS=$((FAILS + 1))
  _dump
  return 1
}

# modal_row <title> — the highlighted row inside that modal only.
modal_row() {
  modal_box "$1" | grep -o '>> [^│]*' | head -1 | sed 's/[[:space:]]*$//'
}

# pick_in_modal <title> <row-text> [max-presses] — move the highlighted row of
# an open picker to the row containing <row-text>, then confirm with Enter.
# Returns non-zero when the row is never highlighted.
pick_in_modal() {
  local title="$1" want="$2" max="${3:-15}" i=0 row
  while [ "$i" -le "$max" ]; do
    row="$(modal_row "$title")"
    if printf '%s' "$row" | grep -qF -- "$want"; then
      key Enter
      return 0
    fi
    key Down
    i=$((i + 1))
  done
  _say "FAIL  could not highlight '$want' in modal '$title' (last row: $row)"
  FAILS=$((FAILS + 1))
  _dump
  return 1
}

# ── Progression-tree helpers ─────────────────────────────────────────────────

# tree_row — the highlighted row of the progression tree (right pane).
tree_row() {
  screen | sed -n 's/.*\(>> Lvl .*\)/\1/p' | head -1 | sed 's/[[:space:]]*$//'
}

# list_row — the highlighted row of a picker list (the ">> " cursor baked by
# ratatui's highlight_symbol). Only the FIRST ">>" on screen belongs to the
# left-hand list; modals draw their own cursor on top. NOTE: the CLASS list
# renders without a highlight_symbol, so list_row is empty there.
list_row() {
  screen | grep -o '>> [^│]*' | head -1 | sed 's/[[:space:]]*$//'
}

# class_is_xphb — true when the class detail currently shown in the Info
# pane belongs to the 2024 (XPHB) wizard. The class list has no ">>" cursor,
# so the highlighted row is identified through the traits it renders:
#   XPHB -> "Equipment: Choose (A) Bundle"
#   PHB  -> "Weapons: {@item dagger|phb|...}"
class_is_xphb() {
  screen | grep -qF "Equipment: Choose (A) Bundle"
}

# select_class_xphb [max] — move the class list cursor onto the Wizard
# [XPHB] row and confirm it with Enter.
#
# The API orders same-named rows only by name, so the row index is NOT stable
# between runs; the cursor is therefore walked in both directions and the
# wanted row is recognised by the traits it renders in the Info pane.
select_class_xphb() {
  local max="${1:-10}" i=0
  for i in $(seq 0 "$max"); do
    if class_is_xphb; then
      key Enter
      sleep 1.0
      echo "class: XPHB wizard selected"
      return 0
    fi
    key Down
    sleep 0.4
  done
  for i in $(seq 0 "$max"); do
    if class_is_xphb; then
      key Enter
      sleep 1.0
      echo "class: XPHB wizard selected"
      return 0
    fi
    key Up
    sleep 0.4
  done
  _say "FAIL  could not highlight the XPHB wizard row"
  FAILS=$((FAILS + 1))
  _dump
  return 1
}

# position_list_row <wanted-substring> [max] — move the picker list cursor
# onto the row containing <wanted-substring> WITHOUT confirming it.
#
# The API lists same-named rows in a non-deterministic order (the query only
# orders by name), so the row index is NOT stable between runs. The cursor is
# therefore walked in BOTH directions and the wanted row is matched by its
# rendered text (the ">> " marker), never by a fixed index.
position_list_row() {
  local want="$1" max="${2:-30}" i=0 r
  for i in $(seq 0 "$max"); do
    r="$(list_row)"
    case "$r" in
      *"$want"*)
        echo "list: $r"
        return 0
        ;;
    esac
    key Down
    sleep 0.3
  done
  for i in $(seq 0 "$max"); do
    r="$(list_row)"
    case "$r" in
      *"$want"*)
        echo "list: $r"
        return 0
        ;;
    esac
    key Up
    sleep 0.3
  done
  _say "FAIL  list cursor never reached '$want' (last row: $r)"
  FAILS=$((FAILS + 1))
  _dump
  return 1
}

# select_list_row <wanted-substring> [max] — like position_list_row, but
# confirms the highlighted row with Enter.
select_list_row() {
  position_list_row "$1" "${2:-30}" || return 1
  key Enter
  return 0
}

# tree_to <substring> [max] — walk the tree cursor down to a row.
tree_to() {
  local want="$1" max="${2:-30}" i=0 r
  while [ "$i" -le "$max" ]; do
    r="$(tree_row)"
    case "$r" in
      *"$want"*)
        echo "tree: $r"
        return 0
        ;;
    esac
    key j
    i=$((i + 1))
  done
  _say "FAIL  tree cursor never reached '$want' (last row: $r)"
  FAILS=$((FAILS + 1))
  _dump
  return 1
}

# tree_up_to <substring> [max] — walk the tree cursor up to a row.
tree_up_to() {
  local want="$1" max="${2:-30}" i=0 r
  while [ "$i" -le "$max" ]; do
    r="$(tree_row)"
    case "$r" in
      *"$want"*)
        echo "tree: $r"
        return 0
        ;;
    esac
    key k
    i=$((i + 1))
  done
  _say "FAIL  tree cursor never reached '$want' going up (last row: $r)"
  FAILS=$((FAILS + 1))
  _dump
  return 1
}

# ── Summary ──────────────────────────────────────────────────────────────────

summary() {
  _say ""
  _say "──── e2e summary ────"
  _say "checks: $STEPS   failures: $FAILS"
  if [ "$FAILS" -eq 0 ]; then
    _say "RESULT: PASS"
    return 0
  fi
  _say "RESULT: FAIL"
  return 1
}
