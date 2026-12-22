# CLI Adventure Sheet

A terminal-based D&D 5e character sheet manager built with Rust and [Ratatui](https://github.com/ratatui/ratatui).

## Features

- **Character Creation Wizard** — Step-by-step builder covering race, class, ability scores, background, equipment, and spells
- **Character Import** — Load a finished character from a JSON file (see below)
- **Character Sheet** — Organized tabs for stats, skills, features, spells, inventory, background, and notes
- **Combat Tracking** — Death saves, spell slots, hit dice, conditions, and concentration
- **Compendium Browser** — Browse classes, races, spells, items, monsters, backgrounds, and feats
- **Multiclassing** — Full support for multiple classes per character
- **Inventory & Equipment** — Manage gear, weapons, armor, and items
- **Level Up** — XP tracking with ASI and feat selection
- **Authentication** — Account system for syncing characters across devices

## Supported Content

In this version the CLI app primarily supports:

- **Class** — Paladin and Tamer
- **Background** — Soldier and Sage
- **Species** — Human

## Requirements

- Rust 1.93.0+ (2024 edition)
- A running instance of the Adventure Sheets API backend

## Installing on Arch Linux

The package files are attached to every
[release](https://github.com/webstriiix/cli_adventure_sheet/releases) as
`PKGBUILD`. Save `PKGBUILD` in an empty folder and run
`makepkg -si` there. It installs the finished program, so nothing is compiled.

## Building

```bash
cargo build --release
```

To embed a custom API URL at compile time:

```bash
API_URL="https://your-server.com/api/v1" cargo build --release
```

Without `API_URL`, the app asks for the server address the first time it starts.

## Usage

```bash
cargo run
```

Or run the compiled binary directly:

```bash
./target/release/cli_adventure_sheet
```

## Choosing a server

The first time it starts, the app asks for the address of your Adventure Sheets
backend, such as `https://dnd.example.com` or `localhost:8080`. It checks that
the server answers, saves the address, and continues to the login screen. It
never asks for database credentials.

- To change the server, press `F3` on the login screen or `S` on the character
  list.
- Login, offline characters, and the unfinished builder draft are kept
  separately for each server, so you can switch back without logging in again.
- `CAD_API_URL` overrides the saved address for one run:
  `CAD_API_URL=https://test.example.com cli_adventure_sheet`.
- The address is stored in `~/.config/cli-adventure-sheet/config.json` on Linux.

## Logs

Logs are kept in `~/.local/state/cli-adventure-sheet` on Linux. A log that
grows past 1 MB is moved to `<name>.old`. Only your user can read them, but they
contain character data, so look through them before sharing.

## Importing a character

On the character list, press `I`, type the path of a JSON file, and press
`Enter`. The app checks the file first and shows a summary; nothing is created
until you press `Enter` again.

```json
{
  "format": "cli_adventure_sheet.character",
  "version": 1,
  "character": {
    "name": "Example",
    "race": { "name": "Elf", "source_slug": "XPHB" },
    "race_lineage": { "lineage_name": "High Elf", "spellcasting_ability": "int" },
    "background": { "name": "Sage", "source_slug": "XPHB" },
    "classes": [
      {
        "class": { "name": "Wizard", "source_slug": "XPHB" },
        "subclass": { "short_name": "Evoker", "source_slug": "XPHB" },
        "level": 3,
        "is_primary": true
      }
    ],
    "abilities": { "str": 8, "dex": 14, "con": 14, "int": 17, "wis": 12, "cha": 10 },
    "hit_points": { "max_hp": 20, "current_hp": 20, "temp_hp": 0 },
    "coins": { "gp": 13 },
    "languages": ["Common"],
    "skills": [{ "skill": "arcana", "level": "expertise", "source": "background" }],
    "tools": [{ "name": "Calligrapher's Supplies", "source": "background" }],
    "spells": [{ "name": "Shield", "source_slug": "XPHB", "is_prepared": true }],
    "inventory": [{ "item": { "name": "Robe", "source_slug": "XPHB" }, "quantity": 1 }],
    "notes": "Free text"
  }
}
```

- Classes, species, spells, and items are matched by name and source in your own
  compendium. A missing class, subclass, species, lineage, background, or feat
  stops the import. Missing spells and items are listed and left out.
- `abilities` and `hit_points` are the final values, with every bonus included.
- Exactly one class must have `is_primary` set to `true`.
- A spell can have a `source` (`class`, `subclass`, `feat`, `species` or
  `manual`) and a `source_name`, such as the subclass short name. The same spell
  from two sources is saved twice. Leave `source` out when you do not know it.
- `weapon_proficiencies` takes `[{ "name": "Rapier" }]`, and `weapon_masteries`
  takes `[{ "weapon": "Dagger" }]`.
- `feats` lists the feats from anywhere else, with a `source` of `species`,
  `class` or `level`: `[{ "name": "Alert", "source_slug": "XPHB", "source": "species" }]`.
- `optional_features` lists Eldritch Invocations and Metamagic options with the
  class that has them:
  `[{ "name": "Eldritch Mind", "source_slug": "XPHB", "class": "Warlock" }]`.
- A spell can be `always_prepared`. One that a class option grants takes
  `"source": "optional_feature"` and the name of the option as `source_name`,
  such as `"Armor of Shadows"`. It goes away when the option does.
- `size` is the size picked for a species that offers several, such as
  `"Medium"`.
- `background_feat` can have a `chosen_ability`, such as `"int"`.
- Past ability score choices are not saved, because `abilities` already
  includes them.
- If a step fails, the half-created character is deleted again.

## License

Business Source License 1.1 — converts to MIT on 2030-01-01. See [LICENSE](LICENSE) for details.

## Disclaimer

This project is an unofficial fan-made tool and is not affiliated with
Wizards of the Coast or D&D Beyond.

No copyrighted game content is included in this repository.
Users must provide their own JSON data files for races, classes,
spells, and other game data.
