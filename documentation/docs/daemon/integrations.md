---
title: Use with Open WebUI, LangChain, LlamaIndex and LiteLLM
description: Point popular LLM tools at a local mullama server through its OpenAI-compatible API
---

# Use with other tools

`mullama serve` speaks the OpenAI API at `http://localhost:8080/v1`, so most tools that let you set an "OpenAI-compatible" base URL work with it. This page has the settings for the most common ones.

For coding agents (Aider, Continue, OpenCode, Codex CLI), see [#47](https://github.com/local-llm-net/mullama/issues/47).

!!! note "Use the OpenAI-compatible connection"
    mullama also serves Ollama-style `/api/*` routes, but some of the fields and endpoints that Ollama integrations depend on are still missing (see [Known limits](#known-limits)). Until those land, pick each tool's **OpenAI-compatible** option, not its Ollama option.

Start a server first:

```bash
mullama serve --model llama3.2:1b
# optional, for embeddings:
mullama serve --model llama3.2:1b --model nomic-embed
```

Every model you load appears in `GET /v1/models` under its alias (`llama3.2:1b` above). Use that alias as the model name in the tools below. Unless you configured an API key for mullama, any non-empty string works as the key.

---

## Open WebUI

In **Admin Settings → Connections → OpenAI → Add connection**:

| Setting | Value |
|---|---|
| **URL** | `http://localhost:8080/v1` |
| **API Key** | anything, e.g. `mullama` |

By default mullama listens only on `127.0.0.1`. If Open WebUI runs in Docker on the same Linux machine, use host networking. Open WebUI's own port is also 8080, so move mullama to another port:

```bash
mullama serve --model llama3.2:1b -p 9090

docker run -d --network=host -v open-webui:/app/backend/data \
  -e OPENAI_API_BASE_URL=http://127.0.0.1:9090/v1 -e OPENAI_API_KEY=mullama \
  --name open-webui ghcr.io/open-webui/open-webui:main
# Open WebUI is now on http://localhost:8080
```

With Docker Desktop on macOS or Windows, use `http://host.docker.internal:8080/v1` as the URL instead.

---

## LangChain

```python
from langchain_openai import ChatOpenAI, OpenAIEmbeddings

llm = ChatOpenAI(
    base_url="http://localhost:8080/v1",
    api_key="mullama",
    model="llama3.2:1b",
)
print(llm.invoke("Name three Rust web frameworks.").content)

embeddings = OpenAIEmbeddings(
    base_url="http://localhost:8080/v1",
    api_key="mullama",
    model="nomic-embed",
    check_embedding_ctx_length=False,  # skip tiktoken, which only knows OpenAI models
)
vector = embeddings.embed_query("hello")
```

Streaming (`llm.stream(...)`) and tool calling (`llm.bind_tools([...])`) go through mullama's `/v1/chat/completions` streaming and tool-call support. Tool calling needs a model that was trained for it, such as a Qwen 2.5 instruct model.

---

## LlamaIndex

```python
from llama_index.llms.openai_like import OpenAILike
from llama_index.embeddings.openai_like import OpenAILikeEmbedding

llm = OpenAILike(
    api_base="http://localhost:8080/v1",
    api_key="mullama",
    model="llama3.2:1b",
    is_chat_model=True,
    context_window=8192,
)
print(llm.complete("Name three Rust web frameworks."))

embed_model = OpenAILikeEmbedding(
    api_base="http://localhost:8080/v1",
    api_key="mullama",
    model_name="nomic-embed",
)
```

Set `is_function_calling_model=True` only for models that handle tool calls well.

---

## LiteLLM

Use LiteLLM's generic `openai/` prefix with `api_base`:

```python
import litellm

resp = litellm.completion(
    model="openai/llama3.2:1b",
    api_base="http://localhost:8080/v1",
    api_key="mullama",
    messages=[{"role": "user", "content": "Hello"}],
)
```

For the LiteLLM proxy (`config.yaml`):

```yaml
model_list:
  - model_name: local-llama
    litellm_params:
      model: openai/llama3.2:1b
      api_base: http://localhost:8080/v1
      api_key: mullama
```

---

## Known limits

These are tracked as open issues. Comments and PRs are welcome.

- Replies to requests that don't set a token limit stop at 512 tokens, and `max_completion_tokens` (which LangChain sends in place of `max_tokens`) is not read yet. Until [#58](https://github.com/local-llm-net/mullama/issues/58) is fixed, pass an explicit `max_tokens` where the tool lets you (in LiteLLM, `max_tokens=...`). LangChain and Open WebUI need that fix.
- Open WebUI's **Ollama** connection lists no models because `/api/tags` lacks the `model` field: [#59](https://github.com/local-llm-net/mullama/issues/59).
- Ollama-protocol clients (`langchain-ollama`, `llama-index-llms-ollama`, Continue's `ollama` provider) need `/api/embed` and `/api/pull` ([#60](https://github.com/local-llm-net/mullama/issues/60)), Ollama's defaults on `/api/chat` ([#61](https://github.com/local-llm-net/mullama/issues/61)) and tool calls on `/api/chat` ([#63](https://github.com/local-llm-net/mullama/issues/63)). Use the OpenAI-compatible classes shown above until then.
- There are no `langchain-mullama` or `llama-index-llms-mullama` packages yet: [#64](https://github.com/local-llm-net/mullama/issues/64).
