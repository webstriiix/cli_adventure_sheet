# Publishing to the AUR

The package `cli-adventure-sheet-bin` installs the finished program from a
GitHub release.

## Make a release

Set the same version in `Cargo.toml`, `Cargo.lock` and `PKGBUILD`, merge, then
tag `main`:

```bash
git switch main
git pull
git tag v0.8.0
git push origin v0.8.0
```

The Release workflow runs the tests, builds the program, installs the package in
a clean Arch container, publishes the GitHub release with the programs for
Linux, Windows and macOS, and sends `PKGBUILD` and `.SRCINFO` to the AUR.

If only the last job fails, fix the cause and choose "Re-run failed jobs". The
release itself stays as it is.

## Set up the key once

The workflow signs in to the AUR with a key of its own. Anyone who can push a
`v*` tag can use it, so do not reuse a personal key.

1. Create the key, without a passphrase:

   ```bash
   ssh-keygen -t ed25519 -N "" -C "github-actions cli-adventure-sheet" -f ~/.ssh/aur-actions
   ```

2. On <https://aur.archlinux.org>, open My Account and add the content of
   `~/.ssh/aur-actions.pub` on a new line under SSH Public Key. Keep the keys
   that are already there.
3. On GitHub, open Settings, Environments, and create an environment named
   `aur`. Under "Deployment branches and tags", choose "Selected branches and
   tags" and add a tag rule `v*`.
4. In that environment, add a secret named `AUR_SSH_KEY` with the whole content
   of `~/.ssh/aur-actions`.
5. Delete both files. A lost key is replaced by a new one.

To take the access away, remove the key from the AUR account.

## Send it by hand

```bash
git clone ssh://aur@aur.archlinux.org/cli-adventure-sheet-bin.git
cd cli-adventure-sheet-bin
base=https://github.com/webstriiix/cli_adventure_sheet/releases/latest/download
curl -fLO "$base/PKGBUILD"
curl -fL -o .SRCINFO "$base/default.SRCINFO"
makepkg -si
git add PKGBUILD .SRCINFO
git commit -m "Update to 0.8.0"
git push origin HEAD:master
```

The name and email in the commit are public.
