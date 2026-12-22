# Publishing to the AUR

The package `cli-adventure-sheet-bin` installs the finished program from a
GitHub release.

## 1. Make a release

Set the same version in `Cargo.toml` and `PKGBUILD`, merge, then tag `main`:

```bash
git tag v0.7.0
git push origin v0.7.0
```

The Release workflow runs the tests, builds the program, installs the package in
a clean Arch container, and publishes the release with `PKGBUILD` and
`default.SRCINFO` (GitHub does not accept a name that starts with a dot).

## 2. Send it to the AUR

Once: create an account on <https://aur.archlinux.org> and add your public SSH
key under My Account.

```bash
git clone ssh://aur@aur.archlinux.org/cli-adventure-sheet-bin.git
cd cli-adventure-sheet-bin
base=https://github.com/webstriiix/cli_adventure_sheet/releases/latest/download
curl -fLO "$base/PKGBUILD"
curl -fL -o .SRCINFO "$base/default.SRCINFO"
makepkg -si
git add PKGBUILD .SRCINFO
git commit -m "Update to 0.7.0"
git push origin HEAD:master
```

The first clone is empty, which is normal: the push creates the package. The
name and email in the commit are public.
