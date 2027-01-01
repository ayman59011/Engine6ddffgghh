//! The assistant inside the window: talks to Claude with the user's own API key
//! and runs the tools it asks for on the open project.
use crate::tools::{self, Part};
use anthropic::types::beta::messages::*;
use anthropic::{ApiErrorKind, CallError};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use studio_core::Store;

pub const MODELS: [&str; 3] = ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"];
/// Replies in one request, so that a mistake cannot go on forever at the user's cost.
const TURNS: usize = 40;

const MANNER: &str = "You are the assistant inside the Motion Studio window. Do what the user asks with the tools, \
without asking for details you can choose well yourself. Answer in the user's language, in a sentence or two of \
plain text without Markdown, and without tool or field names. The editor state given with a message tells which \
layers are selected and where the playhead is: \"this\" means the selection, and \"here\" the playhead. \
Export only when asked to.";

/// Keys live in Windows Credential Manager, never in a settings file or a project.
/// Other systems are for development only: there a key lasts until the app closes.
pub mod key {
    #[cfg(windows)]
    fn entry() -> Result<keyring::Entry, String> {
        let service = if cfg!(test) { "Motion Studio (test)" } else { "Motion Studio" };
        keyring::Entry::new(service, "claude").map_err(|e| e.to_string())
    }
    #[cfg(windows)]
    pub fn get() -> Option<String> {
        entry().ok()?.get_password().ok()
    }
    #[cfg(windows)]
    fn store(key: &str) -> Result<(), String> {
        let e = entry()?;
        match if key.is_empty() { e.delete_credential() } else { e.set_password(key) } {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }

    #[cfg(not(windows))]
    static KEPT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    #[cfg(not(windows))]
    pub fn get() -> Option<String> {
        KEPT.lock().ok()?.clone()
    }
    #[cfg(not(windows))]
    fn store(key: &str) -> Result<(), String> {
        *KEPT.lock().map_err(|e| e.to_string())? = (!key.is_empty()).then(|| key.into());
        Ok(())
    }

    /// Keeps a key; an empty one removes it.
    pub fn set(key: &str) -> Result<(), String> {
        let key = key.trim();
        if key.len() > 1000 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("that does not look like a key".into());
        }
        store(key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    Key,
    Credit,
    Busy,
    Offline,
    Model,
    Refused,
    /// The reply was cut off.
    Long,
    /// The conversation does not fit any more.
    Full,
    Turns,
    Stopped,
    Other,
}

pub type Failure = (Problem, String);

pub enum Event {
    /// A piece of the reply.
    Text(String),
    /// A tool starts.
    Step {
        name: String,
        args: Value,
    },
    /// It ended. With a picture when it made one.
    Done {
        ok: bool,
        picture: Option<Vec<u8>>,
    },
    End(Result<(), Failure>),
}

/// The conversation so far, as Claude sees it.
#[derive(Clone, Default)]
pub struct Talk {
    messages: Vec<BetaMessageParam>,
}

/// Where requests go. Tests and development builds can use a stand-in on this computer.
fn base() -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var("MOTION_STUDIO_API").ok().filter(|u| u.starts_with("http://127.0.0.1:"))
    } else {
        None
    }
}

fn client(key: &str, base: Option<String>) -> Result<anthropic::Client, Failure> {
    let mut b = anthropic::Client::builder().api_key(key).timeout(Duration::from_secs(600));
    if let Some(url) = base {
        b = b.base_url(url);
    }
    b.build().map_err(|e| (Problem::Other, e.to_string()))
}

fn kind(k: ApiErrorKind, text: &str) -> Problem {
    match k {
        ApiErrorKind::Authentication | ApiErrorKind::PermissionDenied => Problem::Key,
        ApiErrorKind::RateLimit | ApiErrorKind::Overloaded => Problem::Busy,
        ApiErrorKind::NotFound => Problem::Model,
        _ if text.contains("credit balance") => Problem::Credit,
        _ => Problem::Other,
    }
}

fn failure(e: CallError) -> Failure {
    let text = e.to_string();
    let problem = match &e {
        CallError::Api(a) => kind(a.kind(), &text),
        CallError::Timeout(_) | CallError::Connection(_) => Problem::Offline,
        _ => Problem::Other,
    };
    (problem, text)
}

fn runtime() -> Result<tokio::runtime::Runtime, Failure> {
    let made = tokio::runtime::Builder::new_current_thread().enable_all().build();
    made.map_err(|e| (Problem::Other, e.to_string()))
}

/// Asks Claude whether a key works, which costs nothing.
pub fn check(key: &str, model: &str) -> Result<(), Failure> {
    runtime()?.block_on(async {
        let client = client(key, base())?;
        let params = anthropic::types::models::ModelRetrieveParams::new(model);
        client.models().retrieve(params).await.map(|_| ()).map_err(failure)
    })
}

fn settings(model: &str, messages: Vec<BetaMessageParam>) -> Result<MessageCreateParams, Failure> {
    let system = format!("{MANNER}\n\n{}", tools::INSTRUCTIONS);
    let mut p = MessageCreateParams::new(model, messages, 64_000)
        .system([BetaTextBlockParam::new(system).cache_control(BetaCacheControlEphemeral::new())])
        .cache_control(BetaCacheControlEphemeral::new())
        .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Medium));
    for t in tools::list(false) {
        let schema = BetaToolInputSchema::try_from(t.schema).map_err(|e| (Problem::Other, e.to_string()))?;
        p = p.add_tool(BetaTool::new(t.name, schema).description(t.about).eager_input_streaming(true));
    }
    // If a safety check stops a harmless request by mistake, another model answers. Haiku has none.
    if !model.contains("haiku") {
        p = p.add_beta("server-side-fallback-2026-07-01").fallbacks(BetaFallbacksParam::Default);
    }
    Ok(p)
}

/// What came before another model took over is not its own: only the text stays.
fn tidy(content: &mut Vec<BetaContentBlock>) {
    if let Some(last) = content.iter().rposition(|b| b.kind() == "fallback") {
        let mut i = 0;
        content.retain(|b| {
            i += 1;
            i > last || matches!(b.kind(), "text" | "fallback")
        });
    }
    content.retain(|b| !matches!(b, BetaContentBlock::Text(t) if t.text.is_empty()));
}

struct Run<'a> {
    store: &'a Store,
    stop: &'a AtomicBool,
    tell: &'a mut dyn FnMut(Event),
}

impl Run<'_> {
    fn tool(&mut self, call: &BetaToolUseBlock) -> BetaToolResultBlockParam {
        let result = BetaToolResultBlockParam::new(&call.id);
        if self.stop.load(Ordering::Relaxed) {
            return result.is_error(true).add_block(BetaTextBlockParam::new("The user stopped this."));
        }
        let args = serde_json::to_value(&call.input).unwrap_or_default();
        (self.tell)(Event::Step { name: call.name.clone(), args: args.clone() });
        let stop = self.stop;
        let answer = tools::run(self.store, &call.name, args, &mut || !stop.load(Ordering::Relaxed));
        let picture = answer.iter().flatten().find_map(|p| match p {
            Part::Image(png) => Some(png.clone()),
            Part::Text(_) => None,
        });
        (self.tell)(Event::Done { ok: answer.is_ok(), picture });
        match answer {
            Ok(parts) => parts.into_iter().fold(result, |r, p| match p {
                Part::Text(t) => r.add_block(BetaTextBlockParam::new(t)),
                Part::Image(png) => {
                    r.add_block(BetaImageBlockParam::from_bytes(png, BetaBase64ImageSourceMediaType::Png))
                }
            }),
            Err(e) => result.is_error(true).add_block(BetaTextBlockParam::new(e)),
        }
    }

    async fn stopped(&self) {
        while !self.stop.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// One reply, told piece by piece.
    async fn reply(&mut self, client: &anthropic::Client, p: &MessageCreateParams) -> Result<BetaMessage, Failure> {
        let mut stream = client.beta().messages().create_stream(p).accumulate().await.map_err(failure)?;
        loop {
            match stream.try_next().await {
                Ok(Some(event)) => {
                    if let Some(t) = event.text_delta() {
                        (self.tell)(Event::Text(t.to_string()));
                    }
                }
                Ok(None) => break,
                Err(anthropic::StreamError::Event(e)) => return Err((kind(e.kind(), ""), e.to_string())),
                Err(e) => return Err((Problem::Offline, e.to_string())),
            }
        }
        stream.final_message().await.map_err(|e| (Problem::Other, e.to_string()))
    }

    async fn answer(&mut self, key: &str, model: &str, talk: &mut Talk, base: Option<String>) -> Result<(), Failure> {
        let client = client(key, base)?;
        let stopped = || (Problem::Stopped, String::new());
        for _ in 0..TURNS {
            let params = settings(model, talk.messages.clone())?;
            let stop = Run { store: self.store, stop: self.stop, tell: &mut |_| {} };
            let mut reply = tokio::select! {
                r = self.reply(&client, &params) => r?,
                _ = stop.stopped() => return Err(stopped()),
            };
            tidy(&mut reply.content);
            match &reply.stop_reason {
                Some(BetaStopReason::ToolUse) => {
                    // Every call needs a result, also after a stop.
                    let calls: Vec<BetaToolUseBlock> = reply.tool_uses().cloned().collect();
                    let results: Vec<_> = calls.iter().map(|c| self.tool(c)).collect();
                    talk.messages.push(reply.into());
                    talk.messages.push(BetaMessageParam::user(results));
                    if self.stop.load(Ordering::Relaxed) {
                        return Err(stopped());
                    }
                }
                Some(BetaStopReason::PauseTurn) => talk.messages.push(reply.into()),
                Some(BetaStopReason::Refusal) => return Err((Problem::Refused, String::new())),
                Some(BetaStopReason::MaxTokens) => return Err((Problem::Long, String::new())),
                Some(BetaStopReason::ModelContextWindowExceeded) => return Err((Problem::Full, String::new())),
                _ => {
                    if !reply.content.is_empty() {
                        talk.messages.push(reply.into());
                    }
                    return Ok(());
                }
            }
        }
        Err((Problem::Turns, String::new()))
    }
}

/// Sends a message and does what Claude asks for until it has finished. Returns the longer conversation.
/// Blocks, so it runs on a thread of its own.
pub fn send(
    (key, model): (&str, &str),
    mut talk: Talk,
    text: String,
    store: &Store,
    stop: &Arc<AtomicBool>,
    tell: &mut dyn FnMut(Event),
) -> Talk {
    send_to((key, model), &mut talk, text, store, stop, tell, base());
    talk
}

fn send_to(
    (key, model): (&str, &str),
    talk: &mut Talk,
    text: String,
    store: &Store,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(Event),
    base: Option<String>,
) {
    let before = talk.messages.len();
    talk.messages.push(BetaMessageParam::user(text));
    let mut run = Run { store, stop, tell };
    let result = runtime().and_then(|r| r.block_on(run.answer(key, model, talk, base)));
    // A refused message would be refused again with every later one.
    if matches!(result, Err((Problem::Refused, _))) || talk.messages.len() == before + 1 {
        talk.messages.truncate(before);
    }
    (run.tell)(Event::End(result));
}

#[cfg(test)]
mod tests;
