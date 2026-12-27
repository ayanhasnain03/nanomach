use async_stream::stream;
use futures::stream::BoxStream;
use futures::StreamExt;
use rig_core::completion::{CompletionRequest, Message};
use rig_core::message::{
    AssistantContent, ImageDetail, ImageMediaType, ToolCall, ToolResultContent, UserContent,
};
use rig_core::providers::openai::OpenAI;
use rig_core::streaming::{Item, StreamEvent};
use std::collections::HashSet;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

use super::controller::{vision_attach_for, VisionAttach};
use super::human::HumanPriority;
use super::messages::AgentEvent;
use super::permissions::{PermissionDecision, PermissionGate};
use super::prompt;
use super::reliability::with_tool_timeout;
use super::tasks::TaskBoard;
use crate::ai::{ChatTurn, OpenAiProvider, TurnRole};
use crate::tools::{capture_or_cached, capture_primary, PermissionLevel, ToolRegistry};

const MAX_TOOL_TURNS: usize = 32;

#[derive(Clone)]
pub struct AgentRuntime {
    model: String,
    tools: Arc<ToolRegistry>,
    permissions: PermissionGate,
    human: Arc<HumanPriority>,
    tasks: TaskBoard,
}

impl AgentRuntime {
    pub fn new(model: impl Into<String>, tools: Arc<ToolRegistry>) -> Self {
        Self {
            model: model.into(),
            tools,
            permissions: PermissionGate::phase13_default(),
            human: Arc::new(HumanPriority::new()),
            tasks: TaskBoard::new(),
        }
    }

    pub fn human_priority(&self) -> Arc<HumanPriority> {
        Arc::clone(&self.human)
    }

    pub fn task_board(&self) -> TaskBoard {
        self.tasks.clone()
    }

    pub fn run(
        &self,
        prompt: String,
        history: Vec<ChatTurn>,
        cancel: CancellationToken,
    ) -> BoxStream<'static, AgentEvent> {
        let model_name = self.model.clone();
        let tools = Arc::clone(&self.tools);
        let permissions = self.permissions.clone();
        let human = Arc::clone(&self.human);
        let tasks = self.tasks.clone();

        Box::pin(stream! {
            human.arm();
            let turn_task = tasks.start("agent-turn");
            if !OpenAiProvider::api_key_present() {
                human.disarm();
                tasks.finish(turn_task, false, "missing api key");
                yield AgentEvent::Error(
                    "OPENAI_API_KEY is not set — export it before chatting".into(),
                );
                return;
            }

            let client = match OpenAI::from_env() {
                Ok(c) => c,
                Err(err) => {
                    human.disarm();
                    tasks.finish(turn_task, false, "client error");
                    yield AgentEvent::Error(format!("openai client: {err}"));
                    return;
                }
            };
            let model = client.chat(&model_name);
            let tool_defs = tools.rig_definitions();
            // Rebuild each run so README / manifests stay fresh (Cursor-style context).
            let system_preamble = prompt::build_preamble();

            let mut transcript: Vec<Message> = history
                .into_iter()
                .map(|turn| match turn.role {
                    TurnRole::User => Message::user(turn.content),
                    TurnRole::Assistant => Message::assistant(turn.content),
                })
                .collect();
            transcript.push(Message::user(prompt));

            for _turn in 0..MAX_TOOL_TURNS {
                if cancel.is_cancelled() || human.is_interrupted() || human.poll_mouse_drift() {
                    human.disarm();
                    yield AgentEvent::Cancelled;
                    return;
                }

                let mut prefix = transcript.clone();
                let Some(last) = prefix.pop() else {
                    human.disarm();
                    yield AgentEvent::Error("empty transcript".into());
                    return;
                };

                let mut request = CompletionRequest::new(last)
                    .preamble(system_preamble.clone())
                    .messages(prefix);
                if !tool_defs.is_empty() {
                    request = request.tools(tool_defs.clone());
                }

                let mut stream = match model.stream(request) {
                    Ok(s) => s,
                    Err(err) => {
                        human.disarm();
                        yield AgentEvent::Error(format_stream_open_error(&err));
                        return;
                    }
                };

                let mut text_buf = String::new();
                let mut thinking_buf = String::new();
                let mut tool_calls: Vec<ToolCall> = Vec::new();
                let mut seen_call_ids = HashSet::new();
                let mut cancelled = false;

                loop {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => {
                            cancelled = true;
                            break;
                        }
                        item = stream.next() => {
                            match item {
                                Some(Ok(Item::Event(StreamEvent::Text { text, .. }))) => {
                                    if !text.is_empty() {
                                        text_buf.push_str(&text);
                                        yield AgentEvent::TextDelta(text);
                                    }
                                }
                                Some(Ok(Item::Event(StreamEvent::Reasoning { text, .. }))) => {
                                    if !text.is_empty() {
                                        thinking_buf.push_str(&text);
                                        yield AgentEvent::ThinkingDelta(text);
                                    }
                                }
                                Some(Ok(Item::Event(StreamEvent::End { content, .. }))) => {
                                    match content {
                                        AssistantContent::ToolCall(call) => {
                                            let id = call.id.to_string();
                                            if seen_call_ids.insert(id) {
                                                tool_calls.push(call);
                                            }
                                        }
                                        AssistantContent::Text(t) => {
                                            if text_buf.is_empty() && !t.text.is_empty() {
                                                text_buf.push_str(&t.text);
                                                yield AgentEvent::TextDelta(t.text);
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                Some(Ok(_)) => {}
                Some(Err(err)) => {
                                    human.disarm();
                                    yield AgentEvent::Error(format!("stream error: {err}"));
                                    return;
                                }
                                None => break,
                            }
                        }
                    }
                }

                if cancelled || human.is_interrupted() || human.poll_mouse_drift() {
                    human.disarm();
                    yield AgentEvent::Cancelled;
                    return;
                }


                let partial = stream.partial();
                for call in partial.tool_calls() {
                    let id = call.id.to_string();
                    if seen_call_ids.insert(id) {
                        tool_calls.push(call.clone());
                    }
                }

                let final_text = partial.text();
                if let Some(rest) = final_text.strip_prefix(&text_buf) {
                    if !rest.is_empty() {
                        text_buf.push_str(rest);
                        yield AgentEvent::TextDelta(rest.to_string());
                    }
                } else if text_buf.is_empty() && !final_text.is_empty() {
                    text_buf.push_str(&final_text);
                    yield AgentEvent::TextDelta(final_text);
                }

                let mut assistant_content: Vec<AssistantContent> = Vec::new();
                if let Some(msg) = partial.message() {
                    if let Message::Assistant { content, .. } = msg {
                        assistant_content = content;
                    }
                }
                if assistant_content.is_empty() {
                    if !text_buf.is_empty() {
                        assistant_content.push(AssistantContent::text(text_buf.clone()));
                    }
                    for call in &tool_calls {
                        assistant_content.push(AssistantContent::ToolCall(call.clone()));
                    }
                }

                if !assistant_content.is_empty() {
                    transcript.push(Message::Assistant {
                        id: partial.message_id.clone(),
                        content: assistant_content,
                    });
                }

                if tool_calls.is_empty() {
                    human.disarm();
                    tasks.finish(turn_task, true, "done");
                    yield AgentEvent::Done;
                    return;
                }

                let mut results = Vec::new();
                let mut batch_names: Vec<String> = Vec::new();

                let all_safe = tool_calls.len() > 1
                    && tool_calls.iter().all(|c| {
                        matches!(
                            tools.permission_of(&c.function.name),
                            Some(PermissionLevel::Safe)
                        )
                    });

                if all_safe {
                    // Parallel Safe batch: start all, join_all, then end all.
                    for call in &tool_calls {
                        let name = call.function.name.to_string();
                        batch_names.push(name.clone());
                        yield AgentEvent::ToolStart { name };
                    }
                    if cancel.is_cancelled()
                        || human.is_interrupted()
                        || human.poll_mouse_drift()
                    {
                        human.disarm();
                        yield AgentEvent::Cancelled;
                        return;
                    }

                    let exec_futs: Vec<_> = tool_calls
                        .iter()
                        .map(|call| {
                            let name = call.function.name.to_string();
                            let args = call.function.arguments.clone();
                            let tools = Arc::clone(&tools);
                            let tasks = tasks.clone();
                            async move {
                                let tool_id = tasks.start(name.clone());
                                let outcome = match with_tool_timeout(tools.execute(&name, args)).await
                                {
                                    Ok(output) => {
                                        tasks.finish(tool_id, true, truncate(&output, 80));
                                        Ok(output)
                                    }
                                    Err(err) => {
                                        tasks.finish(tool_id, false, err.to_string());
                                        Err(err.to_string())
                                    }
                                };
                                (name, outcome)
                            }
                        })
                        .collect();
                    let joined = futures::future::join_all(exec_futs).await;

                    for (call, (name, outcome)) in tool_calls.iter().zip(joined.into_iter()) {
                        let (ok, summary) = match &outcome {
                            Ok(output) => (true, truncate(output, 180)),
                            Err(err) => (false, err.clone()),
                        };
                        yield AgentEvent::ToolEnd {
                            name: name.clone(),
                            ok,
                            summary,
                        };
                        let body = match outcome {
                            Ok(output) => output,
                            Err(err) => format!("ERROR: {err}"),
                        };
                        results.push(call.result(vec![ToolResultContent::text(body)]));
                    }
                } else {
                    for call in &tool_calls {
                        if cancel.is_cancelled()
                            || human.is_interrupted()
                            || human.poll_mouse_drift()
                        {
                            human.disarm();
                            yield AgentEvent::Cancelled;
                            return;
                        }

                        let name = call.function.name.to_string();
                        batch_names.push(name.clone());
                        yield AgentEvent::ToolStart { name: name.clone() };

                        let level = tools
                            .permission_of(&name)
                            .unwrap_or(PermissionLevel::Dangerous);

                        let outcome = match permissions.check(level, &name) {
                            PermissionDecision::Allow => {
                                let tool_id = tasks.start(name.clone());
                                let res = match with_tool_timeout(
                                    tools.execute(&name, call.function.arguments.clone()),
                                )
                                .await
                                {
                                    Ok(output) => {
                                        tasks.finish(tool_id, true, truncate(&output, 80));
                                        Ok(output)
                                    }
                                    Err(err) => {
                                        tasks.finish(tool_id, false, err.to_string());
                                        Err(err.to_string())
                                    }
                                };
                                res
                            }
                            PermissionDecision::Ask => {
                                let detail = summarize_tool_args(&name, &call.function.arguments);
                                let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
                                yield AgentEvent::PermissionAsk {
                                    tool: name.clone(),
                                    detail,
                                    reply: reply_tx,
                                };
                                match reply_rx.await {
                                    Ok(true) => {
                                        let tool_id = tasks.start(name.clone());
                                        match with_tool_timeout(
                                            tools.execute(&name, call.function.arguments.clone()),
                                        )
                                        .await
                                        {
                                            Ok(output) => {
                                                tasks.finish(tool_id, true, truncate(&output, 80));
                                                Ok(output)
                                            }
                                            Err(err) => {
                                                tasks.finish(tool_id, false, err.to_string());
                                                Err(err.to_string())
                                            }
                                        }
                                    }
                                    Ok(false) => Err(format!("user denied tool `{name}`")),
                                    Err(_) => Err(format!("permission prompt closed for `{name}`")),
                                }
                            }
                            PermissionDecision::Deny { reason } => Err(reason),
                        };

                        let (ok, summary) = match &outcome {
                            Ok(output) => (true, truncate(output, 180)),
                            Err(err) => (false, err.clone()),
                        };
                        if ok
                            && matches!(
                                name.as_str(),
                                "move_mouse" | "mouse_click" | "mouse_scroll"
                            )
                        {
                            human.note_current_mouse();
                        }
                        yield AgentEvent::ToolEnd {
                            name: name.clone(),
                            ok,
                            summary,
                        };

                        let body = match outcome {
                            Ok(output) => output,
                            Err(err) => format!("ERROR: {err}"),
                        };
                        results.push(call.result(vec![ToolResultContent::text(body)]));
                    }
                }

                transcript.push(Message::tool_results(results));

                let vision_mode = vision_attach_for(&batch_names);
                if !matches!(vision_mode, VisionAttach::None) {
                    if cancel.is_cancelled()
                        || human.is_interrupted()
                        || human.poll_mouse_drift()
                    {
                        human.disarm();
                        yield AgentEvent::Cancelled;
                        return;
                    }

                    if matches!(vision_mode, VisionAttach::AfterNavigation) {
                        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                    }

                    yield AgentEvent::ToolStart {
                        name: "vision".into(),
                    };
                    let vision = tokio::task::spawn_blocking(move || match vision_mode {
                        VisionAttach::FromScreenshot => capture_or_cached(),
                        VisionAttach::AfterNavigation => capture_primary(),
                        VisionAttach::None => unreachable!(),
                    })
                    .await;
                    match vision {
                        Ok(Ok(shot)) => {
                            yield AgentEvent::ToolEnd {
                                name: "vision".into(),
                                ok: true,
                                summary: shot.summary(),
                            };
                            strip_vision_images(&mut transcript);
                            let b64 = shot.jpeg_base64();
                            let hint = match vision_mode {
                                VisionAttach::FromScreenshot => {
                                    "Screen frame (local capture → vision). Act next or stop if done."
                                }
                                VisionAttach::AfterNavigation => {
                                    "Screen after navigation. Confirm the page, then act or stop."
                                }
                                VisionAttach::None => "",
                            };
                            transcript.push(Message::User {
                                content: vec![
                                    UserContent::text(format!(
                                        "{hint} ({}x{}).",
                                        shot.width, shot.height
                                    )),
                                    UserContent::image_base64(
                                        b64,
                                        Some(ImageMediaType::JPEG),
                                        Some(ImageDetail::Low),
                                    ),
                                ],
                            });
                        }
                        Ok(Err(err)) => {
                            yield AgentEvent::ToolEnd {
                                name: "vision".into(),
                                ok: false,
                                summary: err.to_string(),
                            };
                            transcript.push(Message::user(format!(
                                "vision capture failed: {err}. Continue with local tools / keyboard."
                            )));
                        }
                        Err(err) => {
                            yield AgentEvent::ToolEnd {
                                name: "vision".into(),
                                ok: false,
                                summary: format!("join: {err}"),
                            };
                        }
                    }
                }
            }

            human.disarm();
            tasks.finish(turn_task, false, "max tool rounds");
            yield AgentEvent::Error(format!(
                "stopped after {MAX_TOOL_TURNS} tool rounds — try a simpler request"
            ));
        })
    }
}

fn truncate(s: &str, max: usize) -> String {
    let mut t = s.replace('\n', " ");
    if t.chars().count() > max {
        t = t.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
    }
    t
}

fn format_stream_open_error(err: &impl std::fmt::Display) -> String {
    let text = err.to_string();
    if text.to_ascii_lowercase().contains("raw") && text.to_ascii_lowercase().contains("base64") {
        return format!(
            "stream open failed (image encoding): {text}. \
             Screenshots must be base64 — restart after update."
        );
    }
    if text.to_ascii_lowercase().contains("rate") || text.contains("429") {
        return format!("stream open failed (rate limit): {text}. Wait a few seconds and retry.");
    }
    if text.contains("401") || text.to_ascii_lowercase().contains("auth") {
        return format!("stream open failed (auth): {text}. Check OPENAI_API_KEY.");
    }
    if text.contains("context") || text.contains("token") || text.contains("too large") {
        return format!(
            "stream open failed (payload too large): {text}. \
             Try /clear and a shorter task."
        );
    }
    format!("stream open failed: {text}")
}

fn strip_vision_images(transcript: &mut Vec<Message>) {
    for msg in transcript.iter_mut() {
        if let Message::User { content } = msg {
            content.retain(|part| !matches!(part, UserContent::Image(_)));
            if content.is_empty() {
                content.push(UserContent::text("(previous screenshot omitted)"));
            }
        }
    }
}

fn summarize_tool_args(name: &str, args: &serde_json::Value) -> String {
    let compact = match name {
        "write_file" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("?");
            let bytes = args
                .get("content")
                .and_then(|v| v.as_str())
                .map(|s| s.len())
                .unwrap_or(0);
            format!("path={path}  bytes={bytes}")
        }
        "str_replace" | "insert_lines" | "delete_lines" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("?");
            format!("path={path}")
        }
        "git_commit" => {
            let msg = args.get("message").and_then(|v| v.as_str()).unwrap_or("?");
            truncate(msg, 100)
        }
        "run_command" => {
            let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("?");
            truncate(cmd, 120)
        }
        "mkdir" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("?");
            format!("path={path}")
        }
        "move_mouse" => {
            let x = args.get("x").unwrap_or(&serde_json::Value::Null);
            let y = args.get("y").unwrap_or(&serde_json::Value::Null);
            let rel = args
                .get("relative")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            format!("x={x} y={y} relative={rel}")
        }
        "mouse_click" => {
            let button = args
                .get("button")
                .and_then(|v| v.as_str())
                .unwrap_or("left");
            let count = args.get("count").and_then(|v| v.as_u64()).unwrap_or(1);
            format!("button={button} count={count}")
        }
        "type_text" => {
            let n = args
                .get("text")
                .and_then(|v| v.as_str())
                .map(|s| s.chars().count())
                .unwrap_or(0);
            format!("chars={n}")
        }
        "key_press" => {
            let key = args.get("key").and_then(|v| v.as_str()).unwrap_or("?");
            format!("key={key}")
        }
        "open_url" => {
            let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("?");
            truncate(url, 120)
        }
        _ => truncate(&args.to_string(), 120),
    };
    format!("{name}  ·  {compact}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_shortens() {
        let s = truncate("abcdefghijklmnopqrstuvwxyz", 10);
        assert!(s.chars().count() <= 10);
        assert!(s.ends_with('…'));
    }

    #[test]
    fn strip_vision_removes_images() {
        let mut transcript = vec![Message::User {
            content: vec![
                UserContent::text("screen"),
                UserContent::image_base64(
                    "abc",
                    Some(ImageMediaType::JPEG),
                    Some(ImageDetail::Low),
                ),
            ],
        }];
        strip_vision_images(&mut transcript);
        match &transcript[0] {
            Message::User { content } => {
                assert_eq!(content.len(), 1);
                assert!(matches!(content[0], UserContent::Text(_)));
            }
            _ => panic!("expected user message"),
        }
    }

    #[test]
    fn format_stream_open_hints_raw_image() {
        let msg = format_stream_open_error(
            &"request error: Raw files not supported, encode as base64 first",
        );
        assert!(msg.contains("image encoding"));
    }
}
