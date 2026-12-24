#!/usr/bin/env bash
# Full E2E run for cli_adventure_sheet: isolated backend + tmux-driven TUI.
#
# Exits non-zero when any assertion fails. Cleans up everything it started.
#
# Usage: scripts/e2e/run.sh
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
# shellcheck source=lib.sh
. "$HERE/lib.sh"

API_PORT="${E2E_API_PORT:-8081}"
API_URL="http://localhost:${API_PORT}/api/v1"


# The trap must not swallow the script's status, so it re-exits with $?.
cleanup() {
  local code=$?
  _say ""
  _say "──── post-run checks ────"
  # Check that user's real dirs were not modified during run (skip if run never started)
  if [ -n "${START_TS:-}" ]; then
    SAFE=1
    for d in "$HOME/.cache" "$HOME/.config" "$HOME/.local/share"; do
      if [ -d "$d" ]; then
        if find "$d" -type f -newermt "$START_TS" -path '*cli-adventure-sheet*' 2>/dev/null | grep -q .; then
          _say "FAIL: file in $d modified during run"
          find "$d" -type f -newermt "$START_TS" -path '*cli-adventure-sheet*' 2>/dev/null | sed 's/^/  /'
          SAFE=0
        fi
      fi
    done
    if [ "$SAFE" -eq 1 ]; then
      _say "PASS: no user dir files modified during run"
    else
      # A leak into the user's real dirs must fail the run, not just warn.
      code=1
    fi
  else
    _say "SKIP: run did not reach the point of writing user dirs"
  fi

  # Verify XDG dirs have the expected files
  _say "──── XDG verification ────"
  _say "XDG_CACHE_HOME: $(ls -A "${XDG_CACHE_HOME:-/nonexistent}" 2>/dev/null | wc -l) entries"
  _say "XDG_CONFIG_HOME: $(ls -A "${XDG_CONFIG_HOME:-/nonexistent}" 2>/dev/null | wc -l) entries"
  _say "XDG_DATA_HOME: $(ls -A "${XDG_DATA_HOME:-/nonexistent}" 2>/dev/null | wc -l) entries"
  if [ -n "${XDG_DATA_HOME:-}" ] && find "$XDG_DATA_HOME/cli-adventure-sheet/servers" -name builder_draft.json 2>/dev/null | grep -q .; then
    _say "PASS: builder_draft.json in XDG_DATA_HOME"
  else
    _say "FAIL: builder_draft.json NOT in XDG_DATA_HOME"
    code=1
  fi

  # Docker ps before cleanup
  _say "──── docker ps (should be only cad_e2e_pg) ────"
  docker ps -a --filter name=cad_e2e_pg --format '{{.Names}}	{{.Status}}'

  _say "──── cleanup ────"
  stop
  "$HERE/backend.sh" down

  # Remove isolated target dir
  if [ -n "${TARGET_DIR:-}" ] && [ -d "$TARGET_DIR" ]; then
    rm -rf "$TARGET_DIR"
    _say "removed TARGET_DIR=$TARGET_DIR"
  fi

  exit $code
}
trap cleanup EXIT INT TERM

# ── Environment ──────────────────────────────────────────────────────────────

_say "──── setup ────"
"$HERE/backend.sh" up || { _say "backend setup FAILED"; exit 1; }
E2E_ROOT="$(cat /tmp/cad_e2e_root)"

# Record timestamps before run to detect any writes to user dirs
START_TS="$(date -Iseconds)"

# The API base URL is baked in at compile time (`option_env!("API_URL")`), so
# the test binary is built against the scratch port. XDG dirs are redirected so
# the user's real cache/config/data are never written.
# Build in an isolated target dir so the user's target/ is untouched.
TARGET_DIR="$(mktemp -d /tmp/cad_e2e_target.XXXXXX)"
_say "CLI build in isolated TARGET_DIR=$TARGET_DIR"
( cd "$REPO" && API_URL="$API_URL" CARGO_TARGET_DIR="$TARGET_DIR" cargo build --release >/dev/null 2>&1 ) \
  || { _say "CLI build FAILED"; exit 1; }
_say "CLI built against $API_URL in $TARGET_DIR"

export XDG_CACHE_HOME="$E2E_ROOT/cache"
export XDG_CONFIG_HOME="$E2E_ROOT/config"
export XDG_DATA_HOME="$E2E_ROOT/data"
export XDG_STATE_HOME="$E2E_ROOT/state"

# ── Login ────────────────────────────────────────────────────────────────────

_say ""
_say "── login ──"
start "XDG_CACHE_HOME=$XDG_CACHE_HOME XDG_CONFIG_HOME=$XDG_CONFIG_HOME XDG_DATA_HOME=$XDG_DATA_HOME XDG_STATE_HOME=$XDG_STATE_HOME ${TARGET_DIR}/release/cli-adventure-sheet"
assert_screen_contains "Login" "login screen"

send "e2e@example.invalid"
wait_for "e2e@example.invalid" 5
key Tab
send "E2ePassw0rd!23"
key Enter
wait_for "Your Characters" 25
assert_screen_contains "Your Characters" "logged in"
assert_screen_not_contains "Auth failed" "no auth error"

# ── Class: Wizard [XPHB], level 3, Evoker ────────────────────────────────────

_say ""
_say "── class ──"
key n                        # new character (no delete: each run has a fresh XDG root)
wait_for "1. Class" 15
assert_screen_contains "1. Class" "builder opened"

send "wizard"
wait_for "Wizard [XPHB]" 10
assert_screen_contains "Wizard [XPHB]" "Wizard [XPHB] listed"
# The API orders same-named rows only by name, so the position of the
# XPHB wizard is not stable between runs, and the class list renders
# without a ">>" cursor. Walk the list cursor until the Info pane shows
# the 2024 traits, then confirm the row with Enter.
select_class_xphb 10
assert_screen_contains "Wizard — Class Traits" "XPHB Wizard preview"
sleep 1.0
# Return focus to the class list (focus_index=0). The + and s keys only
# work there; at focus_index=0 printable chars go to the search box, but
# + and s are intercepted by the level/subclass handlers first.
key Left
sleep 0.3

# CONFIRM the highlighted XPHB row with Enter. This is what loads the
# XPHB class detail (the Scholar feature + the Expertise slot) and sets
# builder.class_id. Without it the tree renders the PHB Wizard (no
# Scholar row) and the subclass picker lists the PHB subclasses.
key Enter
sleep 1.0
wait_for "Wizard — Class Traits" 10
assert_screen_contains "Wizard — Class Traits" "XPHB class detail loaded"

# Level up to 3 with + presses (each triggers save_draft + manifest refresh).
key +
sleep 0.8
key +
sleep 0.8
key +
sleep 0.8

# The subclass picker auto-opens when the unlock level is reached. It has
# NO search box: typed letters are swallowed by the modal handler, so walk
# the highlighted row down to Evoker and confirm with Enter.
if screen | grep -qF "Choose Wizard Subclass"; then
  _say "PASS  subclass picker opened at level 3"
  STEPS=$((STEPS + 1))
  pick_in_modal "Choose Wizard Subclass" "Evoker" 8
  sleep 0.8
else
  key s
  sleep 0.8
  wait_for "Choose Wizard Subclass" 15
  pick_in_modal "Choose Wizard Subclass" "Evoker" 8
  sleep 0.8
fi
wait_for "Level: 3" 10
assert_screen_contains "Level: 3" "level 3 reached"
assert_screen_contains "Subclass: Evoker" "Evoker subclass chosen"
wait_for "Scholar" 15
assert_screen_contains "Scholar" "Scholar feature rendered"
assert_screen_contains "Expertise — Slot 1/1" "expertise slot under Scholar"

# Two class skills: History (slot 1) and Arcana (slot 2).
key Right                      # focus the progression tree
tree_to "Skill Proficiency — Slot 1" 8
key Enter                      # open Skill Proficiency — Slot 1
wait_for "Skill Proficiency — Slot 1" 10
pick_in_modal "Skill Proficiency" "History" 8
sleep 0.5
assert_screen_contains "[ History ]" "first class skill picked (History)"

tree_to "Skill Proficiency — Slot 2" 4
key Enter                      # open Skill Proficiency — Slot 2
wait_for "Skill Proficiency — Slot 2" 10
pick_in_modal "Skill Proficiency" "Arcana" 8
sleep 0.5
assert_screen_contains "[ Arcana ]" "second class skill picked (Arcana)"

# The level-2 Expertise slot sits directly under the Scholar feature header.
tree_to "Expertise — Slot 1/1" 6
key Enter
sleep 0.5
wait_for "Expertise — choose" 15
assert_screen_contains "Expertise — choose" "expertise picker opened"
# Scope the assertion to the picker box: the tree behind it also shows
# "Expertise", and the pane behind would answer "contains History" anyway.
assert_modal_contains "Expertise" "History" "expertise picker offers History"
assert_modal_contains "Expertise" "Arcana" "expertise picker offers Arcana"
assert_modal_not_contains "Expertise" "Stealth" "non-Scholar skill not offered"
key Enter                       # pick the highlighted row (History)
sleep 0.5
assert_screen_contains "Expertise: History" "expertise picked"
assert_screen_not_contains "No expertise available" "no bogus expertise message"

key Left                       # back to the class list; Tab confirms from here
key Tab                        # confirm the class step
wait_for "2. Background" 20
assert_screen_contains "Select Background" "background step reached"

# ── Background: Acolyte [XPHB], XPHB-only filter ─────────────────────────────

_say ""
_say "── background ──"
send "aco"
wait_for "Acolyte" 10
assert_screen_contains "Acolyte [XPHB]" "Acolyte XPHB badge"
assert_screen_contains "Acolyte [PHB]" "Acolyte PHB badge alongside it"

# The background step has NO key that moves focus off the search box
# (step_background.rs has no KeyCode::Tab arm), so `builder.focus_index`
# stays 0 and the `x` toggle is unreachable there (BUG: the XPHB-only
# filter cannot be turned on in the Background step). Assert what the app
# really does instead of pretending the filter works.
key Right
sleep 0.3
key x                          # lands in the search box (focus_index == 0)
sleep 0.5
assert_screen_contains "acox" "x lands in the background search box (filter unreachable)"
# Clear the stray 'x' so the search is exactly 'aco'.
key BSpace
sleep 0.4
assert_screen_not_contains "acox" "background search restored"

# Select Acolyte [XPHB]: walk the list rows to the XPHB entry.
key Down
sleep 0.4
assert_screen_contains "Acolyte [XPHB]" "Acolyte XPHB still listed"
key Enter
sleep 0.8
# Acolyte [XPHB] grants an Origin Feat -> pick one, then advance.
if screen | grep -qF "Choose Origin Feat"; then
  _say "PASS  origin feat modal opened"
  STEPS=$((STEPS + 1))
  send "alert"
  sleep 0.5
  pick_in_modal "Choose Origin Feat" "Alert" 6
  sleep 0.5
  assert_screen_contains "Alert" "origin feat picked"
fi
key Enter                      # confirm the background step
wait_for "3. Species" 20
assert_screen_contains "Species" "species step reached"

# ── Species: Elf [XPHB] + lineage ────────────────────────────────────────────

_say ""
_say "── species ──"
send "elf"
wait_for "Elf [XPHB]" 10
assert_screen_contains "Elf [XPHB]" "Elf XPHB listed"
# The API orders same-named rows only by name, so the index of Elf [XPHB]
# is not stable between runs. Walk the list cursor (both directions) until
# the rendered ">> " marker sits on the Elf [XPHB] row.
select_list_row "Elf [XPHB]" 30
sleep 1.2
# The XPHB lineages are marked with "├≡" (PHB subraces use "├─").
assert_screen_contains "├≡" "XPHB lineage rows visible"
# Pick Wood Elf (no cantrip sub-choice, so the flow is deterministic).
select_list_row "Wood Elf" 8
sleep 1.2
assert_screen_contains "Wood Elf" "Wood Elf lineage chosen"
wait_for "Select your lineage choices" 15
# Sub-picker: spellcasting ability (int/wis/cha).
key Enter                      # accept the first option of the ability picker
sleep 1.2
assert_screen_contains "Spellcasting Ability: Intelligence" "spellcasting ability chosen"
key Enter                      # advance to Languages
wait_for "4. Languages" 20
assert_screen_contains "(0/2)" "title starts at (0/2)"
assert_screen_contains "exactly 2 language(s)" "info agrees on 2"

key Enter                      # must be rejected with nothing chosen
wait_for "must select exactly 2" 5
assert_screen_contains "4. Languages" "Enter rejected before choosing"

key Space                      # first language
key Down
key Space                      # second language
wait_for "(2/2)" 5
assert_screen_contains "(2/2)" "title reaches (2/2)"

key Enter
wait_for "5. Abilities" 20
assert_screen_contains "Abilities" "abilities step reached"

# ── Abilities: Manual mode, +/-, typed digits (1..=30) ───────────────────────

_say ""
_say "── abilities ──"
key Tab                        # Standard Array -> Point Buy
sleep 0.4
key Tab                        # Point Buy -> Manual Entry
wait_for "Manual" 5
assert_screen_contains "Manual" "manual entry mode selected"

# STR: 8 -> 15 with + presses
for _ in 1 2 3 4 5 6 7; do key +; done
sleep 0.5
assert_screen_contains "STR      15" "STR raised to 15 with +"
# Lower bound: - never goes below 1 (1..=30 rule)
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14; do key -; done
sleep 0.5
assert_screen_contains "STR       1" "STR clamped at 1 with -"
# Upper bound: + never goes above 30
for _ in $(seq 1 40); do key +; done
sleep 0.8
assert_screen_contains "STR      30" "STR clamped at 30 with +"
# Type a value and confirm with Enter: 12 (within 1..=30).
# NOTE: Enter in this step applies the buffered score AND advances to
# Equipment, so the score is asserted on the Equipment screen (the Summary
# panel on that screen still shows the ability table).
for _ in $(seq 1 40); do key -; done
sleep 0.8
send "12"
sleep 0.5
key Enter
wait_for "6. Equipment" 20
assert_screen_contains "Equipment" "equipment step reached"

# ── Equipment: Option B (starting gold) ─────────────────────────────────────

_say ""
_say "── equipment ──"
key Right                      # select Option B
sleep 0.6
assert_screen_contains "Option B: Starting Gold (Selected)" "gold option selected"
key Enter                      # confirm -> Summary
wait_for "7. Summary" 20
assert_screen_contains "Summary" "summary step reached"
# The ability table is rendered on the Summary screen; the typed value must
# be there (12 was typed and confirmed with Enter in the Abilities step).
assert_screen_contains "STR: 12" "STR set to 12 by typed digits"
assert_screen_contains "DEX: 8 " "DEX kept at 8"

# ── Summary: name + personality + submit ────────────────────────────────────

_say ""
_say "── summary ──"
send "E2E Evoker"
sleep 0.5
key Tab
sleep 0.3
send "Curious scholar"
sleep 0.5
assert_screen_contains "E2E Evoker" "name typed"
key Enter                      # submit
sleep 2
if screen | grep -qF "Submission Failed"; then
  _say "FAIL  submission failed"
  FAILS=$((FAILS + 1))
  _dump
else
  _say "PASS  submission accepted (no failure screen)"
  STEPS=$((STEPS + 1))
fi

summary
exit $?
