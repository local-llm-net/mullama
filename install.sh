#!/bin/sh
# Mullama installer
# Usage: curl -fsSL https://raw.githubusercontent.com/local-llm-net/mullama/main/scripts/install.sh | sh
#
# Drop-in Ollama replacement. All-in-one LLM toolkit.
# https://github.com/local-llm-net/mullama

set -e

# Delegate to the full installer script
exec curl -fsSL https://raw.githubusercontent.com/local-llm-net/mullama/main/scripts/install.sh | sh
