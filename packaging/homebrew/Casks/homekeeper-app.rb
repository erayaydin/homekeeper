cask "homekeeper-app" do
  version "0.2.0"
  sha256 "670ef4123eb10371935c3f6d12b40e0a0d219b8e702e81dec0d883f3e7915067"

  url "https://github.com/erayaydin/homekeeper/releases/download/v#{version}/Homekeeper_#{version}_universal.dmg"
  name "Homekeeper"
  desc "Catches the litterbugs dumping junk in your home folder"
  homepage "https://github.com/erayaydin/homekeeper"

  livecheck do
    url :url
    strategy :github_latest
  end

  app "Homekeeper.app"

  # The app is not signed yet, so macOS would refuse to open it.
  postflight do
    system_command "/usr/bin/xattr",
                   args: ["-dr", "com.apple.quarantine", "#{appdir}/Homekeeper.app"]
  end

  uninstall quit: "in.yayd.era.homekeeper"

  zap trash: [
    "~/Library/Application Support/homekeeper",
    "~/Library/Application Support/in.yayd.era.homekeeper",
    "~/Library/Caches/in.yayd.era.homekeeper",
    "~/Library/LaunchAgents/Homekeeper.plist",
    "~/Library/WebKit/in.yayd.era.homekeeper",
  ]

  caveats <<~EOS
    The command line tool is the homekeeper formula:
      brew install erayaydin/tap/homekeeper
  EOS
end
