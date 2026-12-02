class Homekeeper < Formula
  desc "Catches the litterbugs dumping junk in your home folder"
  homepage "https://github.com/erayaydin/homekeeper"
  version "0.2.0"
  license "MIT"

  on_macos do
    url "https://github.com/erayaydin/homekeeper/releases/download/v0.2.0/homekeeper-0.2.0-universal-macos.tar.gz"
    sha256 "bd7362aea4ccf0039c45422cda3faa87188e7ea8c49b2ac834f90d55dc85cd1c"
  end

  on_linux do
    on_intel do
      url "https://github.com/erayaydin/homekeeper/releases/download/v0.2.0/homekeeper-0.2.0-x86_64-linux.tar.gz"
      sha256 "0d41d4bbf4b30dd4775d40c3c98154a87b7375be6b4e3e3112b27605814b0e4b"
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
