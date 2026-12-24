# PROJECT_CONTEXT.md
> Persistent working memory for all development sessions.
> Last updated: 2026-07-19

---

## 1. Project Overview & Vision

**CLI Adventure Sheet** is a terminal-based D&D 5e character sheet manager inspired by D&D Beyond's character creation experience. It is a two-component system:

| Component | Technology |
|---|---|
| Frontend (TUI) | Rust · `ratatui 0.30` · `crossterm 0.29` · `tokio` |
| Backend (API) | Rust · `axum` · `sqlx` · `postgresql` |

The frontend binary (`cli_adventure_sheet v0.5.1`, edition 2024) communicates with the backend over HTTP. The backend API URL is embedded at compile time via the `API_URL` env var (default: `http://localhost:8080/api/v1`).

**Supported Content (current version)**
- Classes: Paladin, Tamer
- Backgrounds: Soldier, Sage
- Species: Human

---

## 2. Full Directory Layout

```
cli_adventure_sheet/
├── Cargo.toml                    # The CLI, and the workspace
├── PROJECT_CONTEXT.md            # ← This file
├── README.md
├── API_DOCUMENTATION.md          # Full backend API reference
├── crates/core/src/              # ★ adventure_sheet_core: no terminal, no Bevy.
│   │                             #   Shared with other apps, such as mobile
│   ├── state.rs                  # Core: account, open character, compendium
│   ├── sheet/                    # What a sheet shows and what changes on it:
│   │                             #   actions, rolls, combat, spells, items, feats,
│   │                             #   levels, multiclassing, edits
│   ├── builder/                  # Choices of a new character, and saving them
│   ├── import.rs                 # Characters from a JSON file
│   ├── refresh.rs                # Saved copies and updates in the background
│   ├── models/                   # Server data, rules, feature interpreter
│   ├── client/                   # HTTP client (reqwest wrappers)
│   ├── utils/                    # Storage, folders, logs, weapon helpers
│   └── test_env.rs               # Temporary folders for tests (`test-support`)
├── crates/dice/src/              # adventure_sheet_dice: looks and physics of the
│                                 #   3D dice, without a renderer
└── src/                          # The CLI
    ├── main.rs                   # Entry point
    ├── app/                      # App (derefs to Core) and what is on screen:
    │   │                         #   cursors, popups, the dice table
    │   ├── ui_state.rs           # State of the screens
    │   ├── builder_ui.rs         # Cursors and searches of the builder
    │   └── events/               # Keyboard handlers
    ├── dice_scene/               # 3D dice
    ├── headless/                 # Scenario driver (`headless` feature)
    ├── ui/                       # Rendering — zero D&D math
    └── widgets/                  # Reusable terminal widgets
```

---

## 3. The 5-Step Character Creation Wizard

The wizard is driven by `CharacterCreationStep` and rendered through `src/ui/builder/`. The choices live in `BuilderState` (`crates/core/src/builder/state.rs`), the cursors in `BuilderUi` (`src/app/builder_ui.rs`).

### Step 1 — Class (`step_class.rs`)
- Split-pane: class list (left) + Level Progression table (right)
- `TableState` (`progression_table_state`) scrolls the 1–20 level table
- `+` / `-` keys adjust `BuilderState.level` (clamped 1–20)
- At level 3+: `show_subclass_modal = true` opens subclass picker overlay
- `subclass_list_state: ListState` drives the modal

### Step 2 — Background (`step_background.rs`)
- Character identity: Name, Alignment
- Background selection with pop-up modals for Origin Feats
- `show_feat_modal` flag + `feat_list_state` drive the feat picker overlay
- Background ability bonuses (`bg_ability_bonuses: [i32; 6]`) from XPHB rules
- Multi-step ability choice flow: `bg_ability_choices`, `bg_ability_step`, `bg_ability_focus`

### Step 3 — Species (`step_race.rs`)
- Nested lineage: top-level species → lineage (e.g. Elf → Drow/High/Wood)
- `show_lineage_menu` flag + `lineage_list_state` for nested dropdown
- Level 1/3/5 trait unlock progression table display
- `species_id`, `lineage_id` / `subrace_id` stored in `BuilderState`

### Step 4 — Abilities (`step_abilities.rs`)
- Three methods: `AbilityMethod::{StandardArray, PointBuy, Manual}`
- Direct numeric entry (valid range 3–20 for Manual)
- Live modifier display: `floor((score - 10) / 2)` — **calculated in `models/` not UI**
- `ability_scores: [i32; 6]`, `ability_cursor: usize` in `BuilderState`

### Step 5 — Equipment (`step_equipment.rs`)
- Side-by-side comparison: **Option A** (starting equipment bundle) vs **Option B** (starting gold)
- `equipment_option: Option<usize>` — `Some(0)` = bundle, `Some(1)` = gold
- `equipment_choices: Vec<usize>` for individual item selections within the bundle
- `starting_gold: Option<i32>` if the user picks the gold option

---

## 4. Key Data Structures

### `Core` (in `crates/core/src/state.rs`)
The account, the open character, the compendium and `builder: BuilderState`. Its methods apply the rules and save to the server. Another app holds one `Core` and draws its own screens.

### `BuilderState` (in `crates/core/src/builder/state.rs`)
The data of all wizard steps: selections, ability scores, levels. Cursors, searches and popups are in `BuilderUi` on `App.builder_ui`.

### `UiState` (in `app/ui_state.rs`)
Owns all post-creation navigation and widget state: sheet tab selection, modal open/close flags, list/table cursors for the character sheet, ASI overlays, picker overlays, and edit-character screen state. Zero D&D calculations here.

### `CharacterDraft` (re-exported from `models/character.rs`)
Serializable raw character data used for API sync across wizard steps.

### `App` (in `app/mod.rs`)
What is on screen, around `core: Core`. Implements `Deref<Target = Core>`, so `app.active_character` reads the core. A method with the same name on both moves cursors in the app and calls `app.core` for the rest.

---

## 5. Architectural Laws — MUST NOT VIOLATE

### Law 1: Clean Domain Isolation
```
models/  →  Pure Rust D&D logic
            ✗ ZERO imports from ratatui
            ✓ May use serde, uuid, chrono
```

### Law 2: Pure UI Rendering
```
ui/      →  Pure rendering and user feedback
            ✗ ZERO D&D rule math (no modifier calculations, no HP math)
            ✓ Must call Character / BuilderState methods for computed values
```

### Law 3: State Separation
```
Core          →  Data and rules, in crates/core. No cursors, popups or screens
BuilderState  →  Raw wizard selections (part of Core)
BuilderUi     →  Wizard widget state
App           →  Post-creation navigation + sheet widget state
              →  Never merge these back into a God Struct
```

### Law 4: Observability
```
Backend   →  tracing::info_span! to stdout (JSON importers, wizard handlers)
Frontend  →  log files in the user's state folder ONLY (crates/core/src/utils/logs.rs)
             ✗ NEVER println!() or eprintln!() in TUI code (garbles ratatui)
```

### Law 5: Hybrid Persistence
```
Current step  →  Works offline (in-memory BuilderState)
Step advance  →  Requires online: POST/PUT/PATCH to backend API via client/
Step resume   →  Requires online: GET draft from backend API
```

---

## 6. Testing Safety Net

All tests must pass after every change: `cargo test --workspace`

| Suite | Count | Location |
|---|---|---|
| Backend D&D math/clamping/ASI validation | 16 unit tests | `models/` |
| Backend wizard happy path | 1 integration test | `test_wizard_happy_path` |
| Frontend feature string/rule interpreters | 11 unit tests | `models/features/interpreter.rs` |

**Total: 28 tests. All must remain green.**

---

## 7. Development Workflow Rules

1. **Surgical edits only** — Never scan the full workspace or read all `.rs` files. Work on specific modules as needed.
2. **Verify after changes** — Run `cargo test --workspace` after every code modification.
3. **Token efficiency** — Read only the files relevant to the current task.
4. **No God Structs** — The 155-field `App` struct was already split. Do not re-consolidate state.
5. **Dependency discipline** — New dependencies must use pinned/exact versions in `Cargo.toml`.

---

## 8. Key Dependencies

| Crate | Version | Purpose |
|---|---|---|
| `ratatui` | 0.30.0 | TUI framework |
| `crossterm` | 0.29 | Terminal backend |
| `tokio` | 1 (rt-multi-thread, macros) | Async runtime |
| `reqwest` | 0.12 (json, rustls-tls) | HTTP client |
| `serde` / `serde_json` | 1.0.228 / 1 | Serialization |
| `uuid` | 1 (serde, v4) | Character/draft IDs |
| `chrono` | 0.4 (serde) | Timestamps |
| `thiserror` | 2 | Error types |
| `tracing` | 0.1 | Structured logging |
| `tracing-appender` | 0.2 | File-based logging (TUI → tui.log) |
| `tracing-subscriber` | 0.3 | Log subscriber setup |
| `directories` | 6.0.0 | Platform config/data dirs |
| `once_cell` | 1.20 | Lazy static initialization |

---

## 9. Screen Navigation Flow

```
Login
  └─▶ CharacterList
        ├─▶ CharacterBuilder (new character → 5-step wizard)
        │     Step 1: Class
        │     Step 2: Background
        │     Step 3: Species
        │     Step 4: Abilities
        │     Step 5: Equipment
        │     └─▶ CharacterSheet (on completion)
        ├─▶ CharacterSheet (load existing)
        │     Tabs: CoreStats | Skills | Actions | Inventory |
        │           Spells | Features | Proficiency | Background | Notes
        └─▶ EditCharacter (quick edit from list or sheet)
```

---

*This file is the authoritative session context. Update it whenever a major architectural decision is made or a new module is added.*
