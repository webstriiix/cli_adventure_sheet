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

While the server is asleep or not running, the app says so and shows the saved copy,
which cannot be changed. The button there opens the server's page in the browser,
which wakes a server on free hosting, and the app loads again once it is up. Notes
that could not be sent stay on the phone until then.

## Themes

The player picks a theme on the list of characters or under More, and it is kept on
the phone. `Poster` is loud, slanted, and in the color of the character's class;
`Plain` is calm and dark. "Fewer animations" turns off what moves, and so does the
setting of the phone.

All themes share the same screens. A theme is a style sheet and an entry in
[`src/theme.rs`](src/theme.rs), and runs no code:

1. Copy [`assets/themes/plain.css`](assets/themes/plain.css). It holds only
   variables: colors, corners, and the font. A test checks that none is missing.
2. Add it to `THEMES`, with its fonts as WOFF2 files if it has any. The page loads
   nothing from the internet.
3. To go further, write rules after the variables. They come after the layout in
   `assets/main.css`, so they can change it. `.app` has the class of the character
   in `data-class` and `low`, `half` or `good` in `data-health`.
4. To draw something when the player is hurt, rolls a 20, rests, or changes tabs,
   style the `.moment` elements from
   [`src/screens/moment.rs`](src/screens/moment.rs). Each has four empty `b`
   elements to shape, and most have a text. Without rules they stay hidden.

5. Choose how the 3D dice are shown with `dice` in `THEMES`. `DiceShow::Table` rolls
   solid dice over the screen, above a panel with the result. `DiceShow::Stage` turns
   large dice of paper to the player. Their colors are `--die`, `--die-deep`, and
   `--die-dark` for the sides, `--die-top` for the side with the result, `--die-ink`,
   `--die-top-ink`, and `--die-line`. `--die-font` is the font of their numbers.
   They stop a bit above the middle of `#dice-table`, so make that as high as the
   screen, and place `.dice-total` and `.dice-verdict`, which only this kind needs.

Only add fonts, drawings, and names that may be shared freely.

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
