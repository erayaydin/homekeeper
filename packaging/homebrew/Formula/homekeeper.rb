class Homekeeper < Formula
  desc "Catches the litterbugs dumping junk in your home folder"
  homepage "https://github.com/erayaydin/homekeeper"
  version "0.1.1"
  license "MIT"

  on_macos do
    url "https://github.com/erayaydin/homekeeper/releases/download/v0.1.1/homekeeper-0.1.1-universal-macos.tar.gz"
    sha256 "ed20a7ce18f2862edad016c8b4f7a808c5b05ec38f50e1df7c6ea55a67558857"
  end

  on_linux do
    on_intel do
      url "https://github.com/erayaydin/homekeeper/releases/download/v0.1.1/homekeeper-0.1.1-x86_64-linux.tar.gz"
      sha256 "291a9cd2dbae32c95d84ec8c1e154f54207da906415eeaec02403f43e3978706"
    end
  end

  livecheck do
    url :stable
    strategy :github_latest
  end

  def install
    bin.install "homekeeper"
  end

  def caveats
    <<~EOS
      Create the config and take the baselines with:
        homekeeper init
      Watch in the background from every login with:
        homekeeper service install
      The tray app is the homekeeper-app cask:
        brew install --cask erayaydin/tap/homekeeper-app
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/homekeeper --version")
  end
end
