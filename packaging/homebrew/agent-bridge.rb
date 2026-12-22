# Binary formula for a personal tap: put this file in a `homebrew-tap` repo
# (Formula/agent-bridge.rb), then `brew install Erimons-chan/tap/agent-bridge`.
class AgentBridge < Formula
  desc "Pairing-code secure transfer between AI tools, locally, LAN or relay"
  homepage "https://github.com/Erimons-chan/agent-bridge"
  url "https://github.com/Erimons-chan/agent-bridge/releases/download/v0.4.0/agent-bridge-macos-arm64.tar.gz"
  version "0.4.0"
  sha256 "5d809f092a755769592b68e2d5d3306bc8dbbce109a2edc3ef53ba44c1bd6ac7"
  license "MIT"

  depends_on :macos
  depends_on arch: :arm64

  def install
    bin.install "agent-bridge"
    bin.install "agent-bridge-tray"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/agent-bridge --version")
  end
end