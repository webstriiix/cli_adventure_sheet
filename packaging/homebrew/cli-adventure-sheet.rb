# The release workflow of https://github.com/webstriiix/cli_adventure_sheet
# writes this file, so change it there.
class CliAdventureSheet < Formula
  desc "Terminal character sheets for fifth edition games"
  homepage "https://github.com/webstriiix/cli_adventure_sheet"
  url "https://github.com/webstriiix/cli_adventure_sheet/releases/download/v@VERSION@/cli_adventure_sheet-macos-universal.tar.gz"
  version "@VERSION@"
  sha256 "@SHA256@"
  license any_of: ["MIT", "Apache-2.0"]

  depends_on :macos

  def install
    bin.install "cli-adventure-sheet"
    prefix.install "LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY-LICENSES"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/cli-adventure-sheet --version")
  end
end
