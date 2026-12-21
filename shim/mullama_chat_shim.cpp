// C wrapper around llama.cpp's `common/chat` (Jinja chat templates, tool
// definitions and per-model tool-call parsing), so the Rust side can render
// OpenAI-style requests with tools and turn the generated text back into
// `tool_calls`, using the same code paths as llama-server.
//
// Everything crosses the boundary as JSON strings; no C++ type is exposed.
// Every entry point catches exceptions (they must not unwind into Rust).

#include "chat.h"
#include "common.h"
#include "json.h"
#include "json-schema-to-grammar.h"
#include "llama.h"

#include <cstdlib>
#include <cstring>
#include <memory>
#include <string>

namespace {

char * dup_string(const std::string & s) {
    char * out = static_cast<char *>(std::malloc(s.size() + 1));
    if (out) {
        std::memcpy(out, s.data(), s.size());
        out[s.size()] = '\0';
    }
    return out;
}

void set_error(char ** error_out, const std::string & message) {
    if (error_out) {
        *error_out = dup_string(message);
    }
}

}  // namespace

struct mullama_chat_session {
    common_chat_session session;
    std::string         info;
};

extern "C" {

// Load the model's chat templates (from GGUF metadata). NULL on failure.
void * mullama_chat_templates_init(const llama_model * model, char ** error_out) {
    try {
        auto tmpls = common_chat_templates_init(model, "");
        return tmpls.release();
    } catch (const std::exception & e) {
        set_error(error_out, e.what());
    } catch (...) {
        set_error(error_out, "unknown error loading chat templates");
    }
    return nullptr;
}

void mullama_chat_templates_free(void * tmpls) {
    if (tmpls) {
        common_chat_templates_free(static_cast<common_chat_templates *>(tmpls));
    }
}

// Render a chat request. `request_json`:
//   {"messages": [...OpenAI messages...], "tools": [...] | null,
//    "tool_choice": "auto" | "required" | "none" | {...},
//    "parallel_tool_calls": bool, "enable_thinking": bool}
// Returns a session (free with mullama_chat_session_free) or NULL + *error_out.
mullama_chat_session * mullama_chat_session_new(void * tmpls, const llama_vocab * vocab,
                                                const char * request_json, char ** error_out) {
    try {
        auto req = common_json::parse(request_json);

        common_chat_templates_inputs inputs;
        inputs.messages = common_chat_msgs_parse_oaicompat(req.at("messages"));
        if (req.contains("tools") && !req.at("tools").is_null()) {
            inputs.tools = common_chat_tools_parse_oaicompat(req.at("tools"));
        }
        if (req.contains("tool_choice") && !req.at("tool_choice").is_null()) {
            inputs.tool_choice = common_chat_tool_choice_parse_oaicompat(req.at("tool_choice"), inputs.tools);
        }
        if (req.contains("parallel_tool_calls") && req.at("parallel_tool_calls").is_boolean()) {
            inputs.parallel_tool_calls = req.at("parallel_tool_calls").get<bool>();
        }
        if (req.contains("enable_thinking") && req.at("enable_thinking").is_boolean()) {
            inputs.enable_thinking = req.at("enable_thinking").get<bool>();
        }
        inputs.add_generation_prompt = true;
        inputs.use_jinja             = true;
        // reasoning goes to `reasoning_content` instead of the content
        inputs.reasoning_format = COMMON_REASONING_FORMAT_DEEPSEEK;

        auto s = std::make_unique<mullama_chat_session>();
        s->session = common_chat_session(static_cast<common_chat_templates *>(tmpls), vocab, inputs);

        common_params_sampling sampling;
        s->session.apply_sampling(sampling);

        auto preserved = common_json::array();
        for (llama_token t : sampling.preserved_tokens) {
            preserved.push_back(t);
        }
        auto stops = common_json::array();
        for (const auto & stop : s->session.additional_stops()) {
            stops.push_back(stop);
        }

        auto info = common_json::object();
        info["prompt"]            = s->session.prompt().str();
        info["format"]            = std::string(common_chat_format_name(s->session.format()));
        info["grammar"]           = s->session.grammar();
        info["grammar_lazy"]      = sampling.grammar_lazy;
        info["preserved_tokens"]  = preserved;
        info["additional_stops"]  = stops;
        info["generation_prompt"] = s->session.generation_prompt();
        s->info = info.dump();
        return s.release();
    } catch (const std::exception & e) {
        set_error(error_out, e.what());
    } catch (...) {
        set_error(error_out, "unknown error rendering chat template");
    }
    return nullptr;
}

// JSON describing the rendered request (prompt, grammar, preserved tokens,
// stops, format). Owned by the session.
const char * mullama_chat_session_info(const mullama_chat_session * s) {
    return s ? s->info.c_str() : nullptr;
}

// Parse the complete generated text into an OpenAI assistant message:
// {"role":"assistant","content":...,"reasoning_content":...,"tool_calls":[...]}.
// Returns a malloc'd string (free with mullama_chat_string_free) or NULL + *error_out.
char * mullama_chat_session_finish(mullama_chat_session * s, const char * text, char ** error_out) {
    try {
        const auto & msg = s->session.finish(common_chat_input(std::string(text)));
        return dup_string(msg.to_json_oaicompat().dump());
    } catch (const std::exception & e) {
        set_error(error_out, e.what());
    } catch (...) {
        set_error(error_out, "unknown error parsing the model output");
    }
    return nullptr;
}

void mullama_chat_session_free(mullama_chat_session * s) {
    delete s;
}

// Convert a JSON schema (as JSON text) to a GBNF grammar with llama.cpp's own
// converter, the one llama-server uses for `response_format` and `json_schema`.
// Returns a malloc'd string (free with mullama_chat_string_free) or NULL + *error_out.
char * mullama_json_schema_to_grammar(const char * schema_json, char ** error_out) {
    try {
        auto schema = common_json::parse(schema_json);
        return dup_string(json_schema_to_grammar(schema, /* force_gbnf = */ true));
    } catch (const std::exception & e) {
        set_error(error_out, e.what());
    } catch (...) {
        set_error(error_out, "unknown error converting the JSON schema");
    }
    return nullptr;
}

// Parse a GBNF grammar with llama.cpp's grammar parser, without a model.
// Returns 1 if it parses and has a `root` rule, 0 otherwise. Grammars that
// use token literals (<...>) need a vocabulary and are reported as invalid.
int mullama_gbnf_is_valid(const char * grammar) {
    try {
        llama_sampler * s = llama_sampler_init_grammar(nullptr, grammar, "root");
        if (!s) {
            return 0;
        }
        llama_sampler_free(s);
        return 1;
    } catch (...) {
        return 0;
    }
}

void mullama_chat_string_free(char * s) {
    std::free(s);
}

}  // extern "C"
