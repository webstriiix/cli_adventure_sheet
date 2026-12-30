# CLI Adventure Sheet

A D&D 5e character sheet for the terminal, built with Rust and
[Ratatui](https://github.com/ratatui/ratatui). Build a character step by step,
then play from the keyboard or with the mouse: attacks, spell slots, rests,
conditions, and inventory.

The app is a client for the
[Adventure Sheets backend](https://github.com/webstriiix/backend_adventure_sheet),
which stores your characters and game data. No public server or game data is
provided, so you need a server of your own, or an account on someone else's.

## Features

- **Character builder**: a wizard for class, background, species, languages,
  ability scores, equipment, and spells. An unfinished draft is saved, so you
  can continue later.
- **Character sheet**: nine tabs for Core Stats, Skills, Actions, Inventory,
  Spells, Features & Traits, Prof. & Training, Background, and Notes.
- **Play tracking**: damage and healing, death saves, hit dice, short and
  long rests, conditions, inspiration, spell slots, concentration, and limited-use
  features. What happens is animated, and `m` switches that off.
- **Actions**: attacks with their attack bonus and damage, plus actions, bonus
  actions, and reactions.
- **3D dice**: roll initiative, skills, saves, attacks, damage, spells, hit dice,
  and death saves, or any dice you type. The result shows the whole sum, such as
  `17 + 3 = 20`.
- **Multiclassing and levelling up**: several classes per character, with
  subclass, ability score, and feat choices.
- **Inventory**: equip and attune items, and keep track of coins.
- **Character import**: create a finished character from a
  [JSON file](#importing-a-character).
- **Printed sheet**: save the open character as a
  [PDF to print](#printing-a-character).
- **Export for the table**: save the open character as a
  [JSON file for Adventure Table](#exporting-for-a-virtual-tabletop).
- **Accounts**: characters are stored on the server, so you can open them from
  another computer. Spent uses of most class features are kept only on the
  computer where you marked them. Conditions, the Exhaustion level, and
  concentration are kept on the server too; an older server keeps them on the
  computer only.

## Supported content

The app has no fixed list of classes, species, or backgrounds. It offers what
the compendium on your server contains, including third-party content that you
import there.

How much is automated depends on the class. The builder handles Fighting Styles,
Eldritch Invocations, and Metamagic, and the sheet applies class features such
as Unarmored Defense, Fast Movement, and Aura of Protection. Some rules are not
automated yet:

- Eldritch Invocations that can be taken more than once
- the 2014 Pact Boon
- ability score increases from level 20 class features
- extra hit points from Tough and Draconic Resilience
- the choices inside the Skilled and Crafter feats

## Installing on Arch Linux

Install [cli-adventure-sheet-bin](https://aur.archlinux.org/packages/cli-adventure-sheet-bin)
from the AUR (x86_64):

```bash
yay -S cli-adventure-sheet-bin
```

Then start it:

```bash
cli-adventure-sheet
```

## Installing on Windows

For 64-bit Windows 10 or later. With [Chocolatey](https://chocolatey.org), in
PowerShell as administrator:

```powershell
choco install cli-adventure-sheet
```

Chocolatey checks every version first, so a new one can take some days to appear.

Without Chocolatey, paste this in PowerShell; it puts the app in
`%LOCALAPPDATA%\Programs\cli_adventure_sheet` and adds that folder to your `PATH`:

```powershell
$zip = "$env:TEMP\cli_adventure_sheet.zip"
$programs = "$env:LOCALAPPDATA\Programs"
Invoke-WebRequest https://github.com/webstriiix/cli_adventure_sheet/releases/latest/download/cli_adventure_sheet-windows-x86_64.zip -OutFile $zip
Expand-Archive $zip $programs -Force
$path = [Environment]::GetEnvironmentVariable("Path", "User")
if ($path -notlike "*$programs\cli_adventure_sheet*") { [Environment]::SetEnvironmentVariable("Path", "$path;$programs\cli_adventure_sheet", "User") }
```

Open a new [Windows Terminal](https://aka.ms/terminal) window and run
`cli-adventure-sheet`. Paste the same lines again to update.

## Installing on macOS

For Macs with an Apple or Intel processor. With [Homebrew](https://brew.sh):

```bash
brew install webstriiix/tap/cli-adventure-sheet
```

Without Homebrew, paste this in a terminal:

```bash
curl -fL https://github.com/webstriiix/cli_adventure_sheet/releases/latest/download/cli_adventure_sheet-macos-universal.tar.gz | tar -xz
sudo mkdir -p /usr/local/bin
sudo mv cli_adventure_sheet/cli-adventure-sheet /usr/local/bin/
```

Then run `cli-adventure-sheet`. Paste the same lines again to update.

The Terminal app of macOS 15 and older has no 24-bit color, which the dice need.
kitty, Ghostty, WezTerm and iTerm2 do.

The programs are not signed. If you download them with a browser instead, Windows
and macOS warn about an unknown developer the first time.

## Building from source

This needs Rust 1.97.1 or later.

```bash
git clone https://github.com/webstriiix/cli_adventure_sheet.git
cd cli_adventure_sheet
cargo build --release
./target/release/cli-adventure-sheet
```

To build a server address into the program:

```bash
API_URL="https://your-server.com/api/v1" cargo build --release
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
  `CAD_API_URL=https://test.example.com cli-adventure-sheet`.
- The address is stored in `config.json`, in `~/.config/cli-adventure-sheet` on
  Linux, `~/Library/Application Support/com.webstriix.cli-adventure-sheet` on
  macOS, and `%APPDATA%\webstriix\cli-adventure-sheet\config` on Windows.

## Saved copies

Characters you have opened before appear at once from a copy on your computer,
while the app gets the latest data from the server. The title says
`saved copy, updating` for that time. You can read and roll dice, but keys that
change the character wait until the server has answered, so an old copy never
overwrites newer data. The exception is a condition on an older server, which is
saved on the computer, so it can be changed as long as the update of the copy is
not running. A free server that was asleep can take a minute.
When it says that the server is asleep, press `F5`: this opens the server's page
in your browser, which wakes it, and the app loads again once the server is up.

The compendium is downloaded again when its copy is a day old. Press `R` on the
character list to update it now, for example after importing new content.

## Keys

Press `?` for a list of every key, with those of the open tab first, and type to
search it. Where text is typed, such as in the builder, press `F1`. The bottom line
of each screen shows its own keys. The most useful ones:

| Where | Key | Action |
|---|---|---|
| Login | `F2` | Switch between login and signup |
| Character list | `N` / `I` | Create / import a character |
| Character list | `Enter` | Open a character or continue a draft |
| Character list | `e` / `E` | Edit in the builder / edit the raw values |
| Sheet | `↑` `↓`, `Enter`, `Esc` | Choose a tab, open it, go back |
| Sheet | `R` | Open the list of rolls, or type dice such as `2d6+3` |
| Menu, Core Stats | `-` / `+` | Take damage / heal, or set temporary HP |
| Sheet | `x` | Save the character as a PDF, or as a JSON file for a virtual tabletop |
| Sheet | `m` | Switch the animations off or on; the right end of the bottom line shows which |
| Skills, Actions, Spells | `r` | Roll the selected row |
| Skills, Actions, Spells | `A` / `S` / `N` | Roll the selected row with advantage / disadvantage / neither |
| Roll list | `Tab` / `Shift` + `Tab` | Change the mode of every d20 roll: auto, advantage, disadvantage, neither |
| Spells, Actions | `r` on a spell | If a higher slot adds dice and you have several slot levels, pick one in the list; `1`–`9` rolls at that level |
| Dice | `Enter`, `Esc` | Skip the animation, close |
| Dice | `r`, `a` / `s` / `n` | Roll again, with advantage / disadvantage / neither |
| Dice | `d` / `c` | Roll the damage of an attack / of a critical hit |
| Dice | `v` | Switch a Versatile weapon between one and two hands |
| Core Stats | `S` / `L` | Short rest / long rest |
| Core Stats | `h`, `s` / `d`, `c` | Hit dice, death save success / failure, conditions |
| Conditions | `+` / `-` | Exhaustion level up / down, on its row (0 to 6) |
| Conditions | `K` or right click | What the selected condition does, in the rules of the character's edition |
| Core Stats | `K` or a click on SPEED | Where the speed comes from, line by line |
| Actions | `-` / `+` | Spend / recover a use |
| Spells | `1`–`9`, `Shift` + `1`–`9` | Spend / recover a spell slot (US keyboard layout) |
| Spells | `a`, `p`, `z` | Add, prepare, concentrate |
| Inventory | `a`, `e`, `t` | Add, equip, attune |
| Actions, Spells, Inventory | `K` | Show details |

On Features & Traits, `r` recovers a use, so leave the tab with `Esc` before
pressing `R`.

A death save rolled at 0 HP is marked on the sheet. A hit die is spent and heals
right away. Other rolls change nothing: spell slots and limited uses are still
spent by hand. Active conditions give advantage or disadvantage to the matching rolls
automatically; `a`, `s`, and `n` replace that choice. The speed counts the species,
its subrace and lineage, class features, feats, heavy armor without enough Strength,
Exhaustion, and the conditions that stop movement. Effects that last a short time,
such as Bladesong, are not counted yet. Exhaustion changes the rolls and the speed
too. Under the 2024 rules every d20 roll is 2 lower per level, and speed is 5 feet
lower per level. Under the 2014 rules, checks have disadvantage from level 1, and
attacks and saves from level 3. The printed sheet and the export keep the speed
without Exhaustion. A long rest takes one level off. The dice need a terminal with
24-bit color.

### Mouse

Everything on the sheet and the character list can be clicked too:

- A tab opens it, and a skill, attack, spell, ability, save or the initiative rolls it.
- The right button shows the details of a row. On a spell slot it recovers one,
  and the left button spends one.
- HP asks for damage or healing. Hit dice open a list, because rolling one spends it.
- The keys in the bottom line work as buttons, and a click beside a popup closes it.
- The wheel moves through lists, also in the character builder.

The terminal no longer selects text by itself while the app runs. Most terminals
still do with `Shift` held down.

### How the dice are drawn

[Bevy](https://bevy.org) draws the dice on the GPU, which needs a Vulkan driver on
Linux; Windows and macOS have what it needs. Without a GPU the app uses a simpler renderer of its own, and nothing else changes.
In kitty, Ghostty and WezTerm the dice roll over the whole app and bounce off the
edges of the window; other terminals, tmux, screen and Windows get a popup with block
characters. The image has a number on every face, and the
face on top is the roll; a d4 is read at its top corner. Block characters are too
coarse for that, so they show the rolled value over the die. Set `CAD_DICE` to
choose yourself:

| `CAD_DICE` | Dice |
|---|---|
| `image` | Bevy, as an image |
| `blocks` | Bevy, as block characters |
| `simple` | Without Bevy and the GPU |

`image` and `blocks` also accept a graphics driver that runs on the CPU, which is
slow.

Bevy and the graphics driver take a few hundred MiB of memory. They run in a second
process that starts with a roll and ends 20 seconds after the last one, so the first
roll after a while takes a moment longer to start.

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

## Printing a character

Press `x` on a character sheet and then `p`. The app saves
`<name> (Character Sheet).pdf` in your Downloads folder and shows where. Saving again
replaces the older file.

The pages are US Letter: the main page, features and equipment, more room for both, the
character's story, and spells. Long texts go on extra pages, and a character without
spells has no page for them. Current hit points and death saves stay empty, to fill in
with a pencil.

The story comes from lines in the Notes tab such as `Alignment: Neutral Good`, `Age: 34`,
`Ideal: ...`, `Backstory: ...`, `Allies: ...` and `Player: ...` for your own name. Other
notes are printed as they are. Only the letters of western European languages can be
printed; others lose their accents or become a question mark, and the app then says so.

The file contains the rules text that your server sends, so do not publish it when your
server has books that are not free.

## Exporting for a virtual tabletop

Press `x` on a character sheet and then `j`. The app saves `<name> (Adventure Table).json` in your
Downloads folder and shows where. In Adventure Table, choose "Import a character" and
then "Json".

The file has the numbers of this moment: hit points, armor class, speed, initiative,
saving throws, attacks, and the prepared spells that deal damage or heal, with the
spell slots that are left. Export again after a change; the newer file replaces the
older one. Eldritch Blast and similar spells count as one beam.

This is another format than that of [importing a character](#importing-a-character), so
the file cannot be imported here again.

## Logs

Logs are kept in `~/.local/state/cli-adventure-sheet` on Linux;
`cli-adventure-sheet --help` shows the folder on any system. A log that
grows past 1 MB is moved to `<name>.old`. Only your user can read them, but they
contain character data, so look through them before sharing.

## Credits

The dice physics come from [tinhorn](https://github.com/puradox/tinhorn), and
the Bevy scene is adapted from its arena (MIT or Apache-2.0).

## License

Copyright (c) 2026 Surya Wiguna (WebStriix)

Adventure Sheets is licensed under either of

- [Apache License, Version 2.0](LICENSE-APACHE)
- [MIT license](LICENSE-MIT)

at your option (`MIT OR Apache-2.0`). The license covers the code only. No game
data comes with it, see the [Disclaimer](#disclaimer).

Versions up to 0.9.0 were released under the Business Source License 1.1, and
0.10.0 and 0.10.1 under the GNU Affero General Public License, version 3. Each
keeps the terms in its own `LICENSE` file.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

## Disclaimer

This project is an unofficial fan-made tool and is not affiliated with
Wizards of the Coast or D&D Beyond.

No copyrighted game content is included in this repository. You provide your own
JSON data files for classes, species, spells, and other game data, and import
them into your server.
