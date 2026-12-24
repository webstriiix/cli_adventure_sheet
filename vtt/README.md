# Adventure Table

A 3D virtual tabletop, as a prototype: one map, a camera that turns around it, and
creatures that move and fight in turns. It is a workspace of its own, so building the
CLI does not build it.

```
cargo run --release              # play
cargo run --release -- --low     # with fewer effects
cargo run --release -- --help
```

The first build takes several minutes, because of Bevy. On Linux it needs the
development packages of ALSA, udev, Wayland and xkbcommon.

## Controls

| | |
|---|---|
| Right or middle mouse button, `Q`, `E` | turn the camera |
| Wheel | nearer and farther |
| `W` `A` `S` `D`, arrows | move the camera |
| `F` | look at whose turn it is |
| Click on a blue square | walk there |
| Click on an enemy with a red ring | attack |
| `1` to `4`, then click | use that ability |
| `Space` | end the turn |
| `L` | full or light effects |

Before the fight, the GM chooses creatures on the left and clicks squares to place
them, or clicks one on the board to move or remove it.

## How it is built

- `crates/table`: the map, the turns and the fight, without graphics. A `Host` takes
  commands, rolls the dice, and answers with events that hold every result. A copy of
  the battle that takes in the same events stays equal to that of the host, which a test
  checks. Players on other devices will work that way: commands go to the host, events
  come back.
- `src`: the app, in Bevy. It shows the events one after the other, and never changes the
  battle itself.

Everything is 5e-like, but simple: walking, dashing and disengaging, attacks of
opportunity, half cover, line of sight, disadvantage for shooting next to an enemy,
critical hits, and spells that hit an area. A creature at 0 hit points is out.

## Maps

A map is a text file such as `assets/maps/crypt.map`; `--map FILE` opens another one.

```
name The Cellar
thing b barrel_large low
ground
#######
#.....#
#.....#
#######
things
#######
#@.b.!#
#.....#
#######
```

- `thing LETTER MODEL BLOCK` names something that stands around. The model is a file in
  `assets/models/dungeon`. `low` stops movement and gives cover, `high` also stops sight,
  `none` stops nothing.
- In `ground`, `#` is wall and `.` is floor. A digit is a higher floor: `4` is 5 feet up.
  A stair is `1` and `3` in two rows, two squares wide.
- In `things`, `@` is where the party starts, `!` where foes start.

## Models and fonts

All models are by [Kay Lousberg](https://www.kaylousberg.com) (KayKit Adventurers,
Skeletons and Dungeon Remastered), CC0. `tools/shrink_glb.py` took the unused
animations out of the characters. The fonts are Barlow Condensed and Abril Fatface, OFL.
The licenses are in `assets/licenses`.
