//! Model chat templates with tool support, via llama.cpp's `common/chat`.
//!
//! [`ChatTemplates::render`] turns an OpenAI-style request (messages, tools,
//! tool_choice) into the prompt the model's own Jinja template produces,
//! plus what decoding needs: an optional grammar, extra stop strings and the
//! special tokens that must be kept in the output text (tool-call markers).
//! [`ChatRender::finish`] parses the generated text back into an OpenAI
//! assistant message with `content`, `reasoning_content` and `tool_calls`,
//! using the per-model parsers llama-server uses (LFM2, Inkling, Qwen, ...).

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;

use serde::Deserialize;

use crate::{sys, Model, MullamaError};

fn take_error(err: *mut c_char, fallback: &str) -> MullamaError {
    if err.is_null() {
        return MullamaError::OperationFailed(fallback.to_string());
    }
    let msg = unsafe { CStr::from_ptr(err) }
        .to_string_lossy()
        .into_owned();
    unsafe { sys::mullama_chat_string_free(err) };
    MullamaError::OperationFailed(format!("{}: {}", fallback, msg))
}

/// A model's chat templates, loaded from its GGUF metadata.
pub struct ChatTemplates {
    ptr: *mut std::os::raw::c_void,
    vocab: *const sys::llama_vocab,
}

// The templates are immutable after loading; rendering only reads them.
unsafe impl Send for ChatTemplates {}
unsafe impl Sync for ChatTemplates {}

impl ChatTemplates {
    /// Load the chat templates of `model`.
    pub fn new(model: &Model) -> Result<Self, MullamaError> {
        let mut err: *mut c_char = ptr::null_mut();
        let ptr = unsafe { sys::mullama_chat_templates_init(model.as_ptr(), &mut err) };
        if ptr.is_null() {
            return Err(take_error(err, "failed to load chat template"));
        }
        let vocab = unsafe { sys::llama_model_get_vocab(model.as_ptr()) };
        Ok(Self { ptr, vocab })
    }

    /// Render a request. `request` is a JSON object with `messages` (OpenAI
    /// format) and optionally `tools`, `tool_choice`, `parallel_tool_calls`
    /// and `enable_thinking`.
    pub fn render(&self, request: &serde_json::Value) -> Result<ChatRender, MullamaError> {
        let json = CString::new(request.to_string())
            .map_err(|_| MullamaError::InvalidInput("request contains a NUL byte".into()))?;
        let mut err: *mut c_char = ptr::null_mut();
        let session =
            unsafe { sys::mullama_chat_session_new(self.ptr, self.vocab, json.as_ptr(), &mut err) };
        if session.is_null() {
            return Err(take_error(err, "failed to render chat template"));
        }
        let info_ptr = unsafe { sys::mullama_chat_session_info(session) };
        let info: RenderInfo = if info_ptr.is_null() {
            RenderInfo::default()
        } else {
            let s = unsafe { CStr::from_ptr(info_ptr) }.to_string_lossy();
            serde_json::from_str(&s).unwrap_or_default()
        };
        Ok(ChatRender {
            session,
            prompt: info.prompt,
            format: info.format,
            grammar: info.grammar,
            grammar_lazy: info.grammar_lazy,
            preserved_tokens: info.preserved_tokens,
            additional_stops: info.additional_stops,
            generation_prompt: info.generation_prompt,
        })
    }
}

impl Drop for ChatTemplates {
    fn drop(&mut self) {
        unsafe { sys::mullama_chat_templates_free(self.ptr) };
    }
}

#[derive(Default, Deserialize)]
struct RenderInfo {
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    format: String,
    #[serde(default)]
    grammar: String,
    #[serde(default)]
    grammar_lazy: bool,
    #[serde(default)]
    preserved_tokens: Vec<i32>,
    #[serde(default)]
    additional_stops: Vec<String>,
    #[serde(default)]
    generation_prompt: String,
}

/// A rendered chat request, ready to generate from and then parse.
pub struct ChatRender {
    session: *mut sys::mullama_chat_session,
    /// The prompt text (special tokens as text; tokenize with parse_special).
    pub prompt: String,
    /// The chat format llama.cpp picked for parsing (e.g. "peg-native").
    pub format: String,
    /// GBNF grammar for the reply (empty if none). When `grammar_lazy` is
    /// set it only applies after a trigger, so it must not be used as an
    /// always-on constraint.
    pub grammar: String,
    pub grammar_lazy: bool,
    /// Special tokens to keep in the output text (tool-call markers).
    pub preserved_tokens: Vec<i32>,
    /// Extra stop strings the template needs.
    pub additional_stops: Vec<String>,
    /// The end of `prompt` that opens the assistant turn; a strict grammar
    /// starts with it.
    pub generation_prompt: String,
}

// The session is used by one request at a time.
unsafe impl Send for ChatRender {}

impl ChatRender {
    /// The grammar to enforce on the whole reply, if there is one, tagged
    /// with the generation prompt the sampler must advance it past
    /// ([`crate::sampling::GRAMMAR_PREFILL_TAG`]).
    pub fn strict_grammar(&self) -> Option<String> {
        if self.grammar.is_empty() || self.grammar_lazy {
            return None;
        }
        Some(format!(
            "{}{}\n{}",
            crate::sampling::GRAMMAR_PREFILL_TAG,
            serde_json::to_string(&self.generation_prompt).unwrap_or_else(|_| "\"\"".into()),
            self.grammar
        ))
    }

    /// Parse the complete generated text into an OpenAI assistant message
    /// (`{"role":"assistant","content":...,"reasoning_content":...,
    /// "tool_calls":[{"type":"function","function":{"name","arguments"}}]}`).
    pub fn finish(&mut self, text: &str) -> Result<serde_json::Value, MullamaError> {
        let text = CString::new(text.replace('\0', ""))
            .map_err(|_| MullamaError::InvalidInput("output contains a NUL byte".into()))?;
        let mut err: *mut c_char = ptr::null_mut();
        let out =
            unsafe { sys::mullama_chat_session_finish(self.session, text.as_ptr(), &mut err) };
        if out.is_null() {
            return Err(take_error(err, "failed to parse the model output"));
        }
        let s = unsafe { CStr::from_ptr(out) }
            .to_string_lossy()
            .into_owned();
        unsafe { sys::mullama_chat_string_free(out) };
        serde_json::from_str(&s)
            .map_err(|e| MullamaError::OperationFailed(format!("bad parser output: {}", e)))
    }
}

impl Drop for ChatRender {
    fn drop(&mut self) {
        unsafe { sys::mullama_chat_session_free(self.session) };
    }
}
