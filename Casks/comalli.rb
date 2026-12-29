# `version` y `sha256` los actualiza release.yml al publicar.
cask "comalli" do
  version "0.0.3"
  sha256 "7f0f15a1026fe4fb8d68426da3bbcd5e8d89a75c0c7377644e840c9e1f10910f"

  url "https://github.com/SpartansDev-io/Comalli/releases/download/v#{version}/Comalli.zip"
  name "Comalli"
  desc "Client for MySQL, PostgreSQL, MongoDB and Redis"
  homepage "https://github.com/SpartansDev-io/Comalli"

  livecheck do
    url :url
    strategy :github_latest
  end

  auto_updates true
  depends_on arch: :arm64
  depends_on macos: :sonoma

  app "Comalli.app"

  zap trash: "~/Library/Application Support/Comalli"

  caveats <<~EOS
    Comalli is not notarized by Apple. The first time, macOS blocks it: open
    System Settings > Privacy & Security and click "Open Anyway".
  EOS
end
