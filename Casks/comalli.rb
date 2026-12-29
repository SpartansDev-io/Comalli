# `version` y `sha256` los actualiza `make release` al publicar.
cask "comalli" do
  version "0.1.0"
  sha256 "ca24438b7746ae929783433c4f0a68b02f9c5204924a8054c8422370fc37cdbf"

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
