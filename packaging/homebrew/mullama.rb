# Homebrew formula for the prebuilt mullama CLI (GitHub release archives).
#
# Not published yet: copy this file to Formula/mullama.rb in a tap repository
# (for example local-llm-net/homebrew-tap), then users run
#   brew install local-llm-net/tap/mullama
# Update `version` and the four sha256 values on every release; they come
# from the *.tar.gz.sha256 files (or SHA256SUMS.txt) attached to the release.
class Mullama < Formula
  desc "Local LLM server and CLI with OpenAI, Anthropic and Ollama-style APIs"
  homepage "https://github.com/local-llm-net/mullama"
  version "0.5.1"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/local-llm-net/mullama/releases/download/v#{version}/mullama-#{version}-aarch64-apple-darwin.tar.gz"
      sha256 "c2607cd890df8e21ec1412cc1731ffd752fcaed6a527105ccb28f776b740d020"
    end
    on_intel do
      url "https://github.com/local-llm-net/mullama/releases/download/v#{version}/mullama-#{version}-x86_64-apple-darwin.tar.gz"
      sha256 "fe2bad3cb86ac2b8afa53ca58687ad0765e34fa4e953d101513f4fe737d7ab1f"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/local-llm-net/mullama/releases/download/v#{version}/mullama-#{version}-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "f1562663ecd0b0015a1ac33f15bd7385373e1c95bf107e3a7a7d10a337f45cc1"
    end
    on_intel do
      url "https://github.com/local-llm-net/mullama/releases/download/v#{version}/mullama-#{version}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "00f17269908544eb7d51c7dcf6f8d62155b11e45054730d5846abe82a3dd7dde"
    end
  end

  def install
    bin.install "mullama"
  end

  service do
    run [opt_bin/"mullama", "serve"]
    keep_alive true
    log_path var/"log/mullama.log"
    error_log_path var/"log/mullama.log"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/mullama --version")
  end
end
