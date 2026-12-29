# `version` y `sha256` los actualiza release.yml al publicar.
cask "comalli" do
  version "0.0.2"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000"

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
end
