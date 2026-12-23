# Adventure Sheet for Android

The character sheet on a phone, built with [Dioxus](https://dioxuslabs.com). It
uses the rules, data, and server access of the terminal app, from
[`crates/core`](../crates/core), and needs the same server and account.

The sheet has the tabs of the terminal app: stats and skills, actions, spells,
items, features and traits, proficiencies, background, and notes. You can change
what changes during play: hit points, death saves, inspiration, conditions, rests,
spell slots, prepared spells, concentration, limited uses, equipped items, coins,
and notes. Creating a character, levelling up, and adding spells or items is
done in the terminal app.

A number in a red frame rolls dice when tapped: skills, saves, abilities,
initiative, attacks, and spells. The button in the top bar rolls any dice. The
dice roll in 3D over the screen and end on the value that was rolled. A death save
and a hit die change the sheet; spell slots and limited uses are spent by hand.
[`crates/dice`](../crates/dice) works out the way of the dice, and
`assets/dice.js` draws it with WebGL.

## Trying the screens on a computer

This opens the same screens in a window. On Linux it needs WebKitGTK 4.1.

```bash
cd mobile
cargo run --features desktop
```

The window uses the saved server and login of the terminal app, if there are any.
`python3 smoke/fake_server.py 8099` starts a server with made-up characters at
`localhost:8099`; the password is `secret`, with any email address.

## Building an APK

The `Android` workflow on GitHub builds one for every change. To do it yourself,
install `dx` 0.7.10, Java 17, and the Android SDK with an NDK, then run
`./build-apk.sh`. The result is not signed, and a phone only installs a signed
APK:

```bash
apksigner sign --ks your-key.jks --out app.apk adventure-sheet-*-unsigned.apk
```
