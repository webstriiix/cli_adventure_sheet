# Adventure Sheet for Android

The character sheet on a phone, built with [Dioxus](https://dioxuslabs.com). It
uses the rules, data, and server access of the terminal app, from
[`crates/core`](../crates/core), and needs the same server and account.

You can open a character, take damage, heal, and mark inspiration and death
saves. Everything else on the sheet can only be read for now, and characters are
created in the terminal app.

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
