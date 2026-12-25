# Homebrew and Chocolatey

A `v*` tag also sends the new version to a Homebrew tap and to Chocolatey. Each
needs one secret in the GitHub environment `aur`, which only accepts `v*` tags.
Without its secret the job only prints a warning, and you can run that job again
later. For the AUR, see [aur/README.md](aur/README.md).

## Homebrew, for macOS

1. Create a public repository named `homebrew-tap`, with a README so that it has
   a branch. The name matters: Homebrew turns `webstriiix/tap` into it.
2. Create a key without a passphrase:

   ```bash
   ssh-keygen -t ed25519 -N "" -C "homebrew-tap" -f ~/.ssh/homebrew-tap
   ```

3. In `homebrew-tap`, open Settings, Deploy keys, add the content of
   `~/.ssh/homebrew-tap.pub` and tick "Allow write access".
4. In this repository, open Settings, Environments, `aur`, and add a secret named
   `HOMEBREW_TAP_KEY` with the whole content of `~/.ssh/homebrew-tap`.
5. Delete both files.

## Chocolatey, for Windows

1. Create an account on <https://community.chocolatey.org>.
2. Copy the API key from your account page there.
3. In the environment `aur`, add it as a secret named `CHOCOLATEY_API_KEY`.

Chocolatey checks every version before people can install it. Moderators may ask
for changes by email and on the page of the package.

Until the first version is approved, Chocolatey refuses newer ones. The job then
prints a warning; run it again after the approval.
