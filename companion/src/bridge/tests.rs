use super::*;
use std::sync::Mutex;

struct FakeT3 {
    calls: Mutex<Vec<(String, Value)>>,
    /// When each call began, on the rig's clock.
    call_times: Mutex<Vec<i64>>,
    threads: Mutex<Vec<Value>>,
    /// false: what's pending is an approval, which T3's pending list leaves out.
    questions: Mutex<bool>,
    /// The pending questions' ids, oldest first, as T3 lists them.
    request_ids: Mutex<Vec<&'static str>>,
    /// The server's own environment id; "local" also links a Mac.
    env_id: Mutex<String>,
    /// The machines the "local" server links.
    links: Mutex<Value>,
    /// Calls that take a while (ms, on the rig's clock) or fail, by tool name.
    delays: Mutex<HashMap<String, i64>>,
    failing: Mutex<HashMap<String, String>>,
    clock: Mutex<Option<Arc<Mutex<i64>>>>,
    /// Threads reads find but lists leave out.
    unlisted: Mutex<Vec<Value>>,
    /// Each thread's messages (two short ones when not set).
    messages: Mutex<HashMap<String, Vec<Value>>>,
    /// What the settled list holds, newest first.
    settled: Mutex<Vec<Value>>,
    /// Each thread's activity (its messages when not set), and the full text of items read
    /// by id, a piece at a time.
    activity: Mutex<HashMap<String, Vec<Value>>>,
    item_texts: Mutex<HashMap<String, String>>,
    /// Each machine's projects ("local" for the server's own; one app project when not set).
    projects: Mutex<HashMap<String, Value>>,
    /// Each machine's "New thread mode" preference (left out when not set).
    thread_modes: Mutex<HashMap<String, &'static str>>,
    /// The launches T3 made a new worktree for (their titles).
    worktree_launches: Mutex<Vec<String>>,
    /// The server version each machine reports (left out when not set).
    versions: Mutex<HashMap<String, &'static str>>,
    /// Whether the threads' agents watch their pull requests.
    watching: Mutex<bool>,
    /// Images uploaded: the address, its content type and how many bytes.
    uploads: Mutex<Vec<(String, String, usize)>>,
    /// What each thread runs on (`t3_thread_configure`), and what the machines offer.
    configs: Mutex<HashMap<String, Value>>,
    capabilities: Mutex<Value>,
    /// A thread's latest runs, as a read of it lists them.
    runs: Mutex<Value>,
    /// A read of an item from this offset on fails, once.
    fail_offset_once: Mutex<Option<u64>>,
    /// The title T3 generates for a thread launched with `generateTitle`, and when (on the
    /// rig's clock) it replaces the seed.
    generating: Mutex<Option<(String, String, i64)>>,
    /// The pending request's questions, as T3 reads them.
    asked: Mutex<Value>,
    /// Messages sent with attachments, and the keyed ones by key with what each sent.
    attachment_messages: Mutex<Vec<Value>>,
    attachment_keys: Mutex<HashMap<String, (Value, Value)>>,
    /// Reads give your quotes as links, as T3 before 0.1.17 read them.
    quotes_as_links: Mutex<bool>,
}

/// Inputs T3 added after the T3 Code the tool fixture was recorded from, by tool, and the
/// version that added each: a machine on an older T3 refuses them as it does any input it
/// doesn't know, and so does this server passing a call on to a linked machine.
const NEWER_INPUTS: [(&str, &str, [u64; 3]); 2] = [
    ("t3_thread_launch", "generateTitle", [0, 1, 12]),
    ("t3_thread_send_attachments", "clientRequestId", [0, 1, 17]),
];

/// How long T3 takes to generate a launched thread's title.
const TITLE_GENERATION_MS: i64 = 4_000;

/// A read of the open thread's activity for its pictures and cards, not a working thread's
/// pending check (which reads only its latest few items).
fn is_scan(args: &Value) -> bool {
    args["view"] == "activity" && args["limit"] != CARD_LOOKBACK
}

/// A thread as T3 0.1.10 lists or reads it: only its open pull requests, with how many are
/// linked and how many open beside them. `list_thread_pull_requests` still gives them all.
fn as_t3_lists(mut thread: Value) -> Value {
    // T3 0.1.16 sends a group's id and name together, and omits an absent group. Since
    // 0.1.17 a group can carry an icon, left out when it has none.
    if thread["group"].is_null() {
        thread.as_object_mut().unwrap().remove("group");
    } else if let Some(icon) = thread["group"].get("icon") {
        assert_t3_group_icon(icon);
    }
    if thread.as_object_mut().unwrap().remove("pinnedAt").is_some_and(|at| at.is_string()) {
        thread["pinned"] = json!(true);
    }
    if thread["relationshipToParent"] == "subagent" && thread["creationSource"] == "provider" {
        thread["readOnly"] = json!(true);
    }
    // Since T3 0.1.18 the copy a finished move left behind names where the thread continues.
    if let Some(handoff) = thread.as_object_mut().unwrap().remove("handoff").filter(|h| h["state"] == "departed") {
        thread["movedTo"] = json!({ "environmentId": handoff["environmentId"], "label": handoff["label"], "threadId": handoff["threadId"] });
    }
    if let Some(prs) = thread["pullRequests"].as_array().cloned() {
        let open: Vec<Value> = prs.iter().filter(|pr| pull_request_open(pr)).cloned().collect();
        thread["pullRequestCount"] = json!(prs.len());
        thread["openPullRequestCount"] = json!(open.len());
        thread["pullRequests"] = json!(open);
    }
    thread
}

/// A group's icon as T3 0.1.17 stores one: a Lucide icon or a monogram, each with one of its
/// 18 colors, or an emoji with none.
fn assert_t3_group_icon(icon: &Value) {
    const COLORS: [&str; 18] = ["gray", "red", "orange", "amber", "yellow", "lime", "green", "emerald", "teal", "cyan", "sky", "blue", "indigo", "violet", "purple", "fuchsia", "pink", "rose"];
    let mut fields: Vec<&str> = icon.as_object().expect("an icon is an object").keys().map(String::as_str).collect();
    fields.sort_unstable();
    let (kind, expected): (&str, &[&str]) = match str_of(&icon["kind"]) {
        "lucide" => ("lucide", &["color", "kind", "name"]),
        "monogram" => ("monogram", &["color", "kind", "text"]),
        "emoji" => ("emoji", &["emoji", "kind"]),
        other => panic!("T3 has no {other:?} icon"),
    };
    assert_eq!(fields, expected, "a {kind} icon's fields");
    if kind != "emoji" {
        assert!(COLORS.contains(&str_of(&icon["color"])), "T3 has no {} color", icon["color"]);
    }
}

/// An item's text cut to `max` chars from `offset`, as T3 cuts it.
fn cut_text(item: &mut Value, max: usize, offset: usize) {
    let text: Vec<char> = str_of(&item["text"]).chars().collect();
    let end = (offset + max).min(text.len());
    item["text"] = json!(text[offset.min(end)..end].iter().collect::<String>());
    item["textTruncated"] = json!(end < text.len());
    item["nextTextOffset"] = if end < text.len() { json!(end) } else { Value::Null };
}

impl FakeT3 {
    /// A message's text as reads give it.
    fn read_quotes(&self, text: &str) -> String {
        if *self.quotes_as_links.lock().unwrap() { text.to_string() } else { crate::cites::expand_as_t3_reads(text) }
    }

    fn new() -> Arc<FakeT3> {
        Arc::new(FakeT3 {
            calls: Mutex::new(Vec::new()),
            call_times: Mutex::new(Vec::new()),
            threads: Mutex::new(vec![json!({
                "threadId": "t1", "projectId": "p1", "title": "Fix tests", "status": "running",
                "settled": false, "updatedAt": "2026-11-06T10:00:00Z", "itemCount": 3
            })]),
            questions: Mutex::new(true),
            request_ids: Mutex::new(vec!["runtime-request:a-very-long-id"]),
            env_id: Mutex::new("local".into()),
            links: Mutex::new(json!([{ "environmentId": "mac", "label": "Mac", "status": "reachable" }])),
            delays: Mutex::new(HashMap::new()),
            failing: Mutex::new(HashMap::new()),
            clock: Mutex::new(None),
            unlisted: Mutex::new(Vec::new()),
            messages: Mutex::new(HashMap::new()),
            settled: Mutex::new(Vec::new()),
            activity: Mutex::new(HashMap::new()),
            projects: Mutex::new(HashMap::new()),
            thread_modes: Mutex::new(HashMap::new()),
            worktree_launches: Mutex::new(Vec::new()),
            versions: Mutex::new(HashMap::new()),
            item_texts: Mutex::new(HashMap::new()),
            watching: Mutex::new(false),
            uploads: Mutex::new(Vec::new()),
            configs: Mutex::new(HashMap::new()),
            capabilities: Mutex::new(json!({})),
            runs: Mutex::new(json!([])),
            fail_offset_once: Mutex::new(None),
            generating: Mutex::new(None),
            attachment_messages: Mutex::new(Vec::new()),
            attachment_keys: Mutex::new(HashMap::new()),
            asked: Mutex::new(json!([
                { "id": "Which color?", "header": "Color", "question": "Which color?", "multiSelect": false,
                  "options": [{ "label": "Red", "description": "Warm" },
                              { "label": "Blue", "description": "Cool", "preview": "```css
.sky | .sea {
  color: blue;
}
```" }] },
                { "id": "Which extras?", "header": "Extras", "question": "Which extras?", "multiSelect": true,
                  "options": [{ "label": "Sound", "description": "" }, { "label": "Chat line", "description": "" }] },
            ])),
            quotes_as_links: Mutex::new(false),
        })
    }

    fn set(&self, status: &str, updated_at: &str) {
        let mut threads = self.threads.lock().unwrap();
        threads[0]["status"] = json!(status);
        threads[0]["updatedAt"] = json!(updated_at);
    }

    /// T3 0.1.17 still lists and reads the awaited tasks without their user-action marks.
    /// Only the completed tool call in activity says which ones need the user.
    fn background_wait(&self, id: &str, needs_user: bool) {
        let mut activity = self.activity.lock().unwrap();
        let items = activity.entry("t1".into()).or_default();
        let result = json!({ "matched": [id], "unmatched": [] });
        let call = json!({
            "toolName": "mcp__t3-code__t3_background_wait",
            "input": { "taskIds": [id], "waiting": true, "needsUserAction": needs_user },
            "output": { "content": result.to_string(), "structuredContent": result }
        });
        items.push(json!({ "position": items.len(), "visibility": "local", "type": "dynamic_tool", "status": "completed", "text": call.to_string() }));
        items.push(json!({ "position": items.len(), "type": "assistant_message", "text": "Waiting" }));
        items.push(json!({ "position": items.len(), "type": "checkpoint", "text": "[]" }));
        let mut threads = self.threads.lock().unwrap();
        threads[0]["itemCount"] = json!(items.len());
        threads[0]["pendingRequestCount"] = json!(0);
        let tasks = threads[0].as_object_mut().unwrap().entry("pendingBackgroundTasks").or_insert_with(|| json!([]));
        if !tasks.as_array().unwrap().iter().any(|task| task["taskId"] == id) {
            tasks.as_array_mut().unwrap().push(json!({ "kind": "command", "taskId": id, "awaited": true }));
        }
    }

    /// The thread a read asks for (the first one if it names none).
    fn thread(&self, id: &Value) -> Value {
        let threads = self.threads.lock().unwrap();
        let unlisted = self.unlisted.lock().unwrap();
        let settled = self.settled.lock().unwrap();
        threads.iter().chain(unlisted.iter()).chain(settled.iter()).find(|t| t["threadId"] == *id).unwrap_or(&threads[0]).clone()
    }

    /// Whether a launch's project is listed with a folder that has no Git repository.
    fn not_a_repository(&self, args: &Value) -> bool {
        let env = args["environmentId"].as_str().unwrap_or("local");
        let projects = self.projects.lock().unwrap().get(env).cloned().unwrap_or_default();
        let Some(p) = projects.as_array().into_iter().flatten().find(|p| p["id"] == args["projectId"]).cloned() else { return false };
        let root = std::path::Path::new(str_of(&p["workspaceRoot"]));
        p["workspaceRoot"].is_string() && !root.ancestors().any(|dir| dir.join(".git").exists())
    }

    fn calls_to(&self, name: &str) -> Vec<Value> {
        self.calls.lock().unwrap().iter().filter(|(n, _)| n == name).map(|(_, a)| a.clone()).collect()
    }

    /// Calls to `name`, with when each began.
    fn calls_at(&self, name: &str) -> Vec<(Value, i64)> {
        let times = self.call_times.lock().unwrap();
        self.calls.lock().unwrap().iter().zip(times.iter()).filter(|((n, _), _)| n == name).map(|((_, a), t)| (a.clone(), *t)).collect()
    }
}

/// Why T3 refuses a call that has a top-level argument its tool doesn't declare, as T3 Code
/// 0.1.10 and later do, going by the tools as recorded (`tests/fixtures/t3-tools.json`).
fn undeclared_argument(name: &str, args: &Value) -> Option<String> {
    static TOOLS: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| serde_json::from_str(include_str!("../../tests/fixtures/t3-tools.json")).unwrap());
    let inputs = TOOLS["tools"][name]["inputs"].as_object()?;
    let newer = |k: &str| NEWER_INPUTS.iter().any(|(tool, input, _)| *tool == name && *input == k);
    let unknown = args.as_object()?.keys().find(|k| !inputs.contains_key(*k) && !newer(k))?;
    let accepted: Vec<&str> = inputs.keys().map(String::as_str).collect();
    Some(format!("Invalid parameters for tool '{name}': Unknown argument \"{unknown}\". Accepted arguments: {}.", accepted.join(", ")))
}

impl T3 for FakeT3 {
    fn call(&self, name: &str, args: Value) -> Result<Value, T3Error> {
        {
            let mut calls = self.calls.lock().unwrap();
            calls.push((name.to_string(), args.clone()));
            let at = self.clock.lock().unwrap().as_ref().map_or(0, |clock| *clock.lock().unwrap());
            self.call_times.lock().unwrap().push(at);
        }
        if let Some(message) = undeclared_argument(name, &args) {
            return Err(T3Error::Other(message));
        }
        let target = args["environmentId"].as_str().unwrap_or("local").to_string();
        for (tool, input, since) in NEWER_INPUTS {
            let versions = self.versions.lock().unwrap();
            let takes = |env: &str| versions.get(env).is_some_and(|v| runs_at_least(v, since));
            if tool == name && !args[input].is_null() && !(takes("local") && takes(&target)) {
                return Err(T3Error::Other(format!("Invalid parameters for tool '{name}': Unknown argument \"{input}\". Accepted arguments: ...")));
            }
        }
        let now = self.clock.lock().unwrap().as_ref().map_or(0, |clock| *clock.lock().unwrap());
        // As T3: a snooze whose wake has passed has ended.
        for t in self.threads.lock().unwrap().iter_mut().filter(|t| t["snoozedUntil"].as_str().is_some_and(|until| iso_seconds(until) * 1000 <= now)) {
            t["snoozed"] = json!(false);
            t["snoozedUntil"] = Value::Null;
        }
        let due = self.generating.lock().unwrap().take_if(|(_, _, at)| *at <= now);
        if let Some((id, title, _)) = due {
            if let Some(thread) = self.threads.lock().unwrap().iter_mut().find(|t| t["threadId"] == id.as_str()) {
                thread["title"] = json!(title);
            }
        }
        if let (Some(ms), Some(clock)) = (self.delays.lock().unwrap().get(name), self.clock.lock().unwrap().as_ref()) {
            *clock.lock().unwrap() += ms;
        }
        if let Some(message) = self.failing.lock().unwrap().get(name) {
            return Err(T3Error::Other(message.clone()));
        }
        Ok(match name {
            "t3_environment_links" => {
                let env_id = self.env_id.lock().unwrap().clone();
                let links = if env_id == "local" { self.links.lock().unwrap().clone() } else { json!([]) };
                json!({ "environmentId": env_id, "links": links })
            }
            "t3_environment_read" if !self.thread_modes.lock().unwrap().is_empty() || !self.versions.lock().unwrap().is_empty() => {
                let env = args["environmentId"].as_str().unwrap_or("local");
                json!({
                    "label": env,
                    "serverVersion": self.versions.lock().unwrap().get(env),
                    "preferences": { "defaultThreadEnvMode": self.thread_modes.lock().unwrap().get(env) },
                })
            }
            // The "local" server leaves its name out, as an older T3 might.
            "t3_environment_read" if *self.env_id.lock().unwrap() != "local" => json!({ "label": "Server B" }),
            // As T3 Code 0.1.10 refuses a new worktree for a project whose folder isn't in
            // a Git repository (it looks on disk), before making a thread.
            "t3_thread_launch" if args["workspaceStrategy"]["type"] == "worktree" && self.not_a_repository(&args) => {
                let env = args["environmentId"].as_str().unwrap_or("local");
                let projects = self.projects.lock().unwrap().get(env).cloned().unwrap_or_default();
                let p = projects.as_array().into_iter().flatten().find(|p| p["id"] == args["projectId"]).cloned().unwrap_or_default();
                return Err(T3Error::Other(format!(
                    "Project \"{}\" ({}) is not a Git repository. No thread was created. Use workspaceStrategy: {{type: \"root\"}}, or pass the projectId of a Git repository.",
                    str_of(&p["title"]), str_of(&p["workspaceRoot"])
                )));
            }
            // As T3 Code 0.1.11 launches for an outside caller: a project thread with no
            // workspaceStrategy gets a new worktree when the project's own mode, or else its
            // machine's preference, is a new worktree.
            "t3_thread_launch" => {
                let env = args["environmentId"].as_str().unwrap_or("local");
                let projects = self.projects.lock().unwrap().get(env).cloned().unwrap_or_default();
                let project = projects.as_array().into_iter().flatten().find(|p| p["id"] == args["projectId"]).cloned();
                let default = project.as_ref().and_then(|p| p["defaultThreadEnvMode"].as_str().map(str::to_string))
                    .or_else(|| self.thread_modes.lock().unwrap().get(env).map(|m| m.to_string()));
                let worktree = match args["workspaceStrategy"]["type"].as_str() {
                    Some(kind) => kind == "worktree",
                    None => args["projectId"].is_string() && default.as_deref() == Some("worktree"),
                };
                if worktree {
                    self.worktree_launches.lock().unwrap().push(str_of(&args["title"]).to_string());
                }
                // As T3 Code 0.1.12 launches with generateTitle: the thread has the title it was
                // given, then the one generated from its first message, a few seconds later.
                if args["generateTitle"] == true {
                    if str_of(&args["message"]).trim().is_empty() && args["attachments"].as_array().is_none_or(Vec::is_empty) {
                        return Err(T3Error::Other("Title generation requires a message or attachments. No thread was created.".into()));
                    }
                    self.threads.lock().unwrap().push(json!({
                        "threadId": "new1", "projectId": args["projectId"], "title": args["title"], "status": "running",
                        "createdBy": "agent", "settled": false, "updatedAt": "2026-11-06T10:00:00Z", "itemCount": 1,
                    }));
                    *self.generating.lock().unwrap() = Some(("new1".into(), "Generated Title".into(), now + TITLE_GENERATION_MS));
                }
                json!({ "threadId": "new1" })
            }
            // T3 answers a send with the message it made, among other things.
            "t3_thread_send" if as_t3_lists(self.thread(&args["threadId"]))["readOnly"] == true => {
                return Err(T3Error::Other("Nothing was sent: this subagent is read-only.".into()));
            }
            // It takes no new turn, with attachments or not; settle, snooze and the rest still work.
            "t3_thread_send" | "t3_thread_send_attachments" if as_t3_lists(self.thread(&args["threadId"]))["movedTo"].is_object() => {
                return Err(T3Error::Other(format!("This thread moved to {}. Continue it there.", str_of(&self.thread(&args["threadId"])["handoff"]["label"]))));
            }
            "t3_thread_send" => json!({ "threadId": args["threadId"], "messageId": format!("message:{}", str_of(&args["message"])), "delivery": "started" }),
            // As T3 Code 0.1.17: a send whose key T3 has seen sends nothing and answers as the
            // first did, or is refused if it asks for something else.
            "t3_thread_send_attachments" => {
                let mut asked = args.clone();
                let key = asked.as_object_mut().unwrap().remove("clientRequestId");
                let mut keys = self.attachment_keys.lock().unwrap();
                match key.as_ref().and_then(|key| keys.get(str_of(key))) {
                    Some((first, sent)) if *first == asked => sent.clone(),
                    Some(_) => return Err(T3Error::Other("This clientRequestId was already used for another send. Use a new key for a new message.".into())),
                    None => {
                        let mut messages = self.attachment_messages.lock().unwrap();
                        messages.push(asked.clone());
                        let sent = json!({ "threadId": args["threadId"], "messageId": format!("attachment:{}", str_of(&args["message"])), "status": "started" });
                        if let Some(key) = key {
                            keys.insert(str_of(&key).to_string(), (asked, sent.clone()));
                        }
                        sent
                    }
                }
            }
            "orchestrator_capabilities" => self.capabilities.lock().unwrap().clone(),
            // As T3 answers: a thread's settings, or a sequence number for a change, which
            // replaces the whole selection, options and all.
            "t3_thread_configure" => {
                let id = str_of(&args["threadId"]).to_string();
                let mut configs = self.configs.lock().unwrap();
                if args["modelSelection"].is_object() {
                    configs.entry(id).or_insert_with(|| json!({ "runtimeMode": "auto" }))["modelSelection"] = args["modelSelection"].clone();
                    json!({ "sequence": 1 })
                } else {
                    configs.get(&id).cloned().unwrap_or_else(|| json!({}))
                }
            }
            "list_thread_pull_requests" => {
                let prs = self.thread(&args["threadId"])["pullRequests"].clone();
                let watching = *self.watching.lock().unwrap();
                let prs: Vec<Value> = prs
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|mut pr| {
                        pr["watching"] = json!(watching);
                        pr
                    })
                    .collect();
                json!({ "pullRequests": prs, "nextCursor": null })
            }
            // As T3 answers: an id and an address that carries its own permission.
            "t3_attachment_prepare_upload" => {
                let n = self.calls_to("t3_attachment_prepare_upload").len() - 1;
                json!({ "attachmentId": format!("pending-{n}"), "relativeUrl": format!("/api/attachments/upload/token{n}"), "expiresAt": 0 })
            }
            // As T3 answers: the interrupt is requested for a run under way; with none, it
            // says so (or names how the last run ended).
            "t3_thread_interrupt" => {
                let thread = self.thread(&args["threadId"]);
                let answer = match str_of(&thread["status"]) {
                    s if working(s) => "interrupt_requested",
                    s @ ("completed" | "failed" | "cancelled" | "interrupted" | "rolled_back") => s,
                    _ => "no_active_run",
                };
                let run = (answer != "no_active_run").then(|| thread["activeRunId"].as_str().unwrap_or("run-1"));
                json!({ "threadId": args["threadId"], "runId": run, "status": answer })
            }
            "t3_thread_force_stop" => {
                let mut threads = self.threads.lock().unwrap();
                let Some(thread) = threads.iter_mut().find(|t| t["threadId"] == args["threadId"]) else {
                    return Err(T3Error::Other("thread not found".into()));
                };
                if args["runId"] != thread["activeRunId"].as_str().unwrap_or("run-1") {
                    return Err(T3Error::Other("thread_not_interruptible: A new turn started, so nothing was force stopped.".into()));
                }
                thread["status"] = json!("interrupted");
                thread["activeRunId"] = Value::Null;
                json!({ "outcome": "killed", "sharedWithThreadIds": [] })
            }
            "t3_project_list" => {
                let env = args["environmentId"].as_str().unwrap_or("local");
                let projects = self.projects.lock().unwrap().get(env).cloned();
                json!({ "projects": projects.unwrap_or_else(|| json!([{ "id": "p1", "title": "app" }])) })
            }
            "t3_thread_list" => {
                let mut threads = if args["settled"] == true { self.settled.lock().unwrap().clone() } else { self.threads.lock().unwrap().clone() };
                if args["settled"].is_null() {
                    threads.extend(self.settled.lock().unwrap().iter().cloned());
                }
                if args["projectId"].is_string() {
                    threads.retain(|t| t["projectId"] == args["projectId"]);
                }
                if args["includeSubagents"] == false && args["environmentId"].is_null() {
                    threads.retain(|t| t["relationshipToParent"] != "subagent");
                }
                if let Some(statuses) = args["statuses"].as_array() {
                    threads.retain(|t| statuses.contains(&t["status"]));
                }
                // Like T3, the list has no pending-question count or branch: only a thread read does.
                for t in &mut threads {
                    // A list includes false, a read only reports a pin when set.
                    t["pinned"] = json!(t["pinnedAt"].is_string());
                    t["waitingForInput"] = json!(t["pendingRequestCount"].as_u64().unwrap_or(0) > 0);
                    t.as_object_mut().unwrap().remove("pendingRequestCount");
                    t.as_object_mut().unwrap().remove("activeRunId");
                    t.as_object_mut().unwrap().remove("branch");
                }
                // A page at a time, as T3 pages: at most 100 from the cursor on.
                let limit = args["limit"].as_u64().unwrap_or(50) as usize;
                assert!(limit <= 100, "T3 refuses a limit over 100");
                let cursor = args["cursor"].as_u64().unwrap_or(0) as usize;
                let total = threads.len();
                let page: Vec<Value> = threads.into_iter().skip(cursor).take(limit).map(as_t3_lists).collect();
                let next = (cursor + page.len() < total).then_some(cursor + page.len());
                json!({ "threads": page, "nextCursor": next, "total": total })
            }
            "t3_thread_read" if args["itemId"].is_string() && args["textOffset"].is_u64() && *self.fail_offset_once.lock().unwrap() == args["textOffset"].as_u64() => {
                *self.fail_offset_once.lock().unwrap() = None;
                return Err(T3Error::Other("timed out".into()));
            }
            "t3_thread_read" if args["itemId"].is_string() => {
                let id = str_of(&args["itemId"]).to_string();
                let text = self.item_texts.lock().unwrap().get(&id).cloned().unwrap_or_default();
                // A message of yours (T3 0.1.17 reads its quotes as markers and a block of
                // them), else a tool's output.
                let yours = self.messages.lock().unwrap().values().flatten().any(|m| m["itemId"] == id.as_str() && m["type"] == "user_message");
                let (kind, text) = if yours { ("user_message", self.read_quotes(&text)) } else { ("dynamic_tool", text) };
                let mut item = json!({ "position": 1, "itemId": id, "type": kind, "status": "completed", "text": text });
                cut_text(&mut item, args["maxCharsPerItem"].as_u64().unwrap_or(50_000) as usize, args["textOffset"].as_u64().unwrap_or(0) as usize);
                json!({ "thread": as_t3_lists(self.thread(&args["threadId"])), "items": [item], "hasMore": false })
            }
            "t3_thread_read" if args["view"].is_string() => {
                // Messages (or activity) after afterPosition, a page at a time; with none, the newest page.
                let id = str_of(&args["threadId"]).to_string();
                let activity = if args["view"] == "activity" { self.activity.lock().unwrap().get(&id).cloned() } else { None };
                let max = args["maxCharsPerItem"].as_u64().unwrap_or(50_000) as usize;
                let cut = |items: Vec<Value>| -> Vec<Value> {
                    items
                        .into_iter()
                        .map(|mut it| {
                            // T3 0.1.16's timelineItem returns the inline link in text, but
                            // leaves out the composer context holding the file excerpt.
                            it.as_object_mut().unwrap().remove("context");
                            // T3 0.1.17 reads your quotes as markers and a block of them.
                            if it["type"] == "user_message" {
                                it["text"] = json!(self.read_quotes(str_of(&it["text"])));
                            }
                            cut_text(&mut it, max, 0);
                            it
                        })
                        .collect()
                };
                let all = activity.or_else(|| self.messages.lock().unwrap().get(&id).cloned()).map(cut).unwrap_or_else(|| {
                    vec![
                        json!({ "position": 0, "type": "user_message", "text": self.thread(&args["threadId"])["opening"].as_str().unwrap_or("hi"), "senderThreadId": self.thread(&args["threadId"])["sender"] }),
                        json!({ "position": 1, "type": "assistant_message", "text": "**done**" }),
                    ]
                });
                let limit = args["limit"].as_u64().unwrap_or(100) as usize;
                let Some(after) = args["afterPosition"].as_i64() else {
                    // No position: the newest `limit` items, oldest first, as T3 0.1.10 reads.
                    let start = all.len().saturating_sub(limit);
                    let page = &all[start..];
                    let mut result = json!({
                        "thread": as_t3_lists(self.thread(&args["threadId"])),
                        "items": page,
                        "hasMore": false,
                    });
                    if start > 0 && !page.is_empty() {
                        result["earlierPosition"] = page[0]["position"].clone();
                    }
                    return Ok(result);
                };
                let rest: Vec<Value> = all.into_iter().filter(|m| m["position"].as_i64().unwrap() > after).collect();
                let page: Vec<Value> = rest.iter().take(limit).cloned().collect();
                json!({
                    "thread": as_t3_lists(self.thread(&args["threadId"])),
                    "items": page,
                    "hasMore": rest.len() > limit,
                    "nextPosition": page.last().map(|m| m["position"].clone()),
                })
            }
            "t3_thread_read" => json!({ "thread": as_t3_lists(self.thread(&args["threadId"])), "recentRuns": *self.runs.lock().unwrap(), "items": [], "hasMore": false }),
            // Pending questions, in the shape T3 returns (see the probe in the commit log): a
            // second question in the same run lists after the first, which stays pending.
            "t3_pending_request" => match args["action"].as_str() {
                Some("list") if !*self.questions.lock().unwrap() => json!({ "requestIds": [] }),
                Some("list") => json!({ "requestIds": *self.request_ids.lock().unwrap() }),
                Some("read") => json!({ "requestId": args["requestId"], "questions": *self.asked.lock().unwrap() }),
                // As T3 0.1.13: an empty list answers a multi-select the provider doesn't
                // require ("none of these"), and a question marked `required: false` may have
                // no entry at all (skipped, as T3's window sends it). Any other question needs
                // a choice or words. An option with a `value` (an ACP agent's choice) is
                // answered by that value, as T3's window sends it: its label fails the agent's
                // form (T3 cancels it, or drops an optional answer; refused here, to be seen).
                Some("respond") => {
                    let asked = self.asked.lock().unwrap().clone();
                    let unanswered = asked.as_array().into_iter().flatten().any(|q| {
                        let answer = &args["answers"][str_of(&q["id"])];
                        let said = answer.as_str().is_some_and(|t| !t.is_empty()) || answer.as_array().is_some_and(|l| !l.is_empty());
                        let none = answer.as_array().is_some_and(Vec::is_empty) && q["multiSelect"] == true && q["required"] != true;
                        !said && !none && q["required"] != false
                    });
                    if unanswered {
                        return Err(T3Error::Other("Answer each question before sending.".into()));
                    }
                    let by_label = asked.as_array().into_iter().flatten().any(|q| {
                        let options = q["options"].as_array().cloned().unwrap_or_default();
                        let answer = &args["answers"][str_of(&q["id"])];
                        let given = answer.as_array().cloned().unwrap_or_else(|| vec![answer.clone()]);
                        given.iter().any(|g| {
                            options.iter().any(|o| o["value"].is_string() && o["label"] == *g) && !options.iter().any(|o| o["value"] == *g)
                        })
                    });
                    if by_label {
                        return Err(T3Error::Other("The agent's form takes the option's value, not its label.".into()));
                    }
                    json!({ "sequence": 1 })
                }
                _ => json!({ "sequence": 1 }),
            },
            // As T3: a wake that isn't ahead is refused, a snoozed thread lists as snoozed
            // until its wake (Snooze > Indefinitely, from T3 0.1.14, wakes in 9999; see the
            // top of `call`), and a wake by hand ends it.
            "t3_thread_organize" if args["action"] == "snooze" || args["action"] == "unsnooze" => {
                let snoozed = args["action"] == "snooze";
                let until = str_of(&args["snoozedUntil"]).to_string();
                if snoozed && iso_seconds(&until) * 1000 <= now {
                    return Err(T3Error::Other(format!("Thread {} snooze wake time {until} is not in the future.", str_of(&args["threadId"]))));
                }
                if let Some(t) = self.threads.lock().unwrap().iter_mut().find(|t| t["threadId"] == args["threadId"]) {
                    t["snoozed"] = json!(snoozed);
                    t["snoozedUntil"] = if snoozed { json!(until) } else { Value::Null };
                }
                json!({ "sequence": 1 })
            }
            _ => json!({}),
        })
    }

    fn upload(&self, relative_url: &str, content_type: &str, bytes: &[u8]) -> Result<(), T3Error> {
        if let Some(message) = self.failing.lock().unwrap().get("upload") {
            return Err(T3Error::Other(message.clone()));
        }
        self.uploads.lock().unwrap().push((relative_url.to_string(), content_type.to_string(), bytes.len()));
        Ok(())
    }
}

#[test]
fn fake_t3_only_returns_an_earlier_position_when_the_newest_page_skips_items() {
    let t3 = FakeT3::new();
    t3.activity.lock().unwrap().insert("t1".into(), vec![json!({ "position": 3 }), json!({ "position": 8 })]);
    let read = |limit: usize| t3.call("t3_thread_read", json!({ "threadId": "t1", "view": "activity", "limit": limit })).unwrap();

    assert!(read(2).get("earlierPosition").is_none());
    assert_eq!(read(1)["earlierPosition"], 8);
}

#[derive(Default)]
struct Written {
    slots: BTreeMap<u32, String>,
    raised: Vec<u32>,
    /// How many times every slot was blanked.
    cleared: u32,
    /// While set, every write fails with this error.
    failing: Option<String>,
    /// While set, raising a signal fails with this kind of error (slots still write).
    failing_signals: Option<std::io::ErrorKind>,
    /// The addon version "on disk".
    addon_version: Option<String>,
    /// What each image slot holds, and the slots blanked.
    images: BTreeMap<u32, Vec<u8>>,
    blanked: Vec<u32>,
}

struct FakeSlots(Arc<Mutex<Written>>);

impl SlotWriter for FakeSlots {
    fn write_slot(&mut self, n: u32, lua: &str) -> std::io::Result<()> {
        let mut written = self.0.lock().unwrap();
        if let Some(error) = &written.failing {
            return Err(std::io::Error::other(error.clone()));
        }
        written.slots.insert(n, lua.to_string());
        Ok(())
    }
    fn raise_signal(&mut self, n: u32) -> std::io::Result<()> {
        let mut written = self.0.lock().unwrap();
        if let Some(error) = &written.failing {
            return Err(std::io::Error::other(error.clone()));
        }
        if let Some(kind) = written.failing_signals {
            return Err(std::io::Error::new(kind, "The system cannot find the path specified. (os error 3)"));
        }
        written.raised.push(n);
        Ok(())
    }
    fn clear_signals(&mut self) {}
    fn clear_slots(&mut self) {
        let mut written = self.0.lock().unwrap();
        written.slots.clear();
        written.cleared += 1;
    }
    fn flip_probe(&mut self, _real: bool) -> Vec<String> {
        Vec::new()
    }
    fn write_image(&mut self, n: u32, tga: &[u8]) -> std::io::Result<()> {
        let mut written = self.0.lock().unwrap();
        if let Some(error) = &written.failing {
            return Err(std::io::Error::other(error.clone()));
        }
        written.images.insert(n, tga.to_vec());
        Ok(())
    }
    fn blank_image(&mut self, n: u32) {
        let mut written = self.0.lock().unwrap();
        written.images.remove(&n);
        written.blanked.push(n);
    }
    fn has_image(&self, n: u32) -> bool {
        self.0.lock().unwrap().images.contains_key(&n)
    }
    fn addon_version(&self) -> Option<String> {
        self.0.lock().unwrap().addon_version.clone()
    }
}

/// The key the rig's addon signs its frames with (Key.lua's, in the game).
const TEST_KEY: &[u8] = &[0x5a; 32];

struct Rig {
    bridge: Bridge,
    t3: Arc<FakeT3>,
    written: Arc<Mutex<Written>>,
    clock: Arc<Mutex<i64>>,
    opened: Arc<Mutex<Vec<String>>>,
    /// What `frame` signs with: TEST_KEY, as T3 WoW does; None, as another addon's strip
    /// (or an addon that loaded no key) is drawn.
    signer: Option<&'static [u8]>,
}

impl Rig {
    fn new(start_ms: i64) -> Rig {
        let t3 = FakeT3::new();
        let written = Arc::new(Mutex::new(Written::default()));
        let clock = Arc::new(Mutex::new(start_ms));
        *t3.clock.lock().unwrap() = Some(Arc::clone(&clock));
        let now = Arc::clone(&clock);
        let mut bridge = Bridge::new(t3.clone(), Box::new(FakeSlots(Arc::clone(&written))), None, Box::new(|_| {}), Box::new(move || *now.lock().unwrap()));
        // Links are recorded, never opened: a test must not bring the real T3 to the front.
        let opened = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&opened);
        bridge.opener = Box::new(move |link| sink.lock().unwrap().push(link.to_string()));
        bridge.on_capture(CaptureMessage::Wow(Some("123@1".into())));
        // The keys come through, whatever this Mac's Input Monitoring says.
        bridge.keys_hidden = Box::new(|| false);
        bridge.set_game_key(Some(TEST_KEY.to_vec()));
        // Nor touch this PC's clipboard: a test that copies records what it would copy.
        bridge.copy_text = Box::new(|_| Err("no clipboard in tests".into()));
        Rig { bridge, t3, written, clock, opened, signer: Some(TEST_KEY) }
    }

    fn advance(&self, ms: i64) {
        *self.clock.lock().unwrap() += ms;
    }

    fn now_s(&self) -> i64 {
        *self.clock.lock().unwrap() / 1000
    }

    fn frame(&mut self, value: Value) {
        let cells = match self.signer {
            Some(key) => crate::codec::encode_signed_frame(1, &value.to_string(), key),
            None => crate::codec::encode_frame(1, &value.to_string()),
        };
        let at = *self.clock.lock().unwrap();
        self.bridge.on_capture(CaptureMessage::Strip(cells, at));
    }

    /// The links the bridge would have opened, in order.
    fn opened(&self) -> Vec<String> {
        self.opened.lock().unwrap().clone()
    }

    fn raised(&self) -> Vec<u32> {
        self.written.lock().unwrap().raised.clone()
    }

    fn slot(&self, n: u32) -> String {
        self.written.lock().unwrap().slots.get(&n).cloned().unwrap_or_default()
    }

    /// (ns, nt) the update in slot `n` names.
    fn wait_in(&self, n: u32) -> (u32, i64) {
        let lua = self.slot(n);
        let field = |name: &str| -> i64 {
            let at = lua.find(&format!(",{name}=")).unwrap() + name.len() + 2;
            lua[at..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap()
        };
        (field("ns") as u32, field("nt"))
    }

    fn publishes(&self) -> usize {
        let written = self.written.lock().unwrap();
        let mut times: Vec<String> = written.slots.values().map(|lua| {
            let at = lua.find(",now=").unwrap() + 5;
            lua[at..].chars().take_while(|c| c.is_ascii_digit()).collect()
        }).collect();
        times.sort();
        times.dedup();
        times.len()
    }
}

#[test]
fn commands_from_a_frame_run_once_reach_the_linked_machine_and_are_acked() {
    let mut rig = Rig::new(1_000_000);
    let q = json!([{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "send", "e": "mac", "id": "t1", "m": "go" }]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 5, "l": 1, "q": q }));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 5, "l": 1, "q": q }));
    rig.bridge.tick();

    let sends = rig.t3.calls_to("t3_thread_send");
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0], json!({ "threadId": "t1", "message": "go", "mode": "auto", "clientRequestId": sends[0]["clientRequestId"], "environmentId": "mac" }));
    assert!(sends[0]["clientRequestId"].as_str().unwrap().starts_with("t3wow:c1:2:"));
    // The game watches file 3 (past anything raised before this UI session): raise it and its later neighbour.
    assert_eq!(rig.raised(), vec![3, 4]);
    let inbox = rig.slot(1);
    assert!(inbox.starts_with("T3WoW_Inbox = {v=1,k=\"c1\",u=\"ui1\",ack=2,"), "{inbox}");
    assert!(inbox.contains("{id=\"mac\",name=\"Mac\",ok=true}"));
    assert!(inbox.contains("{r=\"a\",x=\"done\",p=1}"), "{inbox}");
    assert!(inbox.contains(",slot=1,ns=5,"));

    // Nothing changed: no slot is spent.
    rig.advance(5000);
    rig.bridge.tick();
    assert_eq!(rig.raised(), vec![3, 4]);

    // The thread finishes: the next slot carries the change and an alert.
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(5000);
    rig.bridge.tick();
    assert_eq!(rig.raised(), vec![3, 4, 5, 6]);
    assert!(rig.slot(2).contains("e=\"mac\",id=\"t1\",t=\"Fix tests\",s=\"completed\"}"), "{}", rig.slot(2));
}

#[test]
fn without_signals_the_games_own_slot_count_drives_where_updates_go() {
    let mut rig = Rig::new(2_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 1, "l": 1, "p": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    assert!(rig.raised().is_empty());
    assert_eq!(rig.written.lock().unwrap().slots.keys().copied().collect::<Vec<_>>(), vec![1, 2, 3]);

    // The game polled ahead on its own (slots 1..6) and reports slot 7 in a sync frame.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 1, "l": 7, "p": 1, "q": [] }));
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(5000);
    rig.bridge.tick();
    assert!(rig.raised().is_empty());
    assert!(rig.slot(7).contains("s=\"completed\""));
    assert_eq!(rig.bridge.link.slot, 7);
}

#[test]
fn a_command_from_the_game_goes_ahead_of_a_long_lists_per_thread_reads() {
    // As after Show more in Settled: 200 agent-made threads whose merged pull requests T3's
    // list leaves out, each read again on its own (pull requests, launcher), a T3 call apiece.
    let mut rig = Rig::new(3_100_000);
    let settled: Vec<Value> = (0..200)
        .map(|i| json!({
            "threadId": format!("s{i}"), "projectId": "p1", "title": format!("Done {i}"), "status": "completed", "settled": true,
            "createdBy": "agent", "updatedAt": "2026-11-05T10:00:00Z",
            "pullRequests": [{ "number": 90 + i, "state": "merged", "url": format!("https://github.com/o/r/pull/{}", 90 + i) }],
        }))
        .collect();
    rig.t3.settled.lock().unwrap().extend(settled);
    rig.t3.delays.lock().unwrap().extend([("list_thread_pull_requests".to_string(), 200), ("t3_thread_read".to_string(), 200)]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [
        { "s": 1, "t": "ui", "o": true },
        { "s": 2, "t": "list", "g": "settled" }, { "s": 3, "t": "list", "g": "settled" }, { "s": 4, "t": "list", "g": "settled" },
    ] }));
    // Into the poll's per-thread reads.
    while rig.t3.calls_to("list_thread_pull_requests").len() < 20 {
        rig.bridge.tick();
    }
    assert!(rig.bridge.polling());
    // A message sent now goes to T3 on the next turn, in this poll, not after its reads.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 5, "t": "send", "id": "t1", "m": "now" }] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 1);
    assert_eq!(rig.bridge.link.acked.get("c1"), Some(&5));
    assert!(rig.bridge.polling(), "the poll ended first");
}

#[test]
fn a_row_names_the_threads_pull_request_and_how_many_more() {
    let mut rig = Rig::new(3_000_000);
    let thread = |id: &str, prs: Value| {
        json!({ "threadId": id, "projectId": "p1", "title": id, "status": "completed", "pullRequests": prs, "updatedAt": "2026-11-06T10:00:00Z" })
    };
    let github = |number: u64, state: &str| json!({ "number": number, "state": state, "url": format!("https://github.com/o/r/pull/{number}") });
    let gitlab = json!({ "number": 12, "state": "open", "url": "https://code.example.com/o/r/-/merge_requests/12" });
    rig.t3.threads.lock().unwrap().extend([
        thread("one", json!([github(31, "merged")])),
        thread("still-open", json!([github(41, "merged"), github(46, "open"), github(47, "open")])),
        thread("all-merged", json!([github(41, "merged"), github(46, "merged")])),
        thread("gitlab", json!([gitlab])),
        thread("none", json!([])),
    ]);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    let label = |id: &str| snapshot["threads"].as_array().unwrap().iter().find(|t| t["e"] == 1 && t["id"] == id).unwrap()["pr"].clone();
    assert_eq!(label("one"), "#31");
    assert_eq!(label("still-open"), "#46 +2");
    assert_eq!(label("all-merged"), "#46 +1");
    assert_eq!(label("gitlab"), "!12");
    assert_eq!(label("none"), Value::Null);
    let state = |id: &str| snapshot["threads"].as_array().unwrap().iter().find(|t| t["e"] == 1 && t["id"] == id).unwrap()["ps"].clone();
    assert_eq!(state("still-open"), "open", "the state of the one named");
    assert_eq!(state("all-merged"), "merged");
    assert_eq!(state("none"), Value::Null);
    let links = |id: &str| snapshot["threads"].as_array().unwrap().iter().find(|t| t["e"] == 1 && t["id"] == id).unwrap()["prs"].clone();
    assert_eq!(
        links("still-open"),
        json!([
            { "n": "#41", "s": "merged", "u": "https://github.com/o/r/pull/41" },
            { "n": "#46", "s": "open", "u": "https://github.com/o/r/pull/46" },
            { "n": "#47", "s": "open", "u": "https://github.com/o/r/pull/47" },
        ]),
        "every one, in T3's order"
    );
    assert_eq!(links("none"), Value::Null);
}

#[test]
fn the_open_thread_lists_its_pull_requests_and_the_game_can_open_only_those() {
    let mut rig = Rig::new(3_100_000);
    *rig.t3.links.lock().unwrap() = json!([]);
    let merged = "https://github.com/o/r/pull/41";
    let open = "https://code.example.com/o/r/-/merge_requests/46";
    rig.t3.threads.lock().unwrap()[0]["pullRequests"] = json!([
        { "number": 41, "state": "merged", "url": merged },
        { "number": 46, "state": "open", "url": open },
        { "number": 47, "state": "open", "url": "file:///C:/Windows/System32/calc.exe" },
    ]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(
        rig.bridge.snapshot()["view"]["prs"],
        json!([{ "n": "#41", "s": "merged", "u": merged }, { "n": "!46", "s": "open", "u": open }, { "n": "#47", "s": "open" }]),
        "every one, in T3's order, with a link only when it's a web page"
    );

    // A merge shows without the thread itself changing.
    rig.t3.threads.lock().unwrap()[0]["pullRequests"][1]["state"] = json!("merged");
    rig.advance(5000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["view"]["prs"][1]["s"], "merged");

    let open_command = |s: u32, url: &str| json!({ "s": s, "t": "pr", "id": "t1", "u": url });
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [
        open_command(3, open),
        open_command(4, "https://evil.example.com/"),
        open_command(5, "file:///C:/Windows/System32/calc.exe"),
    ] }));
    rig.advance(2_000);
    rig.bridge.tick();
    assert_eq!(rig.opened(), vec![open.to_string()], "only what T3 linked, and only a web page");
}

#[test]
fn merged_and_closed_pull_requests_show_though_t3_lists_only_open_ones() {
    let mut rig = Rig::new(3_100_000);
    *rig.t3.links.lock().unwrap() = json!([]);
    let github = |number: u64, state: &str| json!({ "number": number, "state": state, "url": format!("https://github.com/o/r/pull/{number}") });
    rig.t3.set("completed", "2026-11-06T10:00:00Z");
    rig.t3.threads.lock().unwrap()[0]["pullRequests"] = json!([github(41, "merged"), github(42, "closed")]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let links = json!([
        { "n": "#41", "s": "merged", "u": "https://github.com/o/r/pull/41" },
        { "n": "#42", "s": "closed", "u": "https://github.com/o/r/pull/42" },
    ]);
    let snapshot = rig.bridge.snapshot();
    let row = snapshot["threads"].as_array().unwrap().iter().find(|t| t["e"] == 1 && t["id"] == "t1").unwrap().clone();
    assert_eq!((row["pr"].clone(), row["ps"].clone()), (json!("#42 +1"), json!("closed")), "the row");
    assert_eq!(row["prs"], links, "the row's links");
    // The header, and the numbers a message names, color from the view's links.
    assert_eq!(snapshot["view"]["prs"], links, "the open thread");
    assert_eq!(rig.t3.calls_to("list_thread_pull_requests").len(), 1);

    // Nothing changed: not read again.
    rig.advance(5000);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("list_thread_pull_requests").len(), 1);
    assert_eq!(rig.bridge.snapshot()["view"]["prs"], links);

    // Another PR opens, and the run ends: the watch check's read fills the merged ones too.
    rig.t3.threads.lock().unwrap()[0]["pullRequests"].as_array_mut().unwrap().push(github(43, "open"));
    rig.t3.set("completed", "2026-11-06T10:01:00Z");
    rig.advance(5000);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("list_thread_pull_requests").len(), 2, "one read for the watch and the merged PRs");
    assert_eq!(rig.bridge.snapshot()["view"]["prs"].as_array().unwrap().len(), 3);

    // It merges without the thread changing: T3's counts move, so it's read again.
    rig.t3.threads.lock().unwrap()[0]["pullRequests"][2]["state"] = json!("merged");
    rig.advance(5000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["view"]["prs"][2], json!({ "n": "#43", "s": "merged", "u": "https://github.com/o/r/pull/43" }));
}

#[test]
fn the_list_keeps_group_identity_and_pins_across_machines() {
    let mut rig = Rig::new(3_000_000);
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        threads[0]["group"] = json!({ "id": "release_1", "name": "Ship | test" });
        threads[0]["pinnedAt"] = json!("2026-11-06T10:00:00Z");
    }
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    let rows = snapshot["threads"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row["g"], "release_1");
        assert_eq!(row["gn"], "Ship || test");
        assert_eq!(row["pin"], true);
    }

    {
        let mut threads = rig.t3.threads.lock().unwrap();
        threads[0]["group"] = Value::Null;
        threads[0]["pinnedAt"] = Value::Null;
    }
    rig.advance(15_000);
    rig.bridge.tick();
    for row in rig.bridge.snapshot()["threads"].as_array().unwrap() {
        assert!(row.get("g").is_none() && row.get("gn").is_none() && row.get("pin").is_none());
    }
}

#[test]
fn a_groups_icon_reaches_the_game_as_a_game_icon_and_its_color() {
    let mut rig = Rig::new(3_000_000);
    let icons = [
        json!({ "kind": "lucide", "name": "rocket", "color": "amber" }),
        // Any Lucide name an agent picks: the game has nothing like a cpu.
        json!({ "kind": "lucide", "name": "cpu", "color": "sky" }),
        json!({ "kind": "monogram", "text": "AI", "color": "rose" }),
        json!({ "kind": "emoji", "emoji": "🚀" }),
    ];
    for icon in &icons {
        rig.t3.threads.lock().unwrap()[0]["group"] = json!({ "id": "release_1", "name": "Ship", "icon": icon });
        rig.advance(15_000);
        rig.bridge.tick();
        let snapshot = rig.bridge.snapshot();
        let row = snapshot["threads"].as_array().unwrap().iter().find(|t| t["id"] == "t1").unwrap().clone();
        let shown = (row["gi"].as_u64(), row["gc"].as_str().map(str::to_string));
        let expected = match str_of(&icon["kind"]) {
            "lucide" if icon["name"] == "rocket" => (Some(132262), Some("ffb900".to_string())),
            "lucide" => (Some(133639), Some("00bcff".to_string())),
            "monogram" => (Some(133639), Some("ff637e".to_string())),
            _ => (Some(133639), None),
        };
        assert_eq!(shown, expected, "for {icon}");
        assert_eq!(row["gn"], "Ship");
    }

    // A group without an icon, as on T3 0.1.16, shows as before: its name alone.
    rig.t3.threads.lock().unwrap()[0]["group"] = json!({ "id": "release_1", "name": "Ship" });
    rig.advance(15_000);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    let row = snapshot["threads"].as_array().unwrap().iter().find(|t| t["id"] == "t1").unwrap().clone();
    assert_eq!(row["gn"], "Ship");
    assert!(row.get("gi").is_none() && row.get("gc").is_none());
}

#[test]
fn the_list_follows_t3s_sidebar() {
    let mut rig = Rig::new(3_000_000);
    rig.t3.threads.lock().unwrap().extend([
        json!({ "threadId": "child", "projectId": "p1", "title": "Review", "status": "completed", "parentThreadId": "t1", "updatedAt": "2026-11-06T10:00:00Z" }),
        json!({ "threadId": "launched", "projectId": "p1", "title": "Test it", "status": "completed", "createdBy": "agent", "sender": "t1", "updatedAt": "2026-11-06T10:00:00Z" }),
        // Tasks from a linked machine: their first message names no sender, and T3's sidebar
        // leaves them out. One given a role opens with it, however often it ran; one without
        // opens with the brief.
        json!({ "threadId": "delegated", "projectId": "p1", "title": "Review it", "status": "completed", "createdBy": "agent", "opening": "Act as the research sub-agent for this task.\n\nLook.", "runCount": 2, "updatedAt": "2026-11-06T10:00:00Z" }),
        json!({ "threadId": "brief", "projectId": "p1", "title": "Sync it", "status": "completed", "createdBy": "agent", "opening": "Run the sync on this Mac, then report.", "updatedAt": "2026-11-06T10:00:00Z" }),
        // Launched with a worktree: no sender either, but a branch, which a delegated task never
        // has, and T3 lists it.
        json!({ "threadId": "worktree", "projectId": "p1", "title": "Prepare a PR", "status": "completed", "createdBy": "agent", "opening": "Prepare a small PR.", "branch": "t3/abc", "updatedAt": "2026-11-06T10:00:00Z" }),
        // Run again: someone talked to it, which T3 runs a delegated task for only once.
        json!({ "threadId": "talked", "projectId": "p1", "title": "Research it", "status": "completed", "createdBy": "agent", "opening": "Research only: figure it out", "runCount": 3, "updatedAt": "2026-11-06T10:00:00Z" }),
        json!({ "threadId": "nap", "projectId": "p1", "title": "Later", "status": "completed", "snoozed": true, "updatedAt": "2026-11-06T10:00:00Z" }),
    ]);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    let ids: Vec<(String, bool, String, bool)> = snapshot["threads"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["e"] == 1)
        .map(|t| (t["id"].as_str().unwrap().to_string(), t["sn"] == true, str_of(&t["par"]).to_string(), t["ag"] == true))
        .collect();
    // Subagents stay out; a thread an agent launched comes under the thread that launched it,
    // and a delegated task says so, so the game gives it no row of its own while it's idle.
    let row = |id: &str, sn: bool, par: &str, ag: bool| (id.to_string(), sn, par.to_string(), ag);
    assert_eq!(
        ids,
        vec![row("t1", false, "", false), row("launched", false, "t1", true), row("delegated", false, "", true), row("brief", false, "", true), row("worktree", false, "", false), row("talked", false, "", false), row("nap", true, "", false)]
    );

    // The launcher is read once, not on every poll.
    let reads = rig.t3.calls_to("t3_thread_read").len();
    rig.advance(15_000);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_read").len(), reads);

    // A thread taken for a delegated task is read again once it changes: run again, it's listed.
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        let brief = threads.iter_mut().find(|t| t["threadId"] == "brief").unwrap();
        brief["runCount"] = json!(2);
        brief["updatedAt"] = json!("2026-11-06T11:00:00Z");
    }
    rig.advance(15_000);
    rig.bridge.tick();
    assert!(!marked_agent_made(&rig, "brief"), "a delegated-looking thread that ran again stays taken for one");
    for args in rig.t3.calls_to("t3_thread_list").into_iter().filter(|a| a["statuses"].is_null()) {
        assert_eq!(args["includeSubagents"], false);
    }
}

/// Whether the update to the game says an agent made this thread.
fn marked_agent_made(rig: &Rig, id: &str) -> bool {
    let snapshot = rig.bridge.snapshot();
    let thread = snapshot["threads"].as_array().unwrap().iter().find(|t| t["id"] == id).cloned();
    thread.unwrap_or_else(|| panic!("{id} isn't listed"))["ag"] == true
}

#[test]
fn a_thread_started_from_the_game_stays_yours_after_a_restart() {
    let dir = std::env::temp_dir().join(format!("t3wow-started-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let state = dir.join("state.json");
    // T3 records what its tools launch as an agent's, whoever asked.
    let listed = [
        json!({ "threadId": "new1", "projectId": "p1", "title": "Mine", "status": "completed", "createdBy": "agent", "opening": "Act as the research sub-agent for this task.", "updatedAt": "2026-11-06T10:00:00Z" }),
        json!({ "threadId": "delegated", "projectId": "p1", "title": "Review it", "status": "completed", "createdBy": "agent", "opening": "Act as the research sub-agent for this task.", "updatedAt": "2026-11-06T10:00:00Z" }),
    ];

    let mut rig = Rig::new(3_000_000);
    rig.bridge.state_file = Some(state.clone());
    rig.t3.threads.lock().unwrap().extend(listed.clone());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "new", "p": "p1", "m": "Mine" }] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_launch").len(), 1);
    assert!(!marked_agent_made(&rig, "new1"), "a thread started from the game counts as an agent's");
    assert!(marked_agent_made(&rig, "delegated"), "a delegated thread stopped counting as an agent's");

    // After a restart, from the state file.
    let saved: LinkState = serde_json::from_str(&std::fs::read_to_string(&state).unwrap()).unwrap();
    let mut restarted = Rig::new(3_000_000);
    restarted.bridge.link.started_threads = saved.started_threads;
    restarted.t3.threads.lock().unwrap().extend(listed);
    restarted.bridge.tick();
    assert!(!marked_agent_made(&restarted, "new1"), "forgotten after a restart");
    assert!(marked_agent_made(&restarted, "delegated"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_the_latest_started_threads_are_remembered() {
    let mut rig = Rig::new(3_000_000);
    rig.bridge.link.started_threads = (0..STARTED_KEPT).map(|n| format!("old{n}")).collect();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "new", "p": "p1", "m": "Mine" }] }));
    rig.bridge.tick();
    let started = &rig.bridge.link.started_threads;
    assert_eq!(started.len(), STARTED_KEPT);
    assert_eq!(started[0], "old1");
    assert_eq!(started[STARTED_KEPT - 1], "new1");
}

#[test]
fn signals_follow_the_clock_between_updates_and_carry_on_after_reload() {
    let mut rig = Rig::new(3_000_000);
    // Link.lua's arithmetic: the file the game watches at time t for a wait (ns, nt).
    let game_watches = |(ns, nt): (u32, i64), t: i64| ns + ((t - nt).max(0) / 25) as u32;

    // Fresh UI, still polling: nothing raised, the update names the wait.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "p": 1, "q": [{ "s": 1, "t": "hello", "o": false }] }));
    rig.bridge.tick();
    assert!(rig.raised().is_empty());
    let first = rig.wait_in(1);

    // The game took that wait and watches signals. 15 s later a thread finishes.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [] }));
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    assert!(rig.raised().contains(&game_watches(first, rig.now_s())));

    // Five quiet minutes: the game has moved on 12 files; the next update raises that one.
    let second = rig.wait_in(2);
    rig.written.lock().unwrap().raised.clear();
    rig.t3.set("running", "2026-11-06T10:06:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    assert!(rig.raised().is_empty(), "the window is closed: a running thread isn't worth a slot");
    rig.t3.set("completed", "2026-11-06T10:10:00Z");
    rig.advance(285_000);
    rig.bridge.tick();
    let watched = game_watches(second, rig.now_s());
    assert_eq!(watched, second.0 + 12);
    assert_eq!(rig.raised(), vec![watched - 1, watched, watched + 1]);

    // /reload: the new wait starts past every file raised in this game process.
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "p": 1, "q": [{ "s": 2, "t": "hello", "o": false }] }));
    rig.advance(5000);
    rig.bridge.tick();
    assert!(rig.wait_in(1).0 > watched + 1);
}

#[test]
fn with_the_window_open_routine_changes_wait_but_answers_go_out_at_once() {
    let mut rig = Rig::new(4_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    assert_eq!(rig.publishes(), 1);

    // A running agent touches the thread: routine, held back.
    rig.t3.set("running", "2026-11-06T10:00:01Z");
    rig.advance(4_000);
    rig.bridge.tick();
    assert_eq!(rig.publishes(), 1);

    // You send a message: its ack goes out right away.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "send", "id": "t1", "m": "hi" }] }));
    rig.advance(2_000);
    rig.bridge.tick();
    assert_eq!(rig.publishes(), 2);

    // A change you can see but that answers nothing, then the 10 s gap passes.
    rig.t3.set("queued", "2026-11-06T10:00:09Z");
    rig.advance(4_000);
    rig.bridge.tick();
    assert_eq!(rig.publishes(), 2);
    rig.advance(7_000);
    rig.bridge.tick();
    assert_eq!(rig.publishes(), 3);
}

#[test]
fn iso_dates_become_epoch_seconds() {
    assert_eq!(iso_seconds("1970-01-01T00:00:00Z"), 0);
    assert_eq!(iso_seconds("2026-11-07T00:22:41.923Z"), 1_794_010_961);
    assert_eq!(iso_seconds("2026-11-06T21:22:41-03:00"), 1_794_010_961);
    assert_eq!(iso_seconds("2026-11-06T21:22:41-0300"), 1_794_010_961);
    assert_eq!(iso_seconds("2026-11-07T05:52:41.5+05:30"), 1_794_010_961);
    assert_eq!(iso_seconds("2026-11-07T05:52:41+0530"), 1_794_010_961);
    assert_eq!(iso_seconds(""), 0);
    assert_eq!(iso_seconds("nonsense"), 0);
}

#[test]
fn a_pending_question_reaches_the_game_and_its_answer_goes_back_by_label() {
    let mut rig = Rig::new(5_000_000);
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        threads[0]["status"] = json!("waiting");
        threads[0]["pendingRequestCount"] = json!(1);
    }
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let inbox = rig.slot(1);
    assert!(inbox.contains("ask={k=\""), "{inbox}");
    assert!(inbox.contains("{h=\"Color\",q=\"Which color?\",m=false,o={{l=\"Red\",d=\"Warm\"},{l=\"Blue\",d=\"Cool\",p=\""), "{inbox}");
    assert!(!inbox.contains("a-very-long-id"), "the long request id stays in the companion");
    let token = {
        let at = inbox.find("ask={k=\"").unwrap() + 8;
        inbox[at..at + 8].to_string()
    };

    // The game answers by index: Blue, and both extras.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "answer", "id": "t1", "k": token, "a": [2, [1, 2]] }] }));
    rig.advance(2_000);
    rig.bridge.tick();
    let responds: Vec<Value> = rig.t3.calls_to("t3_pending_request").into_iter().filter(|a| a["action"] == "respond").collect();
    assert_eq!(responds.len(), 1);
    assert_eq!(responds[0]["requestId"], "runtime-request:a-very-long-id");
    assert_eq!(responds[0]["answers"], json!({ "Which color?": "Blue", "Which extras?": ["Sound", "Chat line"] }));

    // A stale token (the question changed) is refused, not sent.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 4, "t": "answer", "id": "t1", "k": "00000000", "a": [1, [1]] }] }));
    rig.advance(2_000);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_pending_request").into_iter().filter(|a| a["action"] == "respond").count(), 1);
}

/// A thread waiting on the fake's questions (`asked`), open in the game: the inbox and the
/// question's token.
fn asking(asked: Value) -> (Rig, String, String) {
    let mut rig = Rig::new(5_000_000);
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        threads[0]["status"] = json!("waiting");
        threads[0]["pendingRequestCount"] = json!(1);
    }
    *rig.t3.asked.lock().unwrap() = asked;
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let inbox = rig.slot(1);
    let at = inbox.find("ask={k=\"").expect("no question in the inbox") + 8;
    let token = inbox[at..at + 8].to_string();
    (rig, inbox, token)
}

fn responds(rig: &Rig) -> Vec<Value> {
    rig.t3.calls_to("t3_pending_request").into_iter().filter(|a| a["action"] == "respond").map(|a| a["answers"].clone()).collect()
}

#[test]
fn a_multi_select_with_nothing_checked_answers_none_unless_it_is_required() {
    let extras = json!({ "id": "Which extras?", "header": "Extras", "question": "Which extras?", "multiSelect": true,
                         "options": [{ "label": "Sound", "description": "" }, { "label": "Chat line", "description": "" }] });
    let color = json!({ "id": "Which color?", "header": "Color", "question": "Which color?", "multiSelect": false,
                        "options": [{ "label": "Red", "description": "" }, { "label": "Blue", "description": "" }] });

    // Nothing checked, nothing typed: an empty list, as T3 0.1.12 sends it.
    let (mut rig, inbox, token) = asking(json!([extras]));
    assert!(!inbox.contains("r=true"), "an optional question went as required: {inbox}");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "answer", "id": "t1", "k": token, "a": [false] }] }));
    rig.bridge.tick();
    assert_eq!(responds(&rig), vec![json!({ "Which extras?": [] })]);

    // Only a pick past its options: nothing to send, not an answer of none.
    let (mut rig, _, token) = asking(json!([extras]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "answer", "id": "t1", "k": token, "a": [9] }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 3)["ok"], false);
    assert!(responds(&rig).is_empty(), "an answer went with no pick");

    // Text typed with no pick still answers it in your own words.
    let (mut rig, _, token) = asking(json!([extras]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "answer", "id": "t1", "k": token, "a": ["none of them"] }] }));
    rig.bridge.tick();
    assert_eq!(responds(&rig), vec![json!({ "Which extras?": "none of them" })]);

    // A pick on another question: the multi-select left alone answers none with it.
    let (mut rig, _, token) = asking(json!([color, extras]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "answer", "id": "t1", "k": token, "a": [2, false] }] }));
    rig.bridge.tick();
    assert_eq!(responds(&rig), vec![json!({ "Which color?": "Blue", "Which extras?": [] })]);

    // A single-select left alone still needs a pick.
    let (mut rig, _, token) = asking(json!([color, extras]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "answer", "id": "t1", "k": token, "a": [false, false] }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 3)["ok"], false);
    assert!(responds(&rig).is_empty(), "an answer went with no pick");

    // A required multi-select: the game hears it is, and it still needs a pick.
    let mut required = extras.clone();
    required["required"] = json!(true);
    let (mut rig, inbox, token) = asking(json!([required]));
    assert!(inbox.contains(",r=true}}}"), "the game isn't told it's required: {inbox}");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "answer", "id": "t1", "k": token, "a": [false] }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 3)["ok"], false);
    assert!(responds(&rig).is_empty(), "a required question went unanswered");
}

#[test]
fn an_acp_choice_is_answered_by_its_option_value_as_in_t3() {
    // An ACP agent's form, as T3 0.1.13 asks it: a titled `oneOf` choice and titled array
    // items carry the title as the label and the `const` as the value.
    let plan = json!({ "id": "plan", "header": "Plan", "question": "Which plan?", "multiSelect": false,
                       "options": [{ "label": "Pro plan", "description": "", "value": "pro" }, { "label": "Free plan", "description": "", "value": "free" }] });
    let targets = json!({ "id": "targets", "header": "Targets", "question": "Which targets?", "multiSelect": true,
                          "options": [{ "label": "Web app", "description": "", "value": "web" }, { "label": "Command line", "description": "", "value": "cli" }] });
    let answer = |a: Value| {
        let (mut rig, inbox, token) = asking(json!([plan, targets]));
        assert!(inbox.contains("{l=\"Pro plan\",d=\"\"}"), "the game shows the label: {inbox}");
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "answer", "id": "t1", "k": token, "a": a }] }));
        rig.bridge.tick();
        assert_ne!(outcome(&rig, 3)["ok"], false, "{:?}", outcome(&rig, 3));
        responds(&rig).pop().unwrap()
    };

    // Picks go as the options' values, as T3's window sends them.
    assert_eq!(answer(json!([1, [2, 1]])), json!({ "plan": "pro", "targets": ["cli", "web"] }));
    assert_eq!(answer(json!([2, 1])), json!({ "plan": "free", "targets": ["web"] }));
    // A note on multi-select picks follows their values.
    assert_eq!(answer(json!([1, [1, "and docs"]])), json!({ "plan": "pro", "targets": ["web", "Note: and docs"] }));
    // Typed words go as typed.
    assert_eq!(answer(json!(["Enterprise", false])), json!({ "plan": "Enterprise", "targets": [] }));
}

#[test]
fn an_optional_single_choice_left_alone_is_skipped_as_in_t3() {
    // An ACP agent's choice its form leaves optional: T3 0.1.13 marks it `required: false`.
    let size = json!({ "id": "size", "header": "Size", "question": "Which size?", "multiSelect": false, "required": false,
                       "options": [{ "label": "Small", "description": "" }, { "label": "Large", "description": "" }] });
    let color = json!({ "id": "color", "header": "Color", "question": "Which color?", "multiSelect": false,
                        "options": [{ "label": "Red", "description": "" }, { "label": "Blue", "description": "" }] });
    let answer = |rig: &mut Rig, token: &str, a: Value| {
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "answer", "id": "t1", "k": token, "a": a }] }));
        rig.bridge.tick();
    };

    // Left alone: no entry for it, as T3's window sends a skipped question.
    let (mut rig, inbox, token) = asking(json!([size]));
    assert!(inbox.contains(",r=false}}}"), "the game isn't told it's optional: {inbox}");
    answer(&mut rig, &token, json!([false]));
    assert_eq!(responds(&rig), vec![json!({})]);

    // Picked: it goes as before.
    let (mut rig, _, token) = asking(json!([size]));
    answer(&mut rig, &token, json!([2]));
    assert_eq!(responds(&rig), vec![json!({ "size": "Large" })]);

    // Skipped beside a choice the provider needs: only that one's answer goes.
    let (mut rig, inbox, token) = asking(json!([size, color]));
    assert!(inbox.matches("r=false").count() == 1 && !inbox.contains("r=true"), "only the optional question says so: {inbox}");
    answer(&mut rig, &token, json!([false, 1]));
    assert_eq!(responds(&rig), vec![json!({ "color": "Red" })]);

    // The optional one picked and the needed one left alone: still a pick to make, as in
    // T3's window (an ACP agent's form is cancelled for a missing required field).
    let (mut rig, _, token) = asking(json!([size, color]));
    answer(&mut rig, &token, json!([2, false]));
    assert_eq!(outcome(&rig, 3)["ok"], false);
    assert!(responds(&rig).is_empty(), "an answer went with a needed choice unpicked");

    // Optional with no options to pick (a number or text field): an empty answer, as T3's
    // window sends it.
    let blank = json!({ "id": "count", "header": "Count", "question": "How many?", "required": false, "options": [] });
    let (mut rig, _, token) = asking(json!([blank, color]));
    answer(&mut rig, &token, json!([false, 1]));
    assert_eq!(responds(&rig), vec![json!({ "count": "", "color": "Red" })]);

    // The needed one left alone too: still a pick to make.
    let (mut rig, _, token) = asking(json!([size, color]));
    answer(&mut rig, &token, json!([false, false]));
    assert_eq!(outcome(&rig, 3)["ok"], false);
    assert!(responds(&rig).is_empty(), "an answer went with a needed choice unpicked");

    // Only a pick past its options: not the question left alone.
    let (mut rig, _, token) = asking(json!([size]));
    answer(&mut rig, &token, json!([9]));
    assert_eq!(outcome(&rig, 3)["ok"], false);
    assert!(responds(&rig).is_empty(), "an answer went with no pick");
}

#[test]
fn a_choice_that_takes_only_its_options_says_so_to_the_game_and_the_words_answer_the_field_that_takes_them() {
    // T3's mock ACP agent's form, as T3 0.1.13 asks it: an optional choice with no free-text
    // field (`allowCustomAnswer: false`), a required titled choice, and an optional number.
    let flavor = json!({ "id": "flavor", "header": "Flavor", "question": "Which flavor?", "required": false, "allowCustomAnswer": false,
                         "options": [{ "label": "vanilla", "description": "vanilla", "value": "vanilla" }, { "label": "chocolate", "description": "chocolate", "value": "chocolate" }] });
    let size = json!({ "id": "size", "header": "Size", "question": "Which size?", "allowCustomAnswer": false,
                       "options": [{ "label": "Small", "description": "Small", "value": "sz-s" }, { "label": "Medium", "description": "Medium", "value": "sz-m" }, { "label": "Large", "description": "Large", "value": "sz-l" }] });
    let count = json!({ "id": "count", "header": "Count", "question": "How many?", "required": false, "options": [] });
    let (mut rig, inbox, token) = asking(json!([flavor, size, count]));
    assert_eq!(inbox.matches("c=false").count(), 2, "the game isn't told which questions take only their options: {inbox}");

    // Flavor left alone, Medium picked, and the words for Count: they reach it.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "answer", "id": "t1", "k": token, "a": [false, 2, "5"] }] }));
    rig.bridge.tick();
    assert_ne!(outcome(&rig, 3)["ok"], false, "{:?}", outcome(&rig, 3));
    assert_eq!(responds(&rig), vec![json!({ "size": "sz-m", "count": "5" })]);
}

#[test]
fn an_options_preview_reaches_the_game_with_its_lines_as_in_t3() {
    let mut rig = Rig::new(5_000_000);
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        threads[0]["status"] = json!("waiting");
        threads[0]["pendingRequestCount"] = json!(1);
    }
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let options = rig.bridge.snapshot()["view"]["ask"]["qs"][0]["o"].clone();
    // The fence's lines go (the game draws it all as code); the lines and their indent stay,
    // and a pipe is doubled, as WoW shows one.
    assert_eq!(options[1]["p"], ".sky || .sea {
  color: blue;
}", "{options}");
    assert!(options[0]["p"].is_null(), "a preview where there is none: {options}");
}

#[test]
fn a_long_preview_is_cut_to_a_few_lines() {
    let long = (1..=40).map(|i| format!("line {i}")).collect::<Vec<_>>().join("
");
    let request = json!({ "questions": [{ "id": "q", "question": "Which?", "options": [
        { "label": "A", "description": "", "preview": long },
        { "label": "B", "description": "", "preview": "x".repeat(5_000) },
    ] }] });
    let (_, shown) = Bridge::pending_ask("local", "t1", "r1", &request).unwrap();
    let a = shown["qs"][0]["o"][0]["p"].as_str().unwrap();
    assert!(a.starts_with("line 1
line 2
") && a.ends_with('…') && a.lines().count() <= 13, "{a}");
    assert!(shown["qs"][0]["o"][1]["p"].as_str().unwrap().chars().count() <= 801);
}

#[test]
fn a_running_thread_with_a_question_needs_you_and_notifies() {
    let mut rig = Rig::new(6_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    assert!(rig.slot(1).contains("s=\"running\""), "{}", rig.slot(1));

    // T3 keeps saying "running" while the agent waits on a question.
    rig.t3.threads.lock().unwrap()[0]["pendingRequestCount"] = json!(1);
    rig.t3.set("running", "2026-11-06T10:01:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    let inbox = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(inbox.contains("id=\"t1\",t=\"Fix tests\",s=\"waiting\""), "{inbox}");
    assert!(inbox.contains("e=\"local\",id=\"t1\",t=\"Fix tests\",s=\"waiting\"}"), "an alert as soon as it shows: {inbox}");

    // Nothing changed: the next poll reuses the count instead of reading every thread again.
    let reads = rig.t3.calls_to("t3_thread_read").len();
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_read").len(), reads);

    // Answered in T3: the agent runs again.
    rig.t3.threads.lock().unwrap()[0]["pendingRequestCount"] = json!(0);
    rig.t3.set("running", "2026-11-06T10:02:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    let latest = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(latest.contains("id=\"t1\",t=\"Fix tests\",s=\"running\""), "{latest}");
}

#[test]
fn a_thread_watching_its_pull_request_shows_as_watching_and_notifies_when_the_watch_ends() {
    let mut rig = Rig::new(6_500_000);
    rig.t3.threads.lock().unwrap()[0]["pullRequests"] = json!([{ "number": 31, "state": "open" }]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    assert!(rig.slot(1).contains("s=\"running\""), "{}", rig.slot(1));
    // A running thread isn't asked: it shows as working anyway.
    assert!(rig.t3.calls_to("list_thread_pull_requests").is_empty());

    // The run ends with the agent watching the PR's checks: T3 says "completed".
    *rig.t3.watching.lock().unwrap() = true;
    rig.t3.set("completed", "2026-11-06T10:01:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    let inbox = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(inbox.contains("id=\"t1\",t=\"Fix tests\",s=\"watching\""), "{inbox}");
    assert!(!inbox.contains("t=\"Fix tests\",s=\"watching\"}"), "notified while it still watches: {inbox}");
    assert!(!inbox.contains("t=\"Fix tests\",s=\"completed\"}"), "notified while it still watches: {inbox}");

    // Nothing changed: the next poll trusts the last answer.
    let asked = rig.t3.calls_to("list_thread_pull_requests").len();
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("list_thread_pull_requests").len(), asked);

    // The watch ends without the thread changing: asked again once the answer is old, it
    // finished.
    *rig.t3.watching.lock().unwrap() = false;
    rig.advance(WATCH_RECHECK_MS);
    rig.bridge.tick();
    let latest = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(latest.contains("id=\"t1\",t=\"Fix tests\",s=\"completed\""), "{latest}");
    assert!(latest.contains("e=\"local\",id=\"t1\",t=\"Fix tests\",s=\"completed\"}"), "an alert: {latest}");

    // Merged: nothing left to watch, so it isn't asked again once its merged PR is read
    // (on each machine), which T3's list leaves out.
    rig.t3.threads.lock().unwrap()[0]["pullRequests"] = json!([{ "number": 31, "state": "merged" }]);
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(WATCH_RECHECK_MS);
    rig.bridge.tick();
    let asked = rig.t3.calls_to("list_thread_pull_requests").len();
    rig.advance(WATCH_RECHECK_MS);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("list_thread_pull_requests").len(), asked);
}

#[test]
fn a_thread_waiting_on_a_subagent_shows_as_watching_and_notifies_when_it_ends() {
    let mut rig = Rig::new(6_500_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    assert!(rig.slot(1).contains("s=\"running\""), "{}", rig.slot(1));

    // The agent delegated a review and its run ended: T3 says "completed".
    rig.t3.threads.lock().unwrap().push(json!({ "threadId": "kid", "projectId": "p1", "title": "Review", "status": "running", "parentThreadId": "t1", "relationshipToParent": "subagent", "updatedAt": "2026-11-06T10:01:00Z" }));
    rig.t3.set("completed", "2026-11-06T10:01:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    let inbox = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(inbox.contains("id=\"t1\",t=\"Fix tests\",s=\"watching\""), "{inbox}");
    assert!(!inbox.contains("t=\"Fix tests\",s=\"completed\"}"), "notified while it still waits: {inbox}");

    // The subagent ended and nothing woke the thread: it finished.
    rig.t3.threads.lock().unwrap()[1]["status"] = json!("completed");
    rig.advance(15_000);
    rig.bridge.tick();
    let latest = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(latest.contains("id=\"t1\",t=\"Fix tests\",s=\"completed\""), "{latest}");
    assert!(latest.contains("e=\"local\",id=\"t1\",t=\"Fix tests\",s=\"completed\"}"), "an alert: {latest}");
}

#[test]
fn a_failed_thread_shows_as_failed_while_it_watches_a_pull_request_or_waits_on_a_subagent() {
    let mut rig = Rig::new(6_500_000);
    rig.t3.threads.lock().unwrap()[0]["pullRequests"] = json!([{ "number": 31, "state": "open" }]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();

    // Since T3 Code 0.1.11 a failed run returns its thread to you whatever background work
    // still holds it: its sidebar row says Failed, not Waiting.
    *rig.t3.watching.lock().unwrap() = true;
    rig.t3.threads.lock().unwrap().push(json!({ "threadId": "kid", "projectId": "p1", "title": "Review", "status": "running", "parentThreadId": "t1", "relationshipToParent": "subagent", "updatedAt": "2026-11-06T10:01:00Z" }));
    rig.t3.set("failed", "2026-11-06T10:01:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["threads"][0]["s"], "failed", "the row: {snapshot}");
    let inbox = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(inbox.contains("e=\"local\",id=\"t1\",t=\"Fix tests\",s=\"failed\"}"), "an alert: {inbox}");
}

#[test]
fn a_running_fork_doesnt_make_the_thread_it_came_from_wait() {
    let list = json!({ "threads": [
        { "threadId": "fork", "status": "running", "parentThreadId": "t1", "relationshipToParent": "fork" },
        { "threadId": "kid", "status": "running", "parentThreadId": "t2", "relationshipToParent": "subagent" },
    ] });
    assert_eq!(waiting_parents(&list), HashSet::from(["t2".to_string()]));
}

#[test]
fn only_a_background_wait_that_needs_the_user_says_needs_you_and_notifies() {
    let mut rig = Rig::new(6_500_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();

    let t3 = rig.t3.clone();
    let mut check = |minute, status: &str, alerts: (usize, usize)| {
        rig.t3.set("waiting", &format!("2026-11-06T10:{minute:02}:00Z"));
        rig.advance(15_000);
        rig.bridge.tick();
        let snapshot = rig.bridge.snapshot();
        assert_eq!(snapshot["threads"][0]["s"], status);
        assert_eq!(snapshot["view"]["s"], status);
        assert!(snapshot["view"]["approval"].is_null() && snapshot["view"]["card"].is_null());
        let count = |s: &str| rig.bridge.events.iter().filter(|e| e["e"] == "local" && e["s"] == s).count();
        assert_eq!((count("action"), count("waiting")), alerts);
    };
    t3.background_wait("build", false);
    check(1, "running", (0, 0));
    t3.background_wait("login", true);
    check(2, "action", (1, 0));
    check(3, "action", (1, 0));
    // As in T3 0.1.17, an open question still says Input while the wait runs, and alerts.
    // The sign-in, back once it's answered, doesn't alert again.
    t3.threads.lock().unwrap()[0]["pendingRequestCount"] = json!(1);
    check(4, "waiting", (1, 1));
    t3.threads.lock().unwrap()[0]["pendingRequestCount"] = json!(0);
    check(5, "action", (1, 1));
    // A new wait behind the same question alerts once the question is answered.
    t3.background_wait("deploy", true);
    t3.threads.lock().unwrap()[0]["pendingRequestCount"] = json!(1);
    check(6, "waiting", (1, 1));
    t3.threads.lock().unwrap()[0]["pendingRequestCount"] = json!(0);
    check(7, "action", (2, 1));
    // The sign-in and the deploy ended. Their marks are still in activity, but only the build remains.
    t3.threads.lock().unwrap()[0]["pendingBackgroundTasks"].as_array_mut().unwrap().truncate(1);
    check(8, "running", (2, 1));
    // The agent can also clear a mark while it keeps waiting on the same task.
    t3.background_wait("build", true);
    check(9, "action", (3, 1));
    t3.background_wait("build", false);
    check(10, "running", (3, 1));
}

#[test]
fn a_run_t3_lists_as_waiting_while_it_ends_stays_working_and_only_notifies_finished() {
    let mut rig = Rig::new(6_500_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();

    // T3 lists every run whose turn just ended as "waiting" before "completed", with
    // nothing pending: neither the list nor the open thread may say it needs you.
    rig.t3.set("waiting", "2026-11-06T10:01:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.last_status["local:t1"], "running");
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["threads"][0]["s"], "running", "the row: {snapshot}");
    assert_eq!(snapshot["view"]["s"], "running", "the open thread: {snapshot}");
    assert!(snapshot["view"]["approval"].is_null(), "not an approval either: {snapshot}");

    rig.t3.set("completed", "2026-11-06T10:01:01Z");
    rig.advance(15_000);
    rig.bridge.tick();
    let slots: Vec<String> = rig.written.lock().unwrap().slots.values().cloned().collect();
    assert!(slots.iter().all(|s| !s.contains("t=\"Fix tests\",s=\"waiting\"")), "never Needs you: {slots:?}");
    let latest = slots.last().unwrap();
    assert!(latest.contains("e=\"local\",id=\"t1\",t=\"Fix tests\",s=\"completed\"}"), "a Finished alert: {latest}");
}

#[test]
fn a_new_thread_that_already_asks_notifies_but_old_ones_dont_at_start() {
    let mut rig = Rig::new(7_000_000);
    rig.t3.set("waiting", "2026-11-06T10:00:00Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    assert!(rig.slot(1).contains("events={}"), "already waiting at start: {}", rig.slot(1));

    // A thread started since then, whose agent asked before the next list.
    rig.t3.threads.lock().unwrap().push(json!({
        "threadId": "t2", "projectId": "p1", "title": "Quick question", "status": "running",
        "settled": false, "updatedAt": "2026-11-06T10:03:00Z", "itemCount": 2, "pendingRequestCount": 1
    }));
    rig.advance(15_000);
    rig.bridge.tick();
    let latest = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(latest.contains("e=\"local\",id=\"t2\",t=\"Quick question\",s=\"waiting\"}"), "{latest}");
    assert!(!latest.contains("id=\"t1\",t=\"Fix tests\",s=\"waiting\"}"), "{latest}");
}

#[test]
fn a_second_question_in_the_same_run_notifies_once_until_the_thread_works_again() {
    let mut rig = Rig::new(7_500_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    // Each step: what's pending (questions, oldest first, as T3 lists them), then how many
    // alerts the thread has raised so far.
    let mut step = |minute: u32, ids: Vec<&'static str>| -> usize {
        rig.t3.threads.lock().unwrap()[0]["pendingRequestCount"] = json!(ids.len());
        *rig.t3.request_ids.lock().unwrap() = ids;
        rig.t3.set("running", &format!("2026-11-06T10:{minute:02}:00Z"));
        rig.advance(15_000);
        rig.bridge.tick();
        rig.bridge.events.iter().filter(|e| e["e"] == "local" && e["id"] == "t1" && e["s"] == "waiting").count()
    };
    assert_eq!(step(1, vec!["request-a"]), 1, "the first question");
    // A second question replaces the first before the thread works again: still "waiting",
    // but a new request, so it notifies (T3 PR #32719).
    assert_eq!(step(2, vec!["request-a", "request-b"]), 2, "the second question");
    // The newer one answered: the older one is back, and it was already announced.
    assert_eq!(step(3, vec!["request-a"]), 2, "the first question again");
    // Back to working forgets what was shown: each question notifies again.
    assert_eq!(step(4, vec![]), 2, "working");
    assert_eq!(step(5, vec!["request-a"]), 3, "waiting again");
    assert_eq!(step(6, vec!["request-a", "request-b"]), 4, "the second question, after working");
}

#[test]
fn an_approval_shows_as_approve_in_t3_and_the_game_can_open_t3_on_it() {
    let mut rig = Rig::new(8_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();

    // T3 says "running" with one pending request that its pending list doesn't show.
    *rig.t3.questions.lock().unwrap() = false;
    rig.t3.threads.lock().unwrap()[0]["threadId"] = json!("mcp:t1");
    rig.t3.threads.lock().unwrap()[0]["pendingRequestCount"] = json!(1);
    rig.t3.set("running", "2026-11-06T10:01:00Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "open", "id": "mcp:t1" }] }));
    rig.advance(15_000);
    rig.bridge.tick();
    let inbox = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(inbox.contains("e=\"local\",id=\"mcp:t1\",t=\"Fix tests\",s=\"approval\"}"), "an alert: {inbox}");
    assert!(inbox.contains("approval=true"), "{inbox}");
    assert!(!inbox.contains("ask="), "{inbox}");

    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 3, "t": "t3", "e": "local", "id": "mcp:t1" }] }));
    rig.advance(2_000);
    rig.bridge.tick();
    assert_eq!(rig.opened(), vec!["t3code://threads/local/mcp%3At1".to_string()]);
}

/// A working thread's latest activity while its agent waits on a secret card, in the shapes
/// T3 0.1.8 returns (see the probe in the commit log): T3's list says "running" and its
/// pending count is 0; only the card's item says it waits.
fn secret_card_activity(card_status: &str) -> Vec<Value> {
    vec![
        json!({ "position": 0, "visibility": "local", "type": "user_message", "status": "completed", "title": null, "text": "Deploy it", "updatedAt": "2026-11-06T10:00:00Z" }),
        json!({ "position": 1, "visibility": "local", "type": "command_execution", "status": "completed", "title": "Workspace ready", "text": "$ Preparing workspace", "updatedAt": "2026-11-06T10:00:01Z" }),
        json!({ "position": 2, "visibility": "local", "type": "reasoning", "status": "completed", "title": null, "text": "Needs a token", "updatedAt": "2026-11-06T10:00:02Z" }),
        json!({ "position": 3, "visibility": "local", "type": "dynamic_tool", "status": "running", "title": null,
                "text": "{
  \"toolName\": \"mcp__t3-code__request_secret\",
  \"input\": { \"label\": \"GitHub token\" } }", "updatedAt": "2026-11-06T10:01:00Z" }),
        json!({ "position": 4, "visibility": "local", "itemId": "turn-item:secret-request:mcp%3At1:13357e6f", "type": "secret_request", "status": card_status,
                "title": "GitHub token", "text": format!("Asked the user for GitHub token: {}.", if card_status == "waiting" { "pending" } else { "saved" }), "updatedAt": "2026-11-06T10:01:00Z" }),
    ]
}

#[test]
fn a_secret_request_shows_as_answer_in_t3_and_the_game_can_open_t3_on_it() {
    let mut rig = Rig::new(8_500_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();

    // The agent asks for a secret: T3 says "running" with nothing pending and nothing in its
    // pending list; only the card's item, last in the activity, says it waits.
    *rig.t3.questions.lock().unwrap() = false;
    rig.t3.threads.lock().unwrap()[0]["threadId"] = json!("mcp:t1");
    rig.t3.threads.lock().unwrap()[0]["itemCount"] = json!(5);
    rig.t3.threads.lock().unwrap()[0]["pendingRequestCount"] = json!(0);
    rig.t3.activity.lock().unwrap().insert("mcp:t1".into(), secret_card_activity("waiting"));
    rig.t3.set("running", "2026-11-06T10:01:00Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "open", "id": "mcp:t1" }] }));
    rig.advance(15_000);
    rig.bridge.tick();
    let inbox = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(inbox.contains("e=\"local\",id=\"mcp:t1\",t=\"Fix tests\",s=\"card\"}"), "an alert: {inbox}");
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["threads"][0]["s"], "card", "Needs you, not Working");
    assert_eq!(snapshot["view"]["s"], "card");
    assert_eq!(snapshot["view"]["card"], json!({ "k": "secret", "l": "GitHub token" }));
    assert!(snapshot["view"]["ask"].is_null() && snapshot["view"]["approval"].is_null(), "{}", snapshot["view"]);

    // The check is the read it always made, now with the latest few items' titles: no
    // other request, and nothing that could answer the card.
    let read = rig.t3.calls_to("t3_thread_read").into_iter().rfind(|a| a["view"] == "activity" && a["limit"] == 4).expect("the pending read");
    assert_eq!((read["afterPosition"].clone(), read["maxCharsPerItem"].clone()), (json!(0), json!(1)));
    assert!(rig.t3.calls_to("t3_pending_request").iter().all(|a| a["action"] == "list"), "the game answered something");

    // While the card waits the thread holds still: no read for it until its count is old.
    let reads = || rig.t3.calls_to("t3_thread_read").iter().filter(|a| a["view"] == "activity" && a["limit"] == 4).count();
    let before = reads();
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(reads(), before, "read again with nothing changed");
    assert_eq!(rig.bridge.snapshot()["threads"][0]["s"], "card");

    // Open in T3, as for an approval.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 3, "t": "t3", "e": "local", "id": "mcp:t1" }] }));
    rig.advance(2_000);
    rig.bridge.tick();
    assert_eq!(rig.opened(), vec!["t3code://threads/local/mcp%3At1".to_string()]);

    // Answered in T3: the card ends, the thread changes, and it is back to Working.
    rig.t3.activity.lock().unwrap().insert("mcp:t1".into(), secret_card_activity("completed"));
    rig.t3.set("running", "2026-11-06T10:02:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["threads"][0]["s"], "running");
    assert_eq!(snapshot["view"]["s"], "running");
    assert!(snapshot["view"]["card"].is_null(), "{}", snapshot["view"]);
}

#[test]
fn only_a_card_still_waiting_here_needs_you() {
    let item = |kind: &str, status: &str, visibility: &str| json!({ "type": kind, "status": status, "visibility": visibility, "title": "Mac mini" });
    assert_eq!(waiting_card(&item("link_request", "waiting", "local")), Some(Card { kind: "link", label: "Mac mini".into() }));
    assert_eq!(waiting_card(&item("secret_request", "waiting", "local")).map(|c| c.kind), Some("secret"));
    // Answered, declined or timed out.
    for status in ["completed", "cancelled", "failed"] {
        assert_eq!(waiting_card(&item("secret_request", status, "local")), None, "{status}");
    }
    // Inherited from the thread it was forked from: only answerable there.
    assert_eq!(waiting_card(&item("secret_request", "waiting", "inherited")), None);
    assert_eq!(waiting_card(&item("dynamic_tool", "running", "local")), None);
    // The latest items: from the end of a long thread, from the start of a short one.
    assert_eq!(pending_read_args(&json!({ "itemCount": 50 }))["afterPosition"], json!(45));
    assert!(pending_read_args(&json!({ "itemCount": 4 }))["afterPosition"].is_null());
}

#[test]
fn typed_text_answers_a_question_in_your_own_words() {
    let ask = PendingAsk {
        env: String::new(),
        thread: "t1".into(),
        token: "x".into(),
        request_id: "r".into(),
        questions: vec![PendingQuestion { key: "Name?".into(), labels: vec!["A".into()], values: vec!["A".into()], multi: false, required: None }],
    };
    assert_eq!(Bridge::answers_for(&ask, &json!(["  my own words "])), json!({ "Name?": "my own words" }).as_object().unwrap().clone());
    assert!(Bridge::answers_for(&ask, &json!([9])).is_empty(), "an index past the options is ignored");
}

#[test]
fn typed_text_with_a_pick_goes_in_the_answer_as_a_note() {
    let question = |key: &str, labels: &[&str], multi: bool| PendingQuestion { key: key.into(), labels: labels.iter().map(|l| l.to_string()).collect(), values: labels.iter().map(|l| l.to_string()).collect(), multi, required: None };
    // Words, not a pick: the note follows the option as it reads, not its value.
    let mut look = question("Look?", &["Looks right", "Ship it?"], false);
    look.values = vec!["right".into(), "ship".into()];
    let ask = PendingAsk {
        env: String::new(),
        thread: "t1".into(),
        token: "x".into(),
        request_id: "r".into(),
        questions: vec![look, question("Sizes", &["S", "M"], true)],
    };
    let answers = Bridge::answers_for(&ask, &json!([[1, " too big "], [1, 2, "and soon"]]));
    assert_eq!(answers["Look?"], json!("Looks right. Note: too big"));
    assert_eq!(answers["Sizes"], json!(["S", "M", "Note: and soon"]));
    // A label that ends a sentence gets no second stop; blank text is no note.
    let answers = Bridge::answers_for(&ask, &json!([[2, "today"], [2, "  "]]));
    assert_eq!(answers["Look?"], json!("Ship it? Note: today"));
    assert_eq!(answers["Sizes"], json!(["M"]));
    // Only text left (a pick past the options): it answers on its own.
    assert_eq!(Bridge::answers_for(&ask, &json!([[9, "mine"]]))["Look?"], json!("mine"));
    // A multi-select answers none only when the game left it alone, not for a pick past its options.
    assert_eq!(Bridge::answers_for(&ask, &json!([1, false]))["Sizes"], json!([]));
    assert!(Bridge::answers_for(&ask, &json!([1, 9])).get("Sizes").is_none());
}

#[test]
fn pointed_at_another_server_the_old_servers_threads_and_open_thread_go() {
    let mut rig = Rig::new(9_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "e": "mac", "id": "t1" }] }));
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["threads"].as_array().unwrap().len(), 2, "t1 on this server and on the Mac");
    assert!(snapshot["view"].is_object());

    // The same server again (T3 restarted on another port): the open thread stays.
    rig.bridge.set_client(rig.t3.clone());
    rig.advance(5000);
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["view"].is_object());

    // Another server, with one thread of its own and no linked machines.
    let other = FakeT3::new();
    *other.env_id.lock().unwrap() = "other".into();
    other.threads.lock().unwrap()[0]["threadId"] = json!("b1");
    rig.bridge.set_client(other.clone());
    rig.advance(5000);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    let ids: Vec<&str> = snapshot["threads"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).collect();
    assert_eq!(ids, vec!["b1"]);
    // Its threads go under its own name, not this PC's.
    assert_eq!(snapshot["envs"], json!([{ "id": "other", "name": "Server B", "ok": true }]));
    assert!(snapshot["view"].is_null(), "{}", snapshot["view"]);
    assert!(other.calls_to("t3_thread_read").iter().all(|args| args["threadId"] != "t1"));
    assert!(rig.bridge.status().t3_ok);
}

fn sends_from(first: u64, last: u64) -> Vec<Value> {
    (first..=last).map(|s| json!({ "s": s, "t": "send", "id": "t1", "m": format!("message {s}") })).collect()
}

#[test]
fn a_frame_from_an_earlier_ui_session_runs_nothing_again() {
    let mut rig = Rig::new(10_000_000);
    let old = json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": sends_from(1, 3) });
    rig.frame(old.clone());
    rig.bridge.tick();
    // A /reload: the next session goes on from 4.
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 4, "q": sends_from(4, 4) }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 4);

    // The earlier session's frame again (read late, or played back): what it sent ran already.
    rig.frame(old.clone());
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 4);
    // Back to the current session: it goes on from where it got too.
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 5, "q": sends_from(4, 5) }));
    rig.bridge.tick();
    let sent = rig.t3.calls_to("t3_thread_send");
    assert_eq!(sent.len(), 5);
    assert_eq!(sent[4]["message"], "message 5");

    // Nor after the companion restarts: the sessions left are saved with the rest.
    let saved = serde_json::to_string(&rig.bridge.link).unwrap();
    let mut restarted = Rig::new(10_010_000);
    restarted.bridge.link = serde_json::from_str(&saved).unwrap();
    restarted.frame(old);
    restarted.bridge.tick();
    assert!(restarted.t3.calls_to("t3_thread_send").is_empty());
}

#[test]
fn a_session_followed_again_after_another_process_or_an_unsigned_strip_keeps_its_count() {
    let mut rig = Rig::new(10_000_000);
    let frame = json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": sends_from(1, 2) });
    rig.frame(frame.clone());
    rig.bridge.tick();
    // The capture saw another process, then another addon's strip named sessions of its
    // own, more than are remembered, numbered from 0, before the game loaded the ack.
    rig.bridge.on_capture(CaptureMessage::Wow(Some("456@1".into())));
    rig.signer = None;
    for n in 0..20 {
        rig.frame(json!({ "k": "c1", "u": format!("x{n}"), "n": 0, "l": 1, "q": [{ "s": 0, "t": "ui", "o": true }] }));
        rig.bridge.tick();
    }
    rig.signer = Some(TEST_KEY);
    rig.frame(frame);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 2, "nothing runs twice");
    assert_eq!(rig.bridge.link.acked["c1"], 2);
}

#[test]
fn a_command_that_runs_after_its_session_was_left_still_counts_for_it() {
    let mut rig = Rig::new(10_000_000);
    let frame = json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": sends_from(1, 2) });
    rig.frame(frame.clone());
    // Another process shows up before the commands run.
    rig.bridge.on_capture(CaptureMessage::Wow(Some("456@1".into())));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 2);
    rig.frame(frame);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 2, "nothing runs twice");
    assert_eq!(rig.bridge.link.acked["c1"], 2, "and the game hears they ran");
}

#[test]
fn after_a_game_crash_rolls_command_numbers_back_new_commands_still_run() {
    let mut rig = Rig::new(10_000_000);
    let sends = |n: u64| (1..=n).map(|s| json!({ "s": s, "t": "send", "id": "t1", "m": format!("message {s}") })).collect::<Vec<_>>();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": sends(5) }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 5);
    assert_eq!(rig.bridge.link.acked["c1"], 5);

    // WoW crashed before saving: the next session numbers its commands from 1 again.
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "q": [{ "s": 1, "t": "hello", "o": false }, { "s": 2, "t": "send", "id": "t1", "m": "after the crash" }] }));
    rig.advance(5000);
    rig.bridge.tick();
    let sent = rig.t3.calls_to("t3_thread_send");
    assert_eq!(sent.len(), 6);
    assert_eq!(sent[5]["message"], "after the crash");
    // Same number as an earlier message, but another request id: T3 doesn't drop it as a repeat.
    assert_ne!(sent[5]["clientRequestId"], sent[1]["clientRequestId"]);
    assert_eq!(rig.bridge.link.acked["c1"], 2);
    let inbox = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(inbox.contains("u=\"ui2\",ack=2,"), "{inbox}");
}

#[test]
fn a_command_counts_as_done_only_once_it_ran() {
    let mut rig = Rig::new(11_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "send", "id": "t1", "m": "hi" }] }));
    // Seen, not yet run: the saved ack hasn't moved, and the same frame again doesn't queue it twice.
    assert_eq!(rig.bridge.link.acked.get("c1").copied().unwrap_or(0), 0);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "send", "id": "t1", "m": "hi" }] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 1);
    assert_eq!(rig.bridge.link.acked["c1"], 1);
}

#[test]
fn near_the_last_slot_the_budget_shows_and_past_it_nothing_is_written() {
    let mut rig = Rig::new(12_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 199, "p": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    assert_eq!(rig.written.lock().unwrap().slots.keys().copied().collect::<Vec<_>>(), vec![199, 200], "never past slot 200");
    assert_eq!(rig.bridge.status().slot, 199);

    // The game loaded both and reports it is out.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 201, "p": 1, "q": [] }));
    rig.written.lock().unwrap().slots.clear();
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    assert!(rig.written.lock().unwrap().slots.is_empty());
    assert_eq!(rig.bridge.status().slot, 201);
}

#[test]
fn when_the_signal_files_run_out_updates_still_go_out_on_the_timer() {
    let mut rig = Rig::new(13_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    // A long day in one game process: the game now watches file 3998.
    rig.bridge.link.signal = 3998;
    rig.bridge.link.signal_time = rig.now_s();
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    // The last files there are carry an update that tells the game to use the timer.
    assert_eq!(rig.raised().last(), Some(&3999));
    let inbox = rig.slot(2);
    assert!(inbox.contains("sigoff=\""), "{inbox}");
    assert!(rig.bridge.status().signals_out);
    assert!(!rig.bridge.status().signals);

    // The next change is written without raising anything, where the game's count says.
    let raised = rig.raised().len();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "p": 1, "q": [{ "s": 2, "t": "ui", "o": true }] }));
    rig.advance(15_000);
    rig.bridge.tick();
    assert_eq!(rig.raised().len(), raised);
    assert!(rig.slot(3).contains("ack=2"), "{}", rig.slot(3));

    // A new WoW process starts with fresh signal files.
    rig.bridge.on_capture(CaptureMessage::Wow(Some("456@1".into())));
    assert!(!rig.bridge.status().signals_out);
}

#[test]
fn the_game_watching_past_the_last_signal_file_gets_its_updates_by_timer() {
    let mut rig = Rig::new(14_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    rig.bridge.link.signal = 4000;
    rig.bridge.link.signal_time = rig.now_s() - 100;
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    assert!(rig.raised().iter().all(|n| *n <= SIGNAL_COUNT), "{:?}", rig.raised());
    assert!(rig.slot(2).contains("sigoff=\"") && rig.slot(2).contains("s=\"completed\""), "{}", rig.slot(2));
}

#[test]
fn when_the_signal_files_are_gone_the_game_is_told_to_use_the_timer() {
    let mut rig = Rig::new(15_500_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    let raised = rig.raised().len();
    assert!(raised > 0, "signals work at first");

    // Something replaced the addon folder: sig\ is gone, the slots are still there.
    rig.written.lock().unwrap().failing_signals = Some(std::io::ErrorKind::NotFound);
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    // The update still goes out, and it tells the game to load slots on a timer.
    let inbox = rig.slot(2);
    assert!(inbox.contains("sigoff=\"the addon folder lost its signal files"), "{inbox}");
    assert!(inbox.contains("s=\"completed\"}"), "{inbox}");
    let status = rig.bridge.status();
    assert!(status.signals_out && status.signals_lost && !status.signals);
    assert!(status.write_problem.is_none(), "the update files were written");
    assert_eq!(rig.raised().len(), raised);

    // A new WoW process (after Reinstall addon) watches signals again.
    rig.written.lock().unwrap().failing_signals = None;
    rig.bridge.on_capture(CaptureMessage::Wow(Some("456@1".into())));
    assert!(!rig.bridge.status().signals_lost);
}

#[test]
fn a_signal_that_keeps_failing_to_write_turns_signals_off_after_a_few_tries() {
    let mut rig = Rig::new(15_700_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    rig.written.lock().unwrap().failing_signals = Some(std::io::ErrorKind::PermissionDenied);
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    assert!(!rig.bridge.status().signals_out, "one failure is retried");
    for _ in 0..2 {
        rig.advance(2_000);
        rig.bridge.tick();
    }
    let status = rig.bridge.status();
    assert!(status.signals_out && !status.signals_lost);
    assert!(rig.slot(2).contains("sigoff=\"couldn't write the signal files"), "{}", rig.slot(2));
}

#[test]
fn a_failed_write_is_retried_and_doesnt_use_up_a_slot() {
    let mut rig = Rig::new(15_000_000);
    rig.written.lock().unwrap().failing = Some("access denied".into());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    for _ in 0..3 {
        rig.bridge.tick();
        rig.advance(2_000);
    }
    assert_eq!(rig.bridge.link.slot, 1, "no slot spent");
    assert!(rig.bridge.status().write_problem.unwrap().contains("access denied"));

    rig.written.lock().unwrap().failing = None;
    rig.bridge.tick();
    assert!(rig.slot(1).contains("ack=1"), "{}", rig.slot(1));
    assert_eq!(rig.bridge.link.slot, 2);
    assert!(rig.bridge.status().write_problem.is_none());

    // Nothing new: the delivered state isn't sent again.
    rig.advance(2_000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.link.slot, 2);
}

#[test]
fn after_a_reinstall_the_state_goes_out_again() {
    let mut rig = Rig::new(16_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    rig.advance(2_000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.link.slot, 2);
    rig.bridge.republish();
    rig.bridge.tick();
    assert_eq!(rig.bridge.link.slot, 3);
}

#[test]
fn a_machine_no_longer_linked_leaves_the_list_and_a_reorder_keeps_ids_straight() {
    let mut rig = Rig::new(17_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "e": "mac", "id": "t1" }] }));
    rig.bridge.tick();
    let machines = |rig: &Rig| -> Vec<(i64, String)> {
        let snapshot = rig.bridge.snapshot();
        let names: Vec<String> = snapshot["envs"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap().to_string()).collect();
        snapshot["threads"].as_array().unwrap().iter().map(|t| {
            let e = t["e"].as_i64().unwrap();
            (e, names[e as usize - 1].clone())
        }).collect()
    };
    assert_eq!(machines(&rig), vec![(1, "local".into()), (2, "mac".into())]);

    // Another machine is linked ahead of the Mac: the Mac's threads follow it to index 3.
    *rig.t3.links.lock().unwrap() = json!([
        { "environmentId": "linux", "label": "Linux", "status": "unreachable" },
        { "environmentId": "mac", "label": "Mac", "status": "reachable" },
    ]);
    rig.advance(61_000);
    rig.bridge.tick();
    assert_eq!(machines(&rig), vec![(1, "local".into()), (3, "mac".into())]);
    assert_eq!(rig.bridge.snapshot()["view"]["e"], 3);

    // The Mac is unlinked: its threads, projects and open thread go, instead of showing under this PC.
    *rig.t3.links.lock().unwrap() = json!([{ "environmentId": "linux", "label": "Linux", "status": "unreachable" }]);
    rig.advance(61_000);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(machines(&rig), vec![(1, "local".into())]);
    assert!(snapshot["projects"].as_array().unwrap().iter().all(|p| p["e"] == 1), "{}", snapshot["projects"]);
    assert!(snapshot["view"].is_null());
}

#[test]
fn a_slow_t3_doesnt_hold_up_the_games_commands_between_poll_steps() {
    let mut rig = Rig::new(18_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    // Every thread list now takes 5 s: a poll's list step is slower than a tick's budget.
    rig.t3.delays.lock().unwrap().insert("t3_thread_list".into(), 5_000);
    rig.advance(5_000);
    rig.bridge.tick();
    assert!(rig.bridge.poll_run.is_some(), "the poll gave way after its slow step");

    // Stop, pressed meanwhile, runs on the next tick, before the poll goes on.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "stop", "id": "t1" }] }));
    let first = rig.bridge.poll_run.as_ref().map(|run| run.started);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_interrupt").len(), 1);
    // The poll under way ends, and another follows straight away for the command.
    for _ in 0..20 {
        rig.bridge.tick();
        match rig.bridge.poll_run.as_ref() {
            Some(run) if Some(run.started) == first => continue,
            Some(_) => return,
            None => {
                assert!(rig.bridge.poll_at <= *rig.clock.lock().unwrap());
                return;
            }
        }
    }
    panic!("the poll never ended");
}

#[test]
fn a_command_waits_for_one_request_at_most_while_a_slow_poll_reads() {
    let mut rig = Rig::new(18_500_000);
    *rig.t3.links.lock().unwrap() = json!([]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();

    // Every read now takes 3 s. The next poll has plenty of them: three lists, a question
    // check and what it waits on, a launcher, and the thread opened below, which has 120
    // messages over 2000 items (three passes that find none, then two pages), and its question.
    const REQUEST: i64 = 3_000;
    for tool in ["t3_environment_links", "t3_environment_read", "t3_project_list", "t3_thread_list", "t3_thread_read", "t3_pending_request"] {
        rig.t3.delays.lock().unwrap().insert(tool.into(), REQUEST);
    }
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        threads[0]["updatedAt"] = json!("2026-11-06T10:01:00Z");
        threads[0]["pendingRequestCount"] = json!(1);
        threads[0]["itemCount"] = json!(2000);
        threads.push(json!({ "threadId": "launched", "projectId": "p1", "title": "Test it", "status": "completed", "createdBy": "agent", "sender": "t1", "updatedAt": "2026-11-06T10:00:00Z" }));
    }
    let messages: Vec<Value> = (0..120).map(|i| json!({ "position": i, "type": "assistant_message", "text": format!("m{i}") })).collect();
    rig.t3.messages.lock().unwrap().insert("t1".into(), messages);

    // The worker's loop, as in app.rs: frames come in between ticks, with no nap mid-poll.
    // Stop is pressed every 1.7 s, so presses land all through the poll's reads.
    let start = *rig.clock.lock().unwrap();
    let mut pressed: Vec<(u64, i64)> = Vec::new();
    while *rig.clock.lock().unwrap() < start + 60_000 {
        let now = *rig.clock.lock().unwrap();
        while pressed.last().map_or(start + 1_000, |(_, at)| at + 1_700) <= now {
            let at = pressed.last().map_or(start + 1_000, |(_, at)| at + 1_700);
            pressed.push((pressed.len() as u64 + 3, at));
        }
        let mut q = vec![json!({ "s": 2, "t": "open", "id": "t1" })];
        q.extend(pressed.iter().map(|(s, _)| json!({ "s": s, "t": "stop", "id": "t1" })));
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": q }));
        rig.bridge.tick();
        if !rig.bridge.polling() {
            rig.advance(250);
        }
    }

    // The poll read all of it meanwhile.
    let pages = rig.t3.calls_to("t3_thread_read").iter().filter(|a| a["threadId"] == "t1" && a["view"] == "messages" && a["limit"] == 100).count();
    assert_eq!(pages, 5);
    assert!(rig.t3.calls_to("t3_thread_read").iter().any(|a| a["threadId"] == "launched"));
    assert!(rig.t3.calls_to("t3_pending_request").iter().any(|a| a["action"] == "read"));
    assert_eq!(rig.bridge.snapshot()["view"]["items"].as_array().unwrap().len(), VIEW_MESSAGES);

    // Each Stop reached T3 within one request of being pressed.
    let stops = rig.t3.calls_at("t3_thread_interrupt");
    assert!(pressed.len() >= 30, "{} presses", pressed.len());
    for (s, at) in &pressed {
        let prefix = format!("t3wow:c1:{s}:");
        let Some((_, ran)) = stops.iter().find(|(a, _)| str_of(&a["clientRequestId"]).starts_with(&prefix)) else { continue };
        assert!(ran - at <= REQUEST, "Stop {s}, pressed at +{} ms, ran at +{} ms", at - start, ran - start);
    }
    assert!(stops.len() + 1 >= pressed.len(), "{} of {} presses ran", stops.len(), pressed.len());
}

#[test]
fn the_open_thread_says_which_branch_it_is_on() {
    let mut rig = Rig::new(18_600_000);
    *rig.t3.links.lock().unwrap() = json!([]);
    rig.t3.threads.lock().unwrap()[0]["branch"] = json!("feature/show|branch");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    // Pipes escaped for the game, as other text is.
    assert_eq!(snapshot["view"]["br"], "feature/show||branch");
    // T3's list has no branch, so the listed threads don't either.
    assert!(snapshot["threads"][0]["br"].is_null());

    // A thread with no checkout of its own (a scratch thread) has none.
    rig.t3.threads.lock().unwrap()[0].as_object_mut().unwrap().remove("branch");
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(5000);
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["view"]["br"].is_null());
}

#[test]
fn a_saved_script_is_offered_by_name_and_its_command_goes_to_the_threads_agent() {
    let mut rig = Rig::new(18_650_000);
    *rig.t3.links.lock().unwrap() = json!([]);
    // As on a real install: T3's settings hold the list, and the project's own is left over.
    rig.t3.projects.lock().unwrap().insert("local".into(), json!([{ "id": "p1", "title": "app", "scripts": [{ "id": "old", "name": "leftover", "command": "npm run old" }] }]));
    let settings = std::env::temp_dir().join(format!("t3wow-scripts-{}.json", std::process::id()));
    let saved = json!({ "projectSettingsFolded": true, "projectSettingsOverrides": { "p1": { "defaultProjectScripts": [
        { "id": "dev", "name": "serve | app", "command": "npm run dev", "icon": "play", "runOnWorktreeCreate": false },
        { "id": "lint", "name": "lint", "command": "npm run lint", "icon": "lint", "runOnWorktreeCreate": false },
    ] } } });
    std::fs::write(&settings, saved.to_string()).unwrap();
    rig.bridge.set_t3_settings(Some(settings.clone()));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["view"]["scr"], json!([{ "id": "dev", "n": "serve || app" }, { "id": "lint", "n": "lint" }]));
    assert!(snapshot["view"]["pid"].is_null());
    assert!(!snapshot.to_string().contains("npm run"), "commands stay out of the game");

    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "script", "id": "t1", "sc": "dev" }] }));
    rig.bridge.tick();
    let sends = rig.t3.calls_to("t3_thread_send");
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0]["threadId"], "t1");
    assert_eq!(sends[0]["mode"], "auto");
    assert!(str_of(&sends[0]["message"]).contains("saved script \"serve | app\""), "{}", sends[0]);
    assert!(str_of(&sends[0]["message"]).contains("```\nnpm run dev\n```"), "{}", sends[0]);

    // Only a script T3 has saved for the open thread's project: another addon can draw this.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 4, "t": "script", "id": "t1", "sc": "rm -rf" }, { "s": 5, "t": "script", "id": "t2", "sc": "dev" }] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 1);
    let snapshot = rig.bridge.snapshot();
    for s in [4, 5] {
        let refused = snapshot["out"].as_array().unwrap().iter().find(|o| o["s"] == s).unwrap_or_else(|| panic!("no outcome for {s}: {snapshot}"));
        assert_eq!(refused["ok"], false);
    }

    rig.bridge.set_trust(Trust::NoNewThreads);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [{ "s": 6, "t": "script", "id": "t1", "sc": "lint" }] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 2, "like any message, under No new threads");

    rig.bridge.set_trust(Trust::ReadOnly);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 5, "q": [{ "s": 7, "t": "script", "id": "t1", "sc": "lint" }] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 2, "refused under Read-only");
    let _ = std::fs::remove_file(&settings);
}

#[test]
fn a_projects_scripts_are_worked_out_as_t3s_own_dropdown_does() {
    let own = [json!({ "id": "own" })];
    let ids = |settings: Value, own: &[Value]| -> Vec<String> { resolved_scripts(&settings, "p1", own).iter().map(|s| str_of(&s["id"]).to_string()).collect() };
    let one = |id: &str| json!([{ "id": id }]);

    assert_eq!(ids(json!({ "projectSettingsFolded": true, "defaultProjectScripts": one("all"), "projectSettingsOverrides": { "p1": { "defaultProjectScripts": one("mine") } } }), &own), ["mine"]);
    assert_eq!(ids(json!({ "projectSettingsFolded": true, "projectSettingsOverrides": { "p1": { "defaultProjectScripts": [] } }, "defaultProjectScripts": one("all") }), &own), Vec::<String>::new());
    assert_eq!(ids(json!({ "projectSettingsFolded": true, "defaultProjectScripts": one("all"), "projectScriptOverrides": { "p1": one("old") } }), &own), ["all"], "folded: the older settings no longer count");
    assert_eq!(ids(json!({ "projectScriptOverrides": { "p1": one("old") }, "defaultProjectScripts": one("all") }), &own), ["old"]);
    assert_eq!(ids(json!({ "projectScriptOverrides": { "p1": null }, "defaultProjectScripts": one("all") }), &own), ["all"]);
    assert_eq!(ids(json!({ "defaultProjectScripts": one("all") }), &own), ["own"]);
    assert_eq!(ids(json!({ "defaultProjectScripts": one("all") }), &[]), ["all"]);
    assert_eq!(ids(Value::Null, &own), ["own"]);
}

#[test]
fn only_t3_on_this_pc_can_say_which_scripts_a_project_has() {
    let script = json!([{ "id": "p1", "title": "app", "scripts": [{ "id": "old", "name": "leftover", "command": "npm run old" }] }]);
    let mut rig = Rig::new(18_660_000);
    rig.t3.projects.lock().unwrap().insert("mac".into(), script.clone());
    rig.bridge.set_t3_settings(Some(std::env::temp_dir().join("t3wow-no-such-settings.json")));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "e": "mac", "id": "t1" }] }));
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["view"]["sna"], true, "a linked machine's list can't be known");
    assert!(snapshot["view"]["scr"].is_null(), "and its leftover list isn't shown");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "script", "e": "mac", "id": "t1", "sc": "old" }] }));
    rig.bridge.tick();
    assert!(rig.t3.calls_to("t3_thread_send").is_empty(), "nothing to run");

    // Connected to a T3 elsewhere: this PC's disk says nothing about its projects.
    let mut rig = Rig::new(18_670_000);
    *rig.t3.links.lock().unwrap() = json!([]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["view"]["sna"], true);
}

#[test]
fn opening_another_thread_while_the_open_one_is_read_drops_that_read() {
    let mut rig = Rig::new(18_700_000);
    *rig.t3.links.lock().unwrap() = json!([]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let mut t2 = rig.t3.threads.lock().unwrap()[0].clone();
    t2["threadId"] = json!("t2");
    t2["title"] = json!("Other");
    rig.t3.threads.lock().unwrap().push(t2);

    // t1 changes and reads are slow: the next poll reads it again, a request at a time.
    rig.t3.delays.lock().unwrap().insert("t3_thread_read".into(), 3_000);
    rig.t3.set("running", "2026-11-06T10:01:00Z");
    rig.advance(4_000);
    while rig.bridge.poll_run.as_ref().is_none_or(|run| run.reading.is_none()) {
        rig.bridge.tick();
    }
    let t1_pages = |rig: &Rig| rig.t3.calls_to("t3_thread_read").iter().filter(|a| a["threadId"] == "t1" && a["view"] == "messages").count();
    let pages = t1_pages(&rig);

    // Opening t2 meanwhile drops t1's read: it doesn't come back as the open thread, and
    // its cache stays for a later read.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 3, "t": "open", "id": "t2" }] }));
    rig.bridge.tick();
    assert_eq!(t1_pages(&rig), pages);
    assert!(rig.bridge.view_key.is_none());
    assert_eq!(rig.bridge.view_cache.as_ref().map(|c| c.id.as_str()), Some("t1"));
    for _ in 0..20 {
        if rig.bridge.snapshot()["view"]["id"] == "t2" {
            break;
        }
        rig.bridge.tick();
    }
    assert_eq!(rig.bridge.snapshot()["view"]["t"], "Other");
    assert_eq!(t1_pages(&rig), pages);
}

#[test]
fn the_next_poll_counts_from_the_end_of_the_last_and_failures_space_them_out() {
    let mut rig = Rig::new(19_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    // A poll that takes 30 s: the next one is 12 s after it ends, not straight away.
    rig.t3.delays.lock().unwrap().insert("t3_thread_list".into(), 5_000);
    rig.advance(12_000);
    while {
        rig.bridge.tick();
        rig.bridge.poll_run.is_some()
    } {}
    let ended = *rig.clock.lock().unwrap();
    assert_eq!(rig.bridge.poll_at, ended + 12_000);
    rig.t3.delays.lock().unwrap().clear();

    // T3 fails: 24 s, 48 s, then at most a minute between tries.
    rig.t3.failing.lock().unwrap().insert("t3_thread_list".into(), "connection refused".into());
    rig.t3.failing.lock().unwrap().insert("t3_environment_links".into(), "connection refused".into());
    let mut gaps = Vec::new();
    for _ in 0..4 {
        let wait = rig.bridge.poll_at - *rig.clock.lock().unwrap();
        rig.advance(wait.max(0));
        rig.bridge.tick();
        gaps.push(rig.bridge.poll_at - *rig.clock.lock().unwrap());
    }
    assert_eq!(gaps, vec![24_000, 48_000, 60_000, 60_000]);
    assert!(!rig.bridge.status().t3_ok);

    rig.t3.failing.lock().unwrap().clear();
    rig.advance(60_000);
    rig.bridge.tick();
    assert!(rig.bridge.status().t3_ok);
    assert_eq!(rig.bridge.poll_at - *rig.clock.lock().unwrap(), 12_000);
}

#[test]
fn past_the_polls_deadline_question_checks_wait_for_the_next_poll() {
    let mut rig = Rig::new(20_000_000);
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        for n in 2..=6 {
            let mut t = threads[0].clone();
            t["threadId"] = json!(format!("t{n}"));
            threads.push(t);
        }
    }
    // Each check reads the thread, and each read takes 8 s.
    rig.t3.delays.lock().unwrap().insert("t3_thread_read".into(), 8_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    while {
        rig.bridge.tick();
        rig.bridge.poll_run.is_some()
    } {}
    // 12 working threads on two machines; the deadline (20 s) allows three reads, plus the one under way.
    let checks = rig.t3.calls_to("t3_thread_read").len();
    assert!(checks <= 4, "{checks} reads");
    assert_eq!(rig.bridge.snapshot()["threads"].as_array().unwrap().len(), 12, "the lists are all there");
}

#[test]
fn a_thread_answered_and_finished_between_two_looks_still_notifies() {
    let mut rig = Rig::new(21_000_000);
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        threads[0]["pendingRequestCount"] = json!(1);
    }
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    rig.t3.set("running", "2026-11-06T10:01:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.last_status["local:t1"], "waiting");

    // Answered in T3, and the agent finished before the next poll.
    rig.t3.threads.lock().unwrap()[0]["pendingRequestCount"] = json!(0);
    rig.t3.set("completed", "2026-11-06T10:02:00Z");
    rig.advance(15_000);
    rig.bridge.tick();
    let latest = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(latest.contains("e=\"local\",id=\"t1\",t=\"Fix tests\",s=\"completed\"}"), "{latest}");
}

#[test]
fn an_event_says_when_the_thread_was_last_seen_as_it_was() {
    let mut rig = Rig::new(21_500_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    // The lists take a while: the thread was seen when the first was asked for, not when
    // the poll got round to taking them in.
    rig.t3.delays.lock().unwrap().insert("t3_thread_list".into(), 3_000);
    rig.advance(15_000);
    let poll = *rig.clock.lock().unwrap();
    for _ in 0..20 {
        rig.bridge.tick();
        if rig.bridge.poll_run.is_none() {
            break;
        }
    }
    let listed_at = rig.t3.calls_at("t3_thread_list").iter().map(|(_, at)| *at).filter(|at| *at >= poll).min().unwrap();
    let seen = rig.bridge.status_seen["local:t1"];
    assert_eq!(seen, listed_at);
    assert_eq!(rig.bridge.last_status["local:t1"], "running");
    assert!(*rig.clock.lock().unwrap() >= seen + 6_000, "the lists took no time");

    rig.t3.set("completed", "2026-11-06T10:02:00Z");
    rig.advance(15_000);
    for _ in 0..20 {
        rig.bridge.tick();
        if rig.bridge.poll_run.is_none() {
            break;
        }
    }
    let event = rig.bridge.events.last().cloned().unwrap();
    assert_eq!((event["id"].clone(), event["s"].clone(), event["p"].clone()), (json!("t1"), json!("completed"), json!(seen)));
    assert!(event["n"].as_i64().unwrap() >= seen + 15_000, "{event}");
    let latest = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(latest.contains(&format!("p={seen},e=\"local\",id=\"t1\"")), "{latest}");
}

#[test]
fn a_working_thread_that_drops_off_the_list_still_notifies_when_it_ends() {
    let mut rig = Rig::new(22_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    // t1 leaves the lists (settled past their limits) but still runs; reads still find it.
    let t1 = rig.t3.threads.lock().unwrap()[0].clone();
    rig.t3.threads.lock().unwrap()[0]["threadId"] = json!("t2");
    rig.t3.unlisted.lock().unwrap().push(t1);
    rig.advance(15_000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.last_status.get("local:t1").map(String::as_str), Some("running"), "still watched while it runs");

    rig.t3.unlisted.lock().unwrap()[0]["status"] = json!("completed");
    rig.advance(15_000);
    rig.bridge.tick();
    let latest = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(latest.contains("e=\"local\",id=\"t1\",t=\"Fix tests\",s=\"completed\"}"), "{latest}");
    assert!(!rig.bridge.last_status.contains_key("local:t1"), "forgotten once it ended");
}

#[test]
fn a_working_thread_off_the_list_survives_failed_reads_and_still_notifies() {
    let mut rig = Rig::new(22_500_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    let t1 = rig.t3.threads.lock().unwrap()[0].clone();
    rig.t3.threads.lock().unwrap()[0]["threadId"] = json!("t2");
    rig.t3.unlisted.lock().unwrap().push(t1);
    // T3 can't read threads for a while: t1 is still watched, not forgotten.
    rig.t3.failing.lock().unwrap().insert("t3_thread_read".into(), "busy".into());
    for _ in 0..2 {
        rig.advance(15_000);
        rig.bridge.tick();
    }
    assert_eq!(rig.bridge.last_status.get("local:t1").map(String::as_str), Some("running"), "kept through failed reads");

    rig.t3.failing.lock().unwrap().clear();
    rig.t3.unlisted.lock().unwrap()[0]["status"] = json!("completed");
    rig.advance(15_000);
    rig.bridge.tick();
    let latest = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
    assert!(latest.contains("e=\"local\",id=\"t1\",t=\"Fix tests\",s=\"completed\"}"), "{latest}");

    // A thread that stays unreadable (deleted) is dropped after a few polls.
    rig.t3.unlisted.lock().unwrap()[0]["status"] = json!("running");
    rig.bridge.last_status.insert("local:t1".into(), "running".into());
    rig.t3.failing.lock().unwrap().insert("t3_thread_read".into(), "not found".into());
    for _ in 0..UNLISTED_MISSES {
        rig.advance(15_000);
        rig.bridge.tick();
    }
    assert!(!rig.bridge.last_status.contains_key("local:t1"), "dropped after {UNLISTED_MISSES} failed reads");
}

/// A thread's messages, as T3 numbers them (every other position, as tool calls sit between).
fn conversation(texts: &[&str]) -> Vec<Value> {
    texts
        .iter()
        .enumerate()
        .map(|(i, text)| json!({ "position": i * 2, "type": if i % 2 == 0 { "user_message" } else { "assistant_message" }, "text": text }))
        .collect()
}

#[test]
fn a_message_with_code_also_comes_in_segments_and_its_text_stays_as_before() {
    let mut rig = Rig::new(23_000_000);
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["plain", "Run `npm test`:\n```\nok | fail\n```"]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let view = rig.bridge.snapshot()["view"].clone();
    let items = view["items"].as_array().unwrap();
    assert_eq!(items[0], json!({ "r": "u", "x": "plain", "p": 0 }), "no segments without code");
    assert_eq!(items[1]["x"], "Run |cffc8c8a0npm test|r:\n|cffc8c8a0ok || fail|r");
    assert_eq!(items[1]["g"], json!(["Run \u{1}npm test\u{2}:", { "c": "ok | fail", "k": block_key("ok | fail") }]));
}

#[test]
fn a_message_and_its_copy_box_show_what_the_fonts_draw() {
    let mut rig = Rig::new(23_000_000);
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["plain", "✅ done: `cat logs/🚀.txt`"]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let items = rig.bridge.snapshot()["view"]["items"].clone();
    assert!(items[0]["cx"].is_null(), "no copy text when nothing changed");
    assert_eq!(items[1]["x"], "✓ done: |cffc8c8a0cat logs/.txt|r");
    // The copy box's font can't draw an emoji either: it shows the view's text.
    assert!(items[1]["cx"].is_null(), "the copy box has emoji: {}", items[1]["cx"]);
}

/// A rig with thread t1 open and every copy recorded instead of reaching the clipboard.
fn copy_rig(start_ms: i64, messages: Vec<Value>) -> (Rig, Arc<Mutex<Vec<String>>>) {
    let mut rig = Rig::new(start_ms);
    rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
    let copied = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&copied);
    rig.bridge.copy_text = Box::new(move |text| {
        sink.lock().unwrap().push(text.to_string());
        Ok(())
    });
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    (rig, copied)
}

#[test]
fn the_copy_icon_puts_t3s_markdown_or_one_code_block_on_the_clipboard() {
    let reply = "Run this:\n\n```sh\nnpm test\n\t--watch\n```\n\nThen **model:codex/gpt-5** and\n\n```\nsecond\n```";
    let (mut rig, copied) = copy_rig(23_100_000, conversation(&["plain", reply]));
    // The game names each message by its place in the thread.
    let items = view_items(&rig);
    assert_eq!((items[0]["p"].clone(), items[1]["p"].clone()), (json!(0), json!(2)));
    // The whole message, as T3 has it: its markdown, fences and model reference included.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 3), json!({ "s": 3, "ok": true }));
    // A code block: its code alone, tabs and all.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 4, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 1 }, { "s": 5, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 2 }] }));
    rig.bridge.tick();
    assert_eq!(*copied.lock().unwrap(), [reply, "npm test\n\t--watch", "second"]);
    // Read from what the companion already has: no read of T3 for it.
    let reads = rig.t3.calls_to("t3_thread_read").len();
    // A block or a message that isn't there: the reason, and nothing copied.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [{ "s": 6, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 3 }, { "s": 7, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 0, "b": 1 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 6)["x"], "that code block isn't in the message any more");
    assert_eq!(outcome(&rig, 7)["x"], "that code block isn't in the message any more");
    // Another thread than the one open: refused, whatever it names.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 5, "q": [{ "s": 8, "t": "copy", "at": rig.now_s(), "id": "t2", "p": 0 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 8)["x"], "that thread isn't open any more");
    assert_eq!(copied.lock().unwrap().len(), 3);
    assert_eq!(rig.t3.calls_to("t3_thread_read").len(), reads, "copying read T3 again");
    // The clipboard refusing: its reason.
    rig.bridge.copy_text = Box::new(|_| Err("another program is using the clipboard: try again".into()));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 6, "q": [{ "s": 9, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 0 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 9)["x"], "another program is using the clipboard: try again");
    // The game is only told it can copy where the clipboard can be written.
    #[cfg(any(windows, target_os = "macos"))]
    assert_eq!(rig.bridge.snapshot()["cp"], true);
    #[cfg(not(any(windows, target_os = "macos")))]
    assert!(rig.bridge.snapshot().get("cp").is_none());
}

#[test]
fn a_long_message_is_read_again_whole_to_copy_it() {
    let long = format!("start {} end", "x".repeat(7000));
    // The view's read stops at 6,000 characters, as T3 cuts it.
    let (mut rig, copied) = copy_rig(23_200_000, conversation(&["plain", &long]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 3), json!({ "s": 3, "ok": true }));
    assert_eq!(*copied.lock().unwrap(), [long]);
    let read = rig.t3.calls_to("t3_thread_read").into_iter().find(|a| a["maxCharsPerItem"] == json!(COPY_CHARS)).expect("not read again");
    assert_eq!((read["afterPosition"].clone(), read["limit"].clone()), (json!(1), json!(1)));

    // Longer than one read: the rest of it is read by its item, piece by piece.
    let huge = format!("begin {} finish", "y".repeat(45_000));
    rig.t3.messages.lock().unwrap().get_mut("t1").unwrap()[1] = json!({ "position": 2, "itemId": "m2", "type": "assistant_message", "text": huge });
    rig.t3.item_texts.lock().unwrap().insert("m2".into(), huge.clone());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 4, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 4), json!({ "s": 4, "ok": true }));
    assert_eq!(copied.lock().unwrap().last(), Some(&huge));
    let pieces: Vec<Value> = rig.t3.calls_to("t3_thread_read").into_iter().filter(|a| a["itemId"] == "m2").map(|a| a["textOffset"].clone()).collect();
    assert_eq!(pieces, [json!(20_000), json!(40_000)]);

    // Past what the companion reads (10 pieces): refused, not cut short.
    let endless = "z".repeat(210_000);
    rig.t3.item_texts.lock().unwrap().insert("m2".into(), endless.clone());
    rig.t3.messages.lock().unwrap().get_mut("t1").unwrap()[1]["text"] = json!(endless);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [{ "s": 5, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 5)["x"], "it's over 200000 characters: copy it in T3");
    assert_eq!(copied.lock().unwrap().len(), 2);
}

#[test]
fn a_code_block_the_view_cut_through_its_closing_fence_isnt_mistaken_for_a_later_one() {
    // The view's read stops two backticks into the closing fence of an empty block: the game
    // draws those backticks as block 1. The whole message has no such block.
    let whole = format!("{}\n```\n```\n\n```\nsecond\n```", "p".repeat(5_993));
    let cut: String = whole.chars().take(6_000).collect();
    assert!(cut.ends_with("```\n``"), "{}", &cut[5_990..]);
    let (mut rig, copied) = copy_rig(23_250_000, conversation(&["plain", &whole]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 1 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 3)["x"], "that code block isn't in the message any more");
    assert!(copied.lock().unwrap().is_empty(), "copied {:?}", copied.lock().unwrap());
}

#[test]
fn a_code_block_after_cr_lf_lines_is_counted_where_the_game_cut_the_message() {
    // CR LF line breaks: the game cuts the message after making them LF, so a block it drew
    // near the 6,000th character is the companion's too. The read cut it short, so the
    // companion reads it whole and counts against what the view had.
    let whole = format!("{}```\necho hi\n```\n\n```\nnext\n```\n{}", "x\r\n".repeat(1_990), "y".repeat(500));
    let (mut rig, copied) = copy_rig(23_320_000, conversation(&["plain", &whole]));
    let g = view_items(&rig)[1]["g"].clone();
    assert_eq!(g.as_array().unwrap().iter().filter(|s| s["c"].is_string()).count(), 2, "{}", g.to_string().chars().rev().take(200).collect::<String>());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 1 }, { "s": 4, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 2 }] }));
    rig.bridge.tick();
    assert_eq!(*copied.lock().unwrap(), ["echo hi", "next"]);
}

#[test]
fn without_its_read_cached_a_block_is_copied_only_when_what_the_game_drew_is_certain() {
    let long = format!("{}\n```\nfirst\n```\n```\nsecond\n```", "p".repeat(6_100));
    let (mut rig, copied) = copy_rig(23_310_000, conversation(&["```\nshort\n```", &long]));
    // The cache gone (a read failed, or one is under way when the copy comes).
    rig.bridge.view_cache = None;
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 0, "b": 1 }, { "s": 4, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 1 }] }));
    rig.bridge.tick();
    // A short message is drawn whole: its block is certain. A long one may have been cut
    // anywhere, so its block isn't guessed.
    assert_eq!(outcome(&rig, 3), json!({ "s": 3, "ok": true }));
    assert_eq!(outcome(&rig, 4)["x"], "that message is being read again: copy the block in a moment");
    assert_eq!(*copied.lock().unwrap(), ["short"]);
}

#[test]
fn a_code_block_is_copied_only_if_it_still_starts_as_the_block_the_game_drew() {
    let reply = "```\n\tfirst line ✅\nmore\n```\n```\nsecond\n```";
    let (mut rig, copied) = copy_rig(23_315_000, conversation(&["plain", reply]));
    let g = view_items(&rig)[1]["g"].clone();
    let keys: Vec<String> = g.as_array().unwrap().iter().filter(|s| s["c"].is_string()).map(|s| str_of(&s["k"]).to_string()).collect();
    assert_eq!(keys.len(), 2);
    // The game sends each block's mark back; T3's text, tabs and emoji and all, matches it.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 1, "k": keys[0] },
        { "s": 4, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 2, "k": keys[1] },
        // A block found where the game drew another (its mark differs): refused.
        { "s": 5, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 2, "k": keys[0] },
    ] }));
    rig.bridge.tick();
    assert_eq!(*copied.lock().unwrap(), ["\tfirst line ✅\nmore", "second"]);
    assert_eq!(outcome(&rig, 5)["x"], "that code block changed since it was drawn: copy it again");
}

#[test]
fn a_block_starting_with_emoji_or_cut_in_its_first_line_still_copies() {
    // A first line of emoji only (drawn as spaces), and a message whose cut falls in its last
    // block's first line: both copy, whole.
    let cut = format!("{}\n```\nabcdefghijklmnopqrstuvwxyz0123456789\nmore\n```", "x".repeat(5_980));
    let (mut rig, copied) = copy_rig(23_316_000, conversation(&["```\n🎉\necho hi\n```", &cut]));
    let items = view_items(&rig);
    let key_of = |item: &Value| item["g"].as_array().unwrap().iter().find(|s| s["c"].is_string()).map(|s| s["k"].clone()).unwrap();
    let (emoji, last) = (key_of(&items[0]), key_of(&items[1]));
    assert!(emoji.is_string(), "{emoji}");
    assert!(last.is_null(), "a block the cut may split has a mark: {last}");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 0, "b": 1, "k": emoji },
        { "s": 4, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 1 },
    ] }));
    rig.bridge.tick();
    assert_eq!(*copied.lock().unwrap(), ["🎉\necho hi", "abcdefghijklmnopqrstuvwxyz0123456789\nmore"]);
}

#[test]
fn a_cache_miss_on_a_message_t3_cut_counts_its_cut_as_t3_does() {
    // CR LF lines make T3's read (6,000 of its characters) stop two backticks into an empty
    // block's closing fence, though the text is under 6,000 once its line breaks are LF.
    let whole = format!("{}pp\n```\n```\n\n```\necho later\n```", "x\r\n".repeat(1_997));
    let (mut rig, copied) = copy_rig(23_318_000, conversation(&["plain", &whole]));
    let g = view_items(&rig)[1]["g"].clone();
    let first = g.as_array().unwrap().iter().find(|s| s["c"].is_string()).cloned().unwrap();
    assert_eq!(first["c"], "``", "{first}");
    rig.bridge.view_cache = None;
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2, "b": 1, "k": first["k"] }] }));
    rig.bridge.tick();
    assert_ne!(outcome(&rig, 3)["ok"], true, "{}", outcome(&rig, 3));
    assert!(copied.lock().unwrap().is_empty(), "copied {:?}", copied.lock().unwrap());
}

#[test]
fn a_code_block_after_a_quote_in_your_message_copies_as_the_game_numbers_it() {
    let cite = "[Assistant quote](t3-citation://v1/local/t1/m-answer?text=a%0A%60%60%60&start=0&end=5&prefix=&suffix=)";
    let mine = format!("{cite}\n\n```\nmy code\n```");
    let (mut rig, copied) = copy_rig(23_300_000, conversation(&["question", "a\n```", &mine]));
    let g = view_items(&rig)[2]["g"].clone();
    assert_eq!(g.as_array().unwrap().iter().filter(|s| s["c"].is_string()).count(), 1, "{g}");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 4, "b": 1 }, { "s": 4, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 4 }] }));
    rig.bridge.tick();
    // The block, and the whole message as T3 has it, its quote's link and all.
    assert_eq!(*copied.lock().unwrap(), ["my code".to_string(), mine]);
}

#[test]
fn a_copy_that_waited_doesnt_replace_what_you_copied_since() {
    let (mut rig, copied) = copy_rig(23_350_000, conversation(&["plain", "reply"]));
    // Clicked 16 seconds before the companion got to it (busy, or closed meanwhile): refused
    // before anything is read for it, even a message it would have to read again.
    let reads = rig.t3.calls_to("t3_thread_read").len();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "copy", "at": rig.now_s() - 16, "id": "t1", "p": 0 }, { "s": 5, "t": "copy", "at": rig.now_s() - 16, "id": "t1", "p": 99 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 3)["x"], "it waited too long to be copied: click it again");
    assert_eq!(outcome(&rig, 5)["x"], "it waited too long to be copied: click it again");
    assert!(rig.t3.calls_to("t3_thread_read")[reads..].iter().all(|a| a["maxCharsPerItem"] != json!(COPY_CHARS)), "read for a copy it refused");
    // One with no time at all is refused the same way.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 6, "t": "copy", "id": "t1", "p": 0 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 6)["x"], "it waited too long to be copied: click it again");
    assert!(copied.lock().unwrap().is_empty());
}

#[test]
fn copying_works_at_every_trust_level_but_only_when_signed() {
    let (mut rig, copied) = copy_rig(23_300_000, conversation(&["plain", "reply"]));
    rig.bridge.set_trust(Trust::ReadOnly);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 0 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 3), json!({ "s": 3, "ok": true }));
    // Another addon's strip can read, but it can't replace what your clipboard holds.
    rig.signer = None;
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 4, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 2 }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 4), json!({ "s": 4, "ok": false, "x": UNSIGNED_REASON }));
    assert_eq!(*copied.lock().unwrap(), ["plain"]);
}

#[test]
fn a_file_selection_reaches_the_game_as_a_quote_with_its_filename_and_lines() {
    let mut rig = Rig::new(23_000_000);
    let link = "[my file.rs L4 to L6](t3-context://v1/review-comment/review-comment_file-comment-1797100000000-1)";
    let mut messages = conversation(&[&format!("Explain {link} please."), link]);
    messages[0]["context"] = json!({ "version": 1, "records": [{
        "version": 1, "kind": "review-comment", "contextId": "review-comment_file-comment-1797100000000-1",
        "label": "my file.rs L4 to L6", "sectionId": "file:src/my file.rs", "sectionTitle": "File excerpt",
        "filePath": "src/my file.rs", "rangeLabel": "L4 to L6", "startIndex": 3, "endIndex": 5,
        "text": "", "diff": "fn run() {\n    go();\n}"
    }] });
    rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items[0]["g"], json!(["Explain", { "q": "my file.rs L4 to L6", "file": true }, "please."]));
    assert_eq!(items[0]["x"], "Explain\n|cff808080> my file.rs L4 to L6|r\nplease.");
    assert!(items[1]["g"].is_null(), "only user messages carry file selections");
}

#[test]
fn a_quote_of_the_agents_response_reaches_the_game_tied_to_the_words_it_quotes() {
    let mut rig = Rig::new(23_000_000);
    let cite = "[Assistant quote](t3-citation://v1/local/t1/m-answer?text=bar+%7C+baz&start=4&end=13&prefix=Foo+&suffix=+qux.&comment=Why+this%3F)";
    let unknown = "[Assistant quote](t3-citation://v1/local/t1/m-answer?text=bar&start=4&end=7&prefix=&suffix=&color=red)";
    let mut messages = conversation(&["question", "Foo **bar | baz** qux.", &format!("See {cite} please. {unknown}")]);
    messages[1]["messageId"] = json!("m-answer");
    rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let items = view_items(&rig);
    let g = items[2]["g"].as_array().unwrap();
    assert_eq!(g[0], "See");
    let quote = &g[1];
    assert_eq!((quote["q"].as_str(), quote["cm"].as_str(), quote["i"].as_u64()), (Some("bar | baz"), Some("Why this?"), Some(2)), "{quote}");
    // A link T3 wouldn't take (an unknown key) stays as written: its words.
    assert_eq!(g[2], "please. Assistant quote");
    // The source item marks the quoted words in the text the game draws.
    let x = str_of(&items[1]["x"]);
    let hl = items[1]["hl"].as_array().unwrap();
    assert_eq!(hl.len(), 1);
    assert_eq!(hl[0][0], quote["id"]);
    let (from, to) = (hl[0][2].as_u64().unwrap() as usize, hl[0][3].as_u64().unwrap() as usize);
    assert_eq!(&x[from - 1..to], "bar || baz");
    // Copying (and an older addon) gets the quote as text.
    assert_eq!(str_of(&items[2]["x"]), "See\n|cff808080> bar || baz|r\nWhy this?\nplease. Assistant quote");
    assert!(!rig.bridge.snapshot().to_string().contains("m-answer"), "an id the game doesn't need went out");
}

/// A message of yours with quotes past what one read whole gives (`QUOTE_TEXT_CHARS`), as T3
/// reads it: links (before 0.1.17) or markers and a block of quotes.
fn long_quotes(t3: &FakeT3) -> String {
    // A link holds the text percent-encoded, nine times its length: one is enough.
    let (quotes, comment) = if *t3.quotes_as_links.lock().unwrap() { (1, 2300) } else { (3, 7000) };
    let cite = |n: usize| crate::cites::Cite {
        env: "local".into(), thread: "t1".into(), message: "m-answer".into(), text: "引".repeat(700), start: 0, end: 700,
        prefix: String::new(), suffix: String::new(), comment: Some(format!("{n}{}", "注".repeat(comment))),
    };
    let text = (0..quotes).map(|n| format!("[Assistant quote]({}) ", crate::cites::href(&cite(n)))).collect::<String>() + "Why?";
    let read = t3.read_quotes(&text).chars().count();
    assert!(read > QUOTE_TEXT_CHARS as usize, "the quote fits a whole read: {read}");
    text
}

#[test]
fn a_message_of_yours_cut_short_in_a_quote_is_read_whole() {
    for links in [false, true] {
        let mut rig = Rig::new(23_000_000);
        *rig.t3.quotes_as_links.lock().unwrap() = links;
        // Past one read whole too (long comments): read on from where it stopped.
        let text = long_quotes(&rig.t3);
        let mut messages = conversation(&["question", &format!("Answer: {}", "引".repeat(700)), &text]);
        messages[1]["messageId"] = json!("m-answer");
        messages[2]["itemId"] = json!("m-you");
        rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
        rig.t3.item_texts.lock().unwrap().insert("m-you".into(), text);
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
        rig.bridge.tick();
        let items = view_items(&rig);
        let g = items[2]["g"].as_array().unwrap();
        let quote = &g[0];
        assert_eq!((quote["q"].as_str().map(|q| q.chars().count()), quote["i"].as_u64()), (Some(700), Some(2)), "links {links}: {}", items[2]);
        assert_eq!(g.last().unwrap(), "Why?");
        assert_eq!(quote["cm"].as_str().map(|c| c.chars().count()), Some(1001), "the comment, as much as the game shows");
        let whole_reads = |rig: &Rig| rig.t3.calls_to("t3_thread_read").into_iter().filter(|a| a["itemId"] == "m-you").count();
        assert_eq!(whole_reads(&rig), 2, "one read, and one on from where it stopped");
        // The thread moves on with your message still its last: read again (it may grow), it's
        // taken as read whole before.
        let reads = rig.t3.calls_to("t3_thread_read").len();
        rig.t3.set("running", "2026-11-06T10:05:00Z");
        rig.advance(61_000);
        rig.bridge.tick();
        assert!(rig.t3.calls_to("t3_thread_read").len() > reads, "the thread wasn't read again");
        assert_eq!(whole_reads(&rig), 2, "read whole again");
        assert_eq!(view_items(&rig)[2]["g"][0]["i"], 2, "the quote is gone after the read");
    }
}

#[test]
fn a_whole_read_that_fails_on_the_way_is_tried_again_next_poll() {
    for links in [false, true] {
        let mut rig = Rig::new(23_000_000);
        *rig.t3.quotes_as_links.lock().unwrap() = links;
        let text = long_quotes(&rig.t3);
        let mut messages = conversation(&["question", &format!("Answer: {}", "引".repeat(700)), &text, "An answer after it."]);
        messages[1]["messageId"] = json!("m-answer");
        messages[2]["itemId"] = json!("m-you");
        rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
        rig.t3.item_texts.lock().unwrap().insert("m-you".into(), text);
        *rig.t3.fail_offset_once.lock().unwrap() = Some(QUOTE_TEXT_CHARS);
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
        rig.bridge.tick();
        let g = view_items(&rig)[2]["g"].clone();
        assert!(g[0]["q"].is_null(), "a quote from half a link: {g}");
        assert!(!g.to_string().contains("assistant"), "links {links}: a marker or the block went out: {g}");
        // Nothing changed in the thread: the next poll reads it all again, and the quote comes.
        rig.advance(61_000);
        rig.bridge.tick();
        assert_eq!(view_items(&rig)[2]["g"][0]["i"], 2, "{}", view_items(&rig)[2]);
    }
}

#[test]
fn the_open_thread_reads_only_whats_new_and_still_sees_its_last_message_grow() {
    let mut rig = Rig::new(23_000_000);
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["one", "two", "three"]));
    rig.t3.threads.lock().unwrap()[0]["itemCount"] = json!(5);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let message_reads = |rig: &Rig| rig.t3.calls_to("t3_thread_read").into_iter().filter(|a| a["view"] == "messages" && a["threadId"] == "t1" && a["limit"] == 100).collect::<Vec<_>>();
    assert_eq!(message_reads(&rig).len(), 1);

    // The agent's last message grows, and a new one comes.
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["one", "two", "three, and more", "four"]));
    rig.t3.threads.lock().unwrap()[0]["itemCount"] = json!(7);
    rig.t3.set("running", "2026-11-06T10:00:05Z");
    rig.advance(5_000);
    rig.bridge.tick();
    let reads = message_reads(&rig);
    assert_eq!(reads.len(), 2);
    assert_eq!(reads[1]["afterPosition"], 3, "read on from the last message seen (position 4), itself included");
    let view = rig.bridge.snapshot()["view"].clone();
    let texts: Vec<&str> = view["items"].as_array().unwrap().iter().map(|i| i["x"].as_str().unwrap()).collect();
    assert_eq!(texts, vec!["one", "two", "three, and more", "four"]);

    // A rollback leaves fewer items: everything is read again.
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["one", "two"]));
    rig.t3.threads.lock().unwrap()[0]["itemCount"] = json!(3);
    rig.t3.set("running", "2026-11-06T10:00:10Z");
    rig.advance(5_000);
    rig.bridge.tick();
    let reads = message_reads(&rig);
    assert_eq!(reads[2]["afterPosition"], -1, "read from the first item: {}", reads[2]);
    let view = rig.bridge.snapshot()["view"].clone();
    assert_eq!(view["items"].as_array().unwrap().len(), 2);
}

#[test]
fn the_view_names_the_games_sends_it_shows_by_the_message_t3_made() {
    let mut rig = Rig::new(23_000_000);
    let said = |position: u64, text: &str| json!({ "position": position, "type": "user_message", "text": text, "messageId": format!("message:{text}") });
    rig.t3.messages.lock().unwrap().insert("t1".into(), vec![said(0, "earlier")]);
    rig.t3.threads.lock().unwrap()[0]["itemCount"] = json!(1);
    let sent = "see [the docs](https://example.com/docs)";
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }, { "s": 3, "t": "send", "id": "t1", "m": sent }] }));
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["view"]["sent"].is_null(), "named before T3 shows it");

    // T3 shows it, worded as the view words it; a message someone else sent isn't the game's.
    rig.t3.messages.lock().unwrap().insert("t1".into(), vec![said(0, "earlier"), said(2, sent), said(4, "from T3 itself")]);
    rig.t3.threads.lock().unwrap()[0]["itemCount"] = json!(5);
    rig.t3.set("running", "2026-11-06T10:00:05Z");
    rig.advance(5_000);
    rig.bridge.tick();
    let view = rig.bridge.snapshot()["view"].clone();
    assert_eq!(view["items"][1]["x"], "see the docs");
    assert_eq!(view["sent"], json!([3]));
    assert!(view["sentU"].is_null(), "the session tag stays in the companion");

    // A new UI session (a reload, or a crash that rolls command numbers back): the numbers
    // named before mean other sends now, even in a view built before it.
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "q": [] }));
    assert!(rig.bridge.snapshot()["view"]["sent"].is_null(), "an earlier session's sends still named");
}

#[test]
fn an_open_thread_past_the_lists_limits_is_still_read_again_now_and_then() {
    let mut rig = Rig::new(24_000_000);
    let old = json!({ "threadId": "old", "projectId": "p1", "title": "Old", "status": "completed", "settled": true, "updatedAt": "2026-01-01T00:00:00Z", "itemCount": 3 });
    rig.t3.unlisted.lock().unwrap().push(old);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "old" }] }));
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["view"]["t"], "Old");

    rig.t3.unlisted.lock().unwrap()[0]["title"] = json!("Old, renamed");
    rig.advance(25_000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["view"]["t"], "Old, renamed");
}

#[test]
fn a_question_that_cant_be_read_once_stays_a_question() {
    let mut rig = Rig::new(25_000_000);
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        threads[0]["status"] = json!("waiting");
        threads[0]["pendingRequestCount"] = json!(1);
    }
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["view"]["ask"].is_object());

    rig.t3.failing.lock().unwrap().insert("t3_pending_request".into(), "timed out".into());
    rig.t3.set("waiting", "2026-11-06T10:00:05Z");
    rig.advance(5_000);
    rig.bridge.tick();
    let view = rig.bridge.snapshot()["view"].clone();
    assert!(view["ask"].is_object(), "{view}");
    assert!(view["approval"].is_null(), "not shown as an approval: {view}");
    assert_eq!(rig.bridge.last_status["local:t1"], "waiting", "the row still needs you");
}

#[test]
fn the_game_learns_which_commands_failed_and_which_thread_a_start_opened() {
    let mut rig = Rig::new(26_000_000);
    rig.t3.failing.lock().unwrap().insert("t3_thread_send".into(), "T3 refused the message".into());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [
        { "s": 1, "t": "ui", "o": true },
        { "s": 2, "t": "send", "e": "mac", "id": "t1", "m": "hello" },
        { "s": 3, "t": "new", "e": "mac", "p": "p1", "m": "Build it" },
        { "s": 4, "t": "answer", "id": "t1", "k": "00000000", "a": [1] },
    ] }));
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["out"], json!([
        { "s": 2, "ok": false, "x": "T3 refused the message" },
        { "s": 3, "ok": true, "env": "mac", "id": "new1" },
        { "s": 4, "ok": false, "x": "that question was already answered or has changed" },
    ]));
    assert_eq!(snapshot["view"]["id"], "new1", "the companion opens the new thread");
    assert!(rig.slot(1).contains("out={{s=2,ok=false,"), "{}", rig.slot(1));

    // They stay a minute, then go; a new UI session starts without them.
    rig.advance(61_000);
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["out"].is_null());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 5, "t": "send", "id": "t1", "m": "again" }] }));
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["out"].as_array().unwrap().len(), 1);
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "q": [{ "s": 6, "t": "hello", "o": false }] }));
    assert!(rig.bridge.snapshot()["out"].is_null());
}

#[test]
fn new_thread_starts_in_a_new_worktree_or_the_checkout_and_defaults_as_t3_does() {
    let mut rig = Rig::new(27_000_000);
    rig.t3.thread_modes.lock().unwrap().extend([("local".to_string(), "worktree"), ("mac".to_string(), "local")]);
    let projects = json!([
        { "id": "p1", "title": "app" },
        { "id": "p2", "title": "lib", "defaultThreadEnvMode": "local" },
        { "id": "p3", "title": "tool", "defaultThreadEnvMode": "worktree" },
    ]);
    rig.t3.projects.lock().unwrap().extend([("local".to_string(), projects.clone()), ("mac".to_string(), projects)]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();

    // A project's own mode wins; otherwise its machine's preference sets the default.
    let defaults: Vec<(i64, String, bool)> = rig.bridge.snapshot()["projects"].as_array().unwrap().iter()
        .map(|p| (p["e"].as_i64().unwrap(), str_of(&p["id"]).to_string(), p["w"] == true))
        .collect();
    assert_eq!(defaults, vec![
        (1, "p1".into(), true), (1, "p2".into(), false), (1, "p3".into(), true),
        (2, "p1".into(), false), (2, "p2".into(), false), (2, "p3".into(), true),
    ]);
    // A preference changed in T3 sets the default once the machines are read again.
    rig.t3.thread_modes.lock().unwrap().insert("mac".to_string(), "worktree");
    rig.advance(61_000);
    rig.bridge.tick();
    let mac_app = rig.bridge.snapshot()["projects"].as_array().unwrap().iter().find(|p| p["e"] == 2 && p["id"] == "p1").cloned().unwrap();
    assert_eq!(mac_app["w"], true, "{mac_app}");

    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 2, "t": "new", "e": "mac", "p": "p1", "w": true, "m": "In a worktree" },
        { "s": 3, "t": "new", "e": "mac", "p": "p3", "m": "In the checkout" },
        { "s": 4, "t": "new", "e": "mac", "w": true, "m": "Scratch" },
    ] }));
    rig.bridge.tick();
    let launches = rig.t3.calls_to("t3_thread_launch");
    assert_eq!(launches.len(), 3);
    assert_eq!(launches[0]["workspaceStrategy"], json!({ "type": "worktree", "baseRef": "HEAD" }));
    assert_eq!(launches[0]["projectId"], "p1");
    assert_eq!(launches[0]["environmentId"], "mac");
    // Without "w", the project's checkout, said outright: since T3 Code 0.1.11 a launch
    // that leaves it out gets a new worktree where the project's default is one.
    assert_eq!(launches[1]["workspaceStrategy"], json!({ "type": "root" }), "{}", launches[1]);
    // A scratch thread has no checkout to branch from, and T3 refuses a strategy with one.
    assert!(launches[2]["workspaceStrategy"].is_null() && launches[2]["scratch"] == true, "{}", launches[2]);
    assert_eq!(*rig.t3.worktree_launches.lock().unwrap(), vec!["In a worktree".to_string()]);
}

#[test]
fn a_project_that_isnt_a_git_repository_starts_only_in_its_folder() {
    // As T3 Code 0.1.10 lists them: a repository by its remote, a plain folder (or a
    // repository without a remote) with none.
    let dir = std::env::temp_dir().join(format!("t3wow-norepo-{}", std::process::id()));
    let (plain, local_repo) = (dir.join("plain"), dir.join("local-repo"));
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::create_dir_all(local_repo.join(".git")).unwrap();
    let mut rig = Rig::new(27_200_000);
    rig.t3.thread_modes.lock().unwrap().insert("local".to_string(), "worktree");
    rig.t3.projects.lock().unwrap().insert("local".to_string(), json!([
        { "id": "p1", "title": "app", "workspaceRoot": "/elsewhere/app","repositoryIdentity": { "name": "app" } },
        { "id": "p2", "title": "T3 WoW live tests", "workspaceRoot": plain, "repositoryIdentity": null },
        { "id": "p3", "title": "lib", "workspaceRoot": local_repo, "repositoryIdentity": null, "defaultThreadEnvMode": "worktree" },
    ]));

    // Before the projects are read, a worktree asked for goes to T3, which refuses it: the
    // game hears its words at once, and no thread is made.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "new", "p": "p2", "w": true, "m": "Try it" }] }));
    rig.bridge.tick();
    let refused = outcome(&rig, 1);
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(str_of(&refused["x"]).starts_with("Project \"T3 WoW live tests\" ("), "{refused}");
    assert!(str_of(&refused["x"]).contains("is not a Git repository. No thread was created."), "{refused}");

    rig.advance(61_000);
    rig.bridge.tick();
    // New Thread offers the folder only, by default too, where there's no repository.
    let listed: Vec<(String, bool, bool)> = rig.bridge.snapshot()["projects"].as_array().unwrap().iter()
        .filter(|p| p["e"] == 1)
        .map(|p| (str_of(&p["id"]).to_string(), p["w"] == true, p["nr"] == true))
        .collect();
    assert_eq!(listed, vec![("p1".into(), true, false), ("p2".into(), false, true), ("p3".into(), true, false)]);

    // An older addon's worktree for that project runs in its folder instead.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 2, "t": "new", "p": "p2", "w": true, "m": "In the folder" },
        { "s": 3, "t": "new", "p": "p3", "w": true, "m": "In a worktree" },
    ] }));
    rig.bridge.tick();
    let launches = rig.t3.calls_to("t3_thread_launch");
    assert_eq!(launches.len(), 3);
    assert_eq!(launches[1]["workspaceStrategy"], json!({ "type": "root" }), "{}", launches[1]);
    assert_eq!(launches[2]["workspaceStrategy"]["type"], "worktree");
    assert_eq!(*rig.t3.worktree_launches.lock().unwrap(), vec!["In a worktree".to_string()]);
    assert_eq!(outcome(&rig, 2)["ok"], true);
    assert_eq!(outcome(&rig, 3)["ok"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fresh_sessions_need_t3_code_0_18_on_every_server_a_send_goes_through() {
    for (version, takes) in [
        ("0.1.8", true), ("0.1.9", true), ("0.2.0", true), ("1.0", true), ("v0.1.8", true), ("0.1.8-nightly.3", true),
        ("0.1.7", false), ("0.0.99", false), ("", false), ("dev", false), ("0.1.x", false),
    ] {
        assert_eq!(runs_at_least(version, FRESH_CONTEXT_SINCE), takes, "{version:?}");
    }
}

#[test]
fn a_send_from_the_games_clear_starts_a_fresh_session_where_t3_can() {
    let mut rig = Rig::new(27_500_000);
    rig.t3.versions.lock().unwrap().extend([("local".to_string(), "0.1.8"), ("mac".to_string(), "0.1.7")]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    // The game offers /clear for this server's threads, not for a machine on an older T3.
    let envs = rig.bridge.snapshot()["envs"].clone();
    assert_eq!(envs[0]["fc"], true, "{envs}");
    assert!(envs[1]["fc"].is_null(), "{envs}");

    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 2, "t": "send", "id": "t1", "m": "start over", "fc": true },
        { "s": 3, "t": "send", "id": "t1", "m": "and go on" },
        { "s": 4, "t": "send", "e": "mac", "id": "t1", "m": "start over there", "fc": true },
    ] }));
    rig.bridge.tick();
    let sends = rig.t3.calls_to("t3_thread_send");
    assert_eq!(sends.len(), 2, "the Mac's fresh send reached T3: {sends:?}");
    assert_eq!((&sends[0]["message"], &sends[0]["freshContext"], &sends[0]["mode"]), (&json!("start over"), &json!(true), &json!("auto")));
    assert!(sends[1]["freshContext"].is_null(), "only the armed message starts fresh: {}", sends[1]);
    let out = rig.bridge.snapshot()["out"].clone();
    assert_eq!(out, json!([{ "s": 4, "ok": false, "x": "this T3 can't start a fresh session: update it to use /clear" }]));

    // This server going back to an older T3 takes it away from every machine it reaches.
    rig.t3.versions.lock().unwrap().extend([("local".to_string(), "0.1.7"), ("mac".to_string(), "0.1.8")]);
    rig.advance(61_000);
    rig.bridge.tick();
    let envs = rig.bridge.snapshot()["envs"].clone();
    assert!(envs[0]["fc"].is_null() && envs[1]["fc"].is_null(), "{envs}");
}

#[test]
fn a_new_thread_gets_t3s_generated_title_where_every_t3_on_the_way_takes_it() {
    let mut rig = Rig::new(27_600_000);
    rig.t3.versions.lock().unwrap().extend([("local".to_string(), "0.1.12"), ("mac".to_string(), "0.1.11")]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();

    let message = "Make the bridge's poll skip a machine that stopped answering for a minute
and say so";
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 2, "t": "new", "e": "mac", "p": "p1", "m": "Over there" },
        { "s": 3, "t": "new", "p": "p1", "m": "  " },
        { "s": 4, "t": "new", "p": "p1", "m": message },
    ] }));
    rig.bridge.tick();
    // The Mac's older T3 would refuse an input it doesn't know: its launch goes without one.
    let launches = rig.t3.calls_to("t3_thread_launch");
    assert_eq!(launches.len(), 3);
    assert!(launches[0]["generateTitle"].is_null(), "{}", launches[0]);
    assert_eq!(outcome(&rig, 2)["ok"], true, "{}", outcome(&rig, 2));
    // T3 refuses to generate a title from no words.
    assert!(launches[1]["generateTitle"].is_null(), "{}", launches[1]);
    assert_eq!(outcome(&rig, 3)["ok"], true, "{}", outcome(&rig, 3));
    let launches = &launches[1..];
    // The message's first line, cut to 60, is the seed T3 shows until its own title comes.
    let seed = "Make the bridge's poll skip a machine that stopped answering";
    assert_eq!((&launches[1]["generateTitle"], &launches[1]["title"]), (&json!(true), &json!(seed)), "{}", launches[1]);
    assert_eq!(outcome(&rig, 4), json!({ "s": 4, "ok": true, "env": "local", "id": "new1" }));
    let listed = |rig: &Rig| rig.bridge.snapshot()["threads"].as_array().unwrap().iter().find(|t| t["id"] == "new1").map(|t| t["t"].clone());
    assert_eq!(listed(&rig), Some(json!(seed)));

    // The generated title replaces it in the list; the game stays on the thread it started.
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(listed(&rig), Some(json!("Generated Title")));
    assert_eq!(rig.bridge.snapshot()["view"]["id"], "new1");
    assert!(!marked_agent_made(&rig, "new1"), "a thread started from the game is still yours");

    // This server on an older T3 refuses it for every machine.
    rig.t3.versions.lock().unwrap().extend([("local".to_string(), "0.1.11"), ("mac".to_string(), "0.1.12")]);
    rig.advance(61_000);
    rig.bridge.tick();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [
        { "s": 5, "t": "new", "p": "p1", "m": "Here" },
        { "s": 6, "t": "new", "e": "mac", "p": "p1", "m": "There" },
    ] }));
    rig.bridge.tick();
    let launches = rig.t3.calls_to("t3_thread_launch");
    assert!(launches[3..].iter().all(|l| l["generateTitle"].is_null()), "{launches:?}");
    assert_eq!((outcome(&rig, 5)["ok"].clone(), outcome(&rig, 6)["ok"].clone()), (json!(true), json!(true)));
}

#[test]
fn an_older_t3_code_on_this_server_is_said_in_the_tray_and_the_game() {
    let mut rig = Rig::new(27_500_000);
    // A linked machine on an older T3 isn't what the companion talks to: only this server counts.
    rig.t3.versions.lock().unwrap().extend([("local".to_string(), "0.1.8"), ("mac".to_string(), "0.1.7")]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    let older = rig.bridge.status().older_t3.expect("T3 Code 0.1.8 is older than this release is made for");
    assert_eq!(older.running, "0.1.8");
    assert_eq!(rig.bridge.snapshot()["t3u"], json!(older.line()));
    assert_eq!(rig.bridge.snapshot()["t3s"], json!(format!("Update T3 Code to {}", crate::made_for::T3_CODE)));

    // Updated to the T3 Code it's made for: nothing more to say.
    rig.t3.versions.lock().unwrap().insert("local".to_string(), crate::made_for::T3_CODE);
    rig.advance(61_000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.status().older_t3, None);
    assert!(rig.bridge.snapshot()["t3u"].is_null());
    assert!(rig.bridge.snapshot()["t3s"].is_null());

    // Another T3's sign-in forgets what the previous one ran.
    rig.t3.versions.lock().unwrap().insert("local".to_string(), "0.1.8");
    rig.advance(61_000);
    rig.bridge.tick();
    assert!(rig.bridge.status().older_t3.is_some());
    rig.bridge.sign_out();
    assert_eq!(rig.bridge.status().older_t3, None);
}

/// Every command kind the window sends, one frame's worth (the answer names the question
/// the fake T3 asks, so it reaches T3 when allowed).
fn every_kind(rig: &mut Rig, u: &str) -> Vec<(u64, &'static str)> {
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        threads[0]["status"] = json!("waiting");
        threads[0]["pendingRequestCount"] = json!(1);
    }
    rig.bridge.view = Some(View { env: "local".into(), id: "t1".into(), depth: 1 });
    rig.bridge.tick();
    let token = rig.bridge.snapshot()["view"]["ask"]["k"].clone();
    let kinds = [
        ("hello", json!({})),
        ("ui", json!({ "o": true })),
        ("open", json!({ "id": "t1" })),
        ("more", json!({})),
        ("list", json!({ "g": "settled" })),
        ("refresh", json!({})),
        ("probe", json!({})),
        ("t3", json!({ "id": "t1" })),
        ("send", json!({ "id": "t1", "m": "go" })),
        ("new", json!({ "p": "p1", "m": "Build it" })),
        ("settle", json!({ "id": "t1" })),
        ("unsettle", json!({ "id": "t1" })),
        ("stop", json!({ "id": "t1" })),
        ("answer", json!({ "id": "t1", "k": token, "a": [1, [2]] })),
    ];
    let q: Vec<Value> = kinds
        .iter()
        .enumerate()
        .map(|(i, (t, extra))| with_args(json!({ "s": i as u64 + 1, "t": t }), extra.as_object().unwrap()))
        .collect();
    rig.frame(json!({ "k": "c1", "u": u, "n": 0, "l": 1, "q": q }));
    rig.bridge.tick();
    kinds.iter().enumerate().map(|(i, (t, _))| (i as u64 + 1, *t)).collect()
}

/// The kinds whose outcome says the tray setting blocked them.
fn blocked(rig: &Rig, sent: &[(u64, &'static str)]) -> Vec<&'static str> {
    let out = rig.bridge.snapshot()["out"].as_array().cloned().unwrap_or_default();
    sent.iter()
        .filter(|(s, _)| out.iter().any(|o| o["s"] == *s && o["ok"] == false && str_of(&o["x"]).contains("Commands from the game")))
        .map(|(_, t)| *t)
        .collect()
}

#[test]
fn t3s_scratch_project_is_told_by_its_folder_or_icon_and_not_by_its_title() {
    let scratch = |root: &str| json!({ "title": "No project", "workspaceRoot": root, "repositoryIdentity": null });
    assert!(is_scratch_project(&scratch("C:\\Users\\me\\.t3\\scratch")));
    assert!(is_scratch_project(&scratch("/home/me/.t3/scratch/")));
    assert!(is_scratch_project(&json!({ "workspaceRoot": "D:\\elsewhere", "projectIcon": { "name": "message-square-dashed" } })), "a T3 home moved elsewhere");
    assert!(!is_scratch_project(&scratch("C:\\dev\\no-project")), "your own project may have that title");
    assert!(!is_scratch_project(&json!({ "workspaceRoot": "/repo/.t3/scratch", "repositoryIdentity": { "name": "x" } })), "a repository isn't T3's scratch");
}

#[test]
fn new_thread_isnt_offered_t3s_scratch_project_but_its_threads_keep_the_name() {
    let mut rig = Rig::new(32_000_000);
    rig.t3.projects.lock().unwrap().insert("local".to_string(), json!([
        { "id": "p1", "title": "app", "repositoryIdentity": { "name": "app" } },
        { "id": "s1", "title": "No project", "workspaceRoot": "C:\\Users\\me\\.t3\\scratch", "repositoryIdentity": null },
    ]));
    *rig.t3.threads.lock().unwrap() = vec![json!({ "threadId": "t9", "projectId": "s1", "title": "Quick question", "status": "completed", "updatedAt": "2026-11-06T10:00:00Z" })];
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    let ids: Vec<&str> = snapshot["projects"].as_array().unwrap().iter().map(|p| str_of(&p["id"])).collect();
    assert!(!ids.is_empty() && !ids.contains(&"s1"), "{}", snapshot["projects"]);
    let row = snapshot["threads"].as_array().unwrap().iter().find(|t| t["id"] == "t9").expect("the thread is listed");
    assert_eq!(row["p"], "No project", "{row}");
}

#[test]
fn a_working_thread_says_when_its_run_started_from_one_read_per_run() {
    let mut rig = Rig::new(33_000_000);
    *rig.t3.threads.lock().unwrap() = vec![json!({ "threadId": "t9", "projectId": "p1", "title": "Busy", "status": "running", "latestRunId": "r1", "updatedAt": "2026-11-06T10:00:00Z" })];
    *rig.t3.runs.lock().unwrap() = json!([{ "runId": "r1", "startedAt": "2026-11-06T09:58:00.000Z" }]);
    let started = |rig: &Rig| rig.bridge.snapshot()["threads"].as_array().unwrap().iter().find(|t| t["id"] == "t9").unwrap()["st"].clone();
    let reads = |rig: &Rig| rig.t3.calls_to("t3_thread_read").iter().filter(|a| a["runLimit"] == 1).count();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    assert_eq!(started(&rig), iso_seconds("2026-11-06T09:58:00.000Z"));
    let once = reads(&rig);
    assert!(once >= 1, "read for the run");
    rig.advance(61_000);
    rig.bridge.tick();
    assert_eq!(reads(&rig), once, "the same run isn't read again");

    // Another run of the thread is another start.
    rig.t3.threads.lock().unwrap()[0]["latestRunId"] = json!("r2");
    *rig.t3.runs.lock().unwrap() = json!([{ "runId": "r2", "startedAt": "2026-11-06T10:30:00.000Z" }]);
    rig.advance(61_000);
    rig.bridge.tick();
    assert_eq!(started(&rig), iso_seconds("2026-11-06T10:30:00.000Z"));
}

#[test]
fn a_row_ages_from_its_last_run_or_when_it_was_settled_as_in_t3() {
    let mut rig = Rig::new(34_000_000);
    // Touched long after its last run ended (a sweep, a pull request linked): T3 0.1.8 ages
    // the row from the run, not from updatedAt.
    *rig.t3.threads.lock().unwrap() = vec![
        json!({ "threadId": "t1", "projectId": "p1", "title": "Replied", "status": "completed", "latestRunId": "r1", "updatedAt": "2026-11-06T10:57:00.000Z" }),
        json!({ "threadId": "t2", "projectId": "p1", "title": "Settled", "status": "completed", "latestRunId": "r1", "settled": true, "settledAt": "2026-11-06T08:00:00.000Z", "updatedAt": "2026-11-06T10:58:00.000Z" }),
        json!({ "threadId": "t3", "projectId": "p1", "title": "No run", "status": "idle", "updatedAt": "2026-11-06T09:00:00.000Z" }),
    ];
    *rig.t3.runs.lock().unwrap() = json!([{ "runId": "r1", "requestedAt": "2026-11-06T04:06:16.064Z", "startedAt": "2026-11-06T04:06:16.089Z", "completedAt": "2026-11-06T04:07:43.686Z" }]);
    let age = |rig: &Rig, id: &str| {
        let snapshot = rig.bridge.snapshot();
        let row = snapshot["threads"].as_array().unwrap().iter().find(|t| t["id"] == id).unwrap().clone();
        row["la"].as_i64().unwrap_or_else(|| row["at"].as_i64().unwrap())
    };
    let reads = |rig: &Rig| rig.t3.calls_to("t3_thread_read").iter().filter(|a| a["threadId"] == "t1" && a["runLimit"] == 1 && a["environmentId"].is_null()).count();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    assert_eq!(age(&rig, "t1"), iso_seconds("2026-11-06T04:07:43.686Z"), "the newest time of its latest run");
    assert_eq!(age(&rig, "t2"), iso_seconds("2026-11-06T08:00:00.000Z"), "when it was settled");
    assert_eq!(age(&rig, "t3"), iso_seconds("2026-11-06T09:00:00.000Z"), "no run: updatedAt");
    let once = reads(&rig);
    assert_eq!(once, 1, "read once");
    rig.advance(61_000);
    rig.bridge.tick();
    assert_eq!(reads(&rig), once, "not read again while the thread is unchanged");

    // Another run ended: the thread moved, so it's read again.
    rig.t3.threads.lock().unwrap()[0]["updatedAt"] = json!("2026-11-06T11:30:05.000Z");
    *rig.t3.runs.lock().unwrap() = json!([{ "runId": "r2", "requestedAt": "2026-11-06T11:20:00.000Z", "startedAt": "2026-11-06T11:20:01.000Z", "completedAt": "2026-11-06T11:30:00.000Z" }]);
    rig.advance(61_000);
    rig.bridge.tick();
    assert_eq!(age(&rig, "t1"), iso_seconds("2026-11-06T11:30:00.000Z"));
}

#[test]
fn a_time_is_written_as_t3_writes_them() {
    assert_eq!(iso_from_seconds(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(iso_from_seconds(1_709_210_096), "2024-02-29T12:34:56.000Z", "a leap day");
    for seconds in [951_782_399, 1_735_689_599, 1_735_689_600, 1_794_700_000] {
        assert_eq!(iso_seconds(&iso_from_seconds(seconds)), seconds);
    }
}

#[test]
fn snooze_asks_t3_for_a_time_and_wake_undoes_it() {
    let mut rig = Rig::new(30_000_000);
    let q = json!([
        { "s": 1, "t": "snooze", "e": "local", "id": "t1", "mn": 240 },
        { "s": 2, "t": "unsnooze", "e": "local", "id": "t1" },
        { "s": 3, "t": "snooze", "e": "local", "id": "t1" },
        { "s": 4, "t": "snooze", "e": "local", "id": "t1", "mn": 0 },
    ]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": q }));
    let now = rig.bridge.now_seconds();
    rig.bridge.tick();
    let calls = rig.t3.calls_to("t3_thread_organize");
    assert_eq!(calls.len(), 2, "a snooze with no length doesn't reach T3: {calls:?}");
    assert_eq!(calls[0]["action"], "snooze");
    assert_eq!(calls[0]["threadId"], "t1");
    let until = iso_seconds(str_of(&calls[0]["snoozedUntil"]));
    assert!((now + 240 * 60..=now + 240 * 60 + 5).contains(&until), "{calls:?}");
    assert_eq!(calls[1]["action"], "unsnooze");
    assert!(calls[1]["snoozedUntil"].is_null());

    // The tray's Read-only stops both.
    let mut rig = Rig::new(31_000_000);
    rig.bridge.set_trust(Trust::ReadOnly);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [
        { "s": 1, "t": "snooze", "e": "local", "id": "t1", "mn": 60 },
        { "s": 2, "t": "unsnooze", "e": "local", "id": "t1" },
    ] }));
    rig.bridge.tick();
    assert!(rig.t3.calls_to("t3_thread_organize").is_empty());
}

/// Epoch seconds of a local time in November 2026 on a clock five hours behind UTC.
fn eastern(day: i64, hour: i64, minute: i64) -> i64 {
    days_from_civil(2026, 11, day) * 86_400 + hour * 3600 + minute * 60 + 5 * 3600
}

/// A rig at Tuesday 2026-11-10, 14:30 on that clock.
fn rig_on_tuesday_afternoon() -> Rig {
    let mut rig = Rig::new(eastern(10, 14, 30) * 1000);
    rig.bridge.zone = Box::new(|_| -5 * 3600);
    rig
}

#[test]
fn a_typed_snooze_is_read_on_this_pcs_clock_and_one_it_cant_read_goes_back_to_the_game() {
    let mut rig = rig_on_tuesday_afternoon();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [
        { "s": 1, "t": "snooze", "e": "local", "id": "t1", "at": "fri 3pm" },
        { "s": 2, "t": "snooze", "e": "local", "id": "t1", "at": "soon" },
        { "s": 3, "t": "snooze", "e": "local", "id": "t1", "at": "today 1pm" },
        { "s": 4, "t": "snooze", "e": "local", "id": "t1", "at": "400d" },
        { "s": 5, "t": "snooze", "e": "local", "id": "t1", "k": "at:today:18:00" },
        { "s": 6, "t": "snooze", "e": "local", "id": "t1", "k": "at:today:09:00" },
        { "s": 7, "t": "snooze", "e": "local", "id": "t1", "k": "after:90" },
    ] }));
    rig.bridge.tick();
    let calls = rig.t3.calls_to("t3_thread_organize");
    let until: Vec<i64> = calls.iter().map(|c| iso_seconds(str_of(&c["snoozedUntil"]))).collect();
    assert_eq!(until, vec![eastern(13, 15, 0), eastern(10, 18, 0), eastern(10, 16, 0)], "{calls:?}");
    assert!(calls.iter().all(|c| c["action"] == "snooze" && c["threadId"] == "t1"));
    let snapshot = rig.bridge.snapshot();
    let out = |s: i64| snapshot["out"].as_array().unwrap().iter().find(|o| o["s"] == s).cloned().unwrap_or_else(|| panic!("no outcome for {s}: {snapshot}"));
    for s in [1, 5, 7] {
        assert_eq!(out(s)["ok"], true, "{}", out(s));
    }
    let refused = |s: i64| {
        assert_eq!(out(s)["ok"], false);
        str_of(&out(s)["x"]).to_string()
    };
    assert!(refused(2).starts_with("couldn't read \"soon\" as a time: try 45m"), "{}", refused(2));
    assert!(refused(3).contains("already passed"), "{}", refused(3));
    assert!(refused(4).contains("more than a year away"), "{}", refused(4));
    assert_eq!(refused(6), "that snooze time has passed: pick another");
    // The newest notes: the bottom line says when each snooze ends.
    assert!(snapshot["notes"].to_string().contains("Snoozed until 6:00 PM."), "{}", snapshot["notes"]);
    assert!(snapshot["notes"].to_string().contains("is more than a year away"), "{}", snapshot["notes"]);
}

#[test]
fn snooze_indefinitely_asks_t3_for_its_wake_in_9999_and_the_thread_stays_snoozed() {
    assert_eq!(iso_from_seconds(crate::snooze::INDEFINITE_UNTIL), "9999-12-31T23:59:59.000Z", "T3's INDEFINITE_SNOOZE_UNTIL");
    let mut rig = rig_on_tuesday_afternoon();
    rig.t3.threads.lock().unwrap().push(json!({ "threadId": "t2", "projectId": "p1", "title": "Later", "status": "completed", "settled": false, "updatedAt": "2026-11-06T10:00:00Z" }));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [
        { "s": 1, "t": "ui", "o": true },
        { "s": 2, "t": "snooze", "e": "local", "id": "t1", "k": "indefinite" },
        { "s": 3, "t": "snooze", "e": "local", "id": "t2", "k": "after:60" },
    ] }));
    rig.bridge.tick();
    let calls = rig.t3.calls_to("t3_thread_organize");
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0], json!({ "action": "snooze", "threadId": "t1", "snoozedUntil": "9999-12-31T23:59:59.000Z", "environmentId": "local" }));
    let snapshot = rig.bridge.snapshot();
    let outcome = snapshot["out"].as_array().unwrap().iter().find(|o| o["s"] == 2).cloned().unwrap_or_else(|| panic!("no outcome: {snapshot}"));
    assert_eq!(outcome["ok"], true, "{outcome}");
    assert!(snapshot["notes"].to_string().contains("Snoozed indefinitely."), "{}", snapshot["notes"]);
    // A year on, past the longest snooze the game may type, it is still snoozed; the hour's
    // snooze beside it has ended.
    let snoozed = |rig: &Rig, id: &str| rig.bridge.snapshot()["threads"].as_array().unwrap().iter().find(|t| t["id"] == id).unwrap()["sn"] == true;
    rig.advance(61_000);
    rig.bridge.tick();
    assert!(snoozed(&rig, "t1") && snoozed(&rig, "t2"), "{}", rig.bridge.snapshot()["threads"]);
    rig.advance(400 * 86_400_000);
    rig.bridge.tick();
    assert!(snoozed(&rig, "t1") && !snoozed(&rig, "t2"), "{}", rig.bridge.snapshot()["threads"]);
}

#[test]
fn the_game_offers_t3s_snooze_presets_when_this_pc_can_read_them() {
    let presets = |settings: Option<Value>| {
        let mut rig = rig_on_tuesday_afternoon();
        if let Some(settings) = settings {
            let file = std::env::temp_dir().join(format!("t3wow-snooze-{}-{}.json", std::process::id(), hash_of(&settings)));
            std::fs::write(&file, settings.to_string()).unwrap();
            rig.bridge.set_t3_settings(Some(file));
        }
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
        rig.bridge.tick();
        rig.bridge.snapshot()["snz"].clone()
    };
    // A T3 whose settings aren't on this PC: the four the game always offered.
    let keys: Vec<Value> = presets(None).as_array().unwrap().iter().map(|c| c["k"].clone()).collect();
    assert_eq!(keys, vec!["after:60", "after:240", "after:1440", "after:10080", "indefinite"]);
    // This PC's T3, its presets as they came: T3's defaults, labelled as in its menu.
    assert_eq!(presets(Some(json!({ "defaultAutoPull": true }))), json!([
        { "k": "after:60", "l": "In 1 hour" },
        { "k": "after:180", "l": "In 3 hours" },
        { "k": "at:today:18:00", "l": "This evening", "w": "6:00 PM" },
        { "k": "at:tomorrow:09:00", "l": "Tomorrow", "w": "9:00 AM" },
        { "k": "at:monday:09:00", "l": "Next week", "w": "Mon 9:00 AM" },
        { "k": "indefinite", "l": "Indefinitely" },
    ]));
    // Changed in T3's Settings > Snooze options.
    let changed = json!({ "snoozePresets": [{ "kind": "at", "day": "friday", "time": "15:00" }, { "kind": "after", "minutes": 45 }] });
    assert_eq!(presets(Some(changed)), json!([
        { "k": "after:45", "l": "In 45 minutes" },
        { "k": "at:friday:15:00", "l": "Friday", "w": "3:00 PM" },
        { "k": "indefinite", "l": "Indefinitely" },
    ]));
}

#[test]
fn the_tray_setting_decides_which_commands_from_the_game_reach_t3() {
    let changes = ["t3_thread_send", "t3_thread_launch", "t3_thread_organize", "t3_thread_interrupt"];
    let count = |rig: &Rig| -> usize { changes.iter().map(|tool| rig.t3.calls_to(tool).len()).sum() };
    let answers = |rig: &Rig| rig.t3.calls_to("t3_pending_request").iter().filter(|a| a["action"] == "respond").count();

    // Full: nothing is blocked, and every change reaches T3.
    let mut rig = Rig::new(27_000_000);
    let sent = every_kind(&mut rig, "ui1");
    assert!(blocked(&rig, &sent).is_empty());
    assert_eq!(count(&rig), 5, "send, new, settle, unsettle and stop");
    assert_eq!(answers(&rig), 1);
    assert_eq!(rig.opened(), vec!["t3code://threads/local/t1"], "t3 brings T3 to the front");
    assert!(rig.bridge.snapshot()["trust"].is_null(), "Full isn't named");

    // No new threads: only the start is refused; it comes back as a failure, and is acked.
    let mut rig = Rig::new(28_000_000);
    rig.bridge.set_trust(Trust::NoNewThreads);
    let sent = every_kind(&mut rig, "ui1");
    assert_eq!(blocked(&rig, &sent), vec!["new"]);
    assert!(rig.t3.calls_to("t3_thread_launch").is_empty());
    assert_eq!(count(&rig), 4);
    assert_eq!(rig.opened(), vec!["t3code://threads/local/t1"], "t3 brings T3 to the front");
    assert_eq!(answers(&rig), 1);
    assert_eq!(rig.bridge.snapshot()["ack"], 14);
    assert_eq!(rig.bridge.snapshot()["trust"], "nonew");
    assert!(rig.slot(1).contains("trust=\"nonew\""), "{}", rig.slot(1));

    // Read-only: nothing that changes T3 gets through; looking still works.
    let mut rig = Rig::new(29_000_000);
    rig.bridge.set_trust(Trust::ReadOnly);
    let sent = every_kind(&mut rig, "ui1");
    assert_eq!(blocked(&rig, &sent), vec!["send", "new", "settle", "unsettle", "stop", "answer"]);
    assert_eq!(count(&rig), 0);
    assert_eq!(answers(&rig), 0);
    assert_eq!(rig.opened(), vec!["t3code://threads/local/t1"], "t3 still brings T3 to the front");
    assert_eq!(rig.bridge.snapshot()["view"]["id"], "t1", "open still opens");
    assert!(rig.bridge.window_open, "ui still says the window is open");
    assert_eq!(rig.bridge.snapshot()["ack"], 14);
    assert_eq!(rig.bridge.snapshot()["trust"], "readonly");

    // Back to Full, at once: the next command runs.
    rig.bridge.set_trust(Trust::Full);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 15, "t": "send", "id": "t1", "m": "now" }] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 1);
    assert!(rig.bridge.snapshot()["trust"].is_null());
}

/// A strip that shows but doesn't read (the game drew it at another size, say) used to leave
/// the game saying only that the companion isn't answering, and the log saying nothing.
#[test]
fn a_strip_that_shows_but_doesnt_read_is_said_once_after_a_while() {
    let mut rig = Rig::new(29_400_000);
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&lines);
    rig.bridge.log = Box::new(move |line| sink.lock().unwrap().push(line.to_string()));
    let said = |lines: &Arc<Mutex<Vec<String>>>| lines.lock().unwrap().iter().filter(|l| l.contains("strip")).cloned().collect::<Vec<_>>();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [] }));
    let mut damaged = crate::codec::encode_signed_frame(2, &json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 1, "t": "send", "id": "t1", "m": "hi" }] }).to_string(), TEST_KEY);
    let last = damaged.len() - 30;
    damaged[last] = (damaged[last] + 1) % 8;
    let at = *rig.clock.lock().unwrap();
    rig.bridge.on_capture(CaptureMessage::Strip(damaged.clone(), at));
    rig.advance(9_000);
    rig.bridge.tick();
    assert!(said(&lines).is_empty(), "a moment's misread isn't news");
    assert!(rig.bridge.snapshot()["unr"].is_null());
    rig.advance(1_000);
    rig.bridge.tick();
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(said(&lines), vec!["The game's strip shows but hasn't read as a frame for 10 s (bad checksum): commands from the game can't come through"]);
    assert_eq!(rig.bridge.snapshot()["unr"], "bad checksum", "the window says why");
    assert!(rig.slot(rig.bridge.link.slot - 1).contains("unr=\"bad checksum\""), "{}", rig.slot(rig.bridge.link.slot - 1));
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 0);

    // It reads again: said, and the window stops saying it.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 1, "t": "send", "id": "t1", "m": "hi" }] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 1);
    assert_eq!(said(&lines).last().map(String::as_str), Some("The game's strip reads again"));
    assert!(rig.bridge.snapshot()["unr"].is_null());

    // A misread strip that then hides had nothing more to say: no news after it.
    let at = *rig.clock.lock().unwrap();
    rig.bridge.on_capture(CaptureMessage::Strip(damaged, at));
    rig.bridge.on_capture(CaptureMessage::NoStrip);
    rig.advance(20_000);
    rig.bridge.tick();
    assert_eq!(said(&lines).len(), 2);
}

#[test]
fn a_frame_not_signed_with_the_addons_key_can_only_read() {
    let changes = ["t3_thread_send", "t3_thread_launch", "t3_thread_organize", "t3_thread_interrupt"];
    let count = |rig: &Rig| -> usize { changes.iter().map(|tool| rig.t3.calls_to(tool).len()).sum() };
    let refused = |rig: &Rig, sent: &[(u64, &'static str)]| -> Vec<&'static str> {
        let out = rig.bridge.snapshot()["out"].as_array().cloned().unwrap_or_default();
        sent.iter().filter(|(s, _)| out.iter().any(|o| o["s"] == *s && o["ok"] == false && o["x"] == UNSIGNED_REASON)).map(|(_, t)| *t).collect()
    };
    // Another addon's strip (or T3 WoW in a game started before the key existed), with the
    // tray at Full: everything that changes T3 is refused, looking still works.
    for signer in [None, Some(&[0x11u8; 32][..])] {
        let mut rig = Rig::new(29_500_000);
        rig.signer = signer;
        let sent = every_kind(&mut rig, "ui1");
        assert_eq!(refused(&rig, &sent), vec!["send", "new", "settle", "unsettle", "stop", "answer"], "signed with {signer:?}");
        assert_eq!(count(&rig), 0);
        assert!(rig.t3.calls_to("t3_pending_request").iter().all(|a| a["action"] != "respond"), "no answer goes out");
        assert_eq!(rig.opened(), vec!["t3code://threads/local/t1"], "t3 still brings T3 to the front");
        assert_eq!(rig.bridge.snapshot()["view"]["id"], "t1", "open still opens");
        assert_eq!(rig.bridge.snapshot()["ack"], 14, "refused commands are acked like any other");
        assert_eq!(rig.bridge.snapshot()["uns"], 1, "the window is told to restart WoW");
        assert!(rig.slot(1).contains("uns=1"), "{}", rig.slot(1));

        // Signed again (WoW restarted with the key): the next command runs, and the window hears it.
        rig.signer = Some(TEST_KEY);
        rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "q": [{ "s": 1, "t": "send", "id": "t1", "m": "now" }] }));
        rig.bridge.tick();
        assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 1);
        assert!(rig.bridge.snapshot()["uns"].is_null());
    }

    // A companion without a key (config.json couldn't be read or saved) has nothing to check
    // against: even T3 WoW's own frames only read, rather than every frame passing.
    let mut rig = Rig::new(29_550_000);
    rig.bridge.set_game_key(None);
    let sent = every_kind(&mut rig, "ui1");
    assert_eq!(refused(&rig, &sent), vec!["send", "new", "settle", "unsettle", "stop", "answer"]);
    assert_eq!(count(&rig), 0);
}

#[test]
fn a_long_command_with_a_part_that_isnt_signed_can_only_read() {
    let mut rig = Rig::new(29_600_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "hello" }] }));
    rig.bridge.tick();
    let command = json!({ "s": 2, "t": "send", "id": "t1", "m": "x".repeat(4000) });
    let parts = cut(&command, 2500);
    assert_eq!(parts.len(), 2);
    send_parts(&mut rig, part_frame(1, 2, 2, false, "ui1", &parts[0]));
    // The second part as another addon would draw it, unsigned.
    let header = json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "p": 1, "pt": { "i": 2, "n": 2, "s": 2 } });
    send_parts(&mut rig, crate::codec::encode_part_frame(2, &header.to_string(), &parts[1]));
    rig.bridge.tick();
    assert!(rig.t3.calls_to("t3_thread_send").is_empty());
    assert_eq!(outcome(&rig, 2), json!({ "s": 2, "ok": false, "x": UNSIGNED_REASON }));
}

#[test]
fn the_game_learns_which_addon_version_is_on_disk() {
    // Unknown (no toc to read): left out, as an older companion does.
    let mut rig = Rig::new(30_000_000);
    assert!(rig.bridge.snapshot().get("av").is_none());

    // Known: in every update, so the game can tell it loaded older files.
    rig.written.lock().unwrap().addon_version = Some("0.6.0".into());
    assert_eq!(rig.bridge.snapshot()["av"], "0.6.0");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    assert!(rig.slot(1).contains("av=\"0.6.0\""), "{}", rig.slot(1));

    // A change on disk (a reinstall, a CurseForge update) is urgent: it goes out even with
    // the window closed and nothing else new.
    rig.written.lock().unwrap().addon_version = Some("0.7.0".into());
    rig.advance(2_000);
    rig.bridge.tick();
    assert!(rig.slot(2).contains("av=\"0.7.0\""), "{}", rig.slot(2));
}

#[test]
fn the_game_learns_the_companion_version() {
    // In every update, so the game can tell the companion is older than the addon.
    let mut rig = Rig::new(30_000_000);
    assert_eq!(rig.bridge.snapshot()["cv"], crate::updater::current_version());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": false }] }));
    rig.bridge.tick();
    assert!(rig.slot(1).contains(&format!("cv=\"{}\"", crate::updater::current_version())), "{}", rig.slot(1));
}

/// `n` settled threads, newest first.
fn settled_threads(n: usize) -> Vec<Value> {
    (0..n)
        .map(|i| json!({ "threadId": format!("s{i}"), "projectId": "p1", "title": format!("Done {i}"), "status": "completed", "settled": true, "updatedAt": "2026-11-05T10:00:00Z" }))
        .collect()
}

fn settled_shown(rig: &Rig) -> usize {
    rig.bridge.snapshot()["threads"].as_array().unwrap().iter().filter(|t| t["set"] == true).count()
}

/// The settled lists asked for since `from`: (cursor, limit) of each.
fn settled_pages(rig: &Rig, from: usize) -> Vec<(Option<u64>, u64)> {
    rig.t3.calls_to("t3_thread_list")[from..].iter().filter(|a| a["settled"] == true).map(|a| (a["cursor"].as_u64(), a["limit"].as_u64().unwrap())).collect()
}

#[test]
fn show_more_lists_more_of_a_group_up_to_its_cap_for_the_ui_session() {
    let mut rig = Rig::new(30_000_000);
    *rig.t3.links.lock().unwrap() = json!([]);
    *rig.t3.settled.lock().unwrap() = settled_threads(150);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    assert_eq!(settled_shown(&rig), 25);
    assert_eq!(rig.bridge.snapshot()["settledTotal"], 150);
    assert_eq!(rig.bridge.snapshot()["more"], json!({ "settled": true }), "only the settled list has more");

    // Each Show more doubles what the next poll lists.
    let mut s = 1;
    let mut show_more = |rig: &mut Rig| -> Vec<(Option<u64>, u64)> {
        s += 1;
        let from = rig.t3.calls_to("t3_thread_list").len();
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": s, "t": "list", "g": "settled" }] }));
        rig.bridge.tick();
        settled_pages(rig, from)
    };
    assert_eq!(show_more(&mut rig), vec![(None, 50)]);
    assert_eq!(settled_shown(&rig), 50);
    assert_eq!(show_more(&mut rig), vec![(None, 100)]);
    assert_eq!(settled_shown(&rig), 100);
    // Past T3's page of 100, the list takes a request per page, one step each.
    assert_eq!(show_more(&mut rig), vec![(None, 100), (Some(100), 100)]);
    assert_eq!(settled_shown(&rig), 150);
    assert!(rig.bridge.snapshot()["more"].is_null(), "every settled thread is listed");

    // At the cap, more settled threads don't offer Show more: it couldn't list them.
    rig.t3.settled.lock().unwrap().extend(settled_threads(250).into_iter().skip(150));
    rig.advance(5000);
    rig.bridge.tick();
    assert_eq!(settled_shown(&rig), 200);
    assert_eq!(rig.bridge.snapshot()["settledTotal"], 250);
    assert!(rig.bridge.snapshot()["more"].is_null());
    assert_eq!(show_more(&mut rig), vec![(None, 100), (Some(100), 100)], "the cap holds");

    // A new UI session (a /reload) starts from the first page again.
    rig.advance(2000);
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "q": [{ "s": 10, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    assert_eq!(settled_shown(&rig), 25);
    assert_eq!(rig.bridge.snapshot()["more"], json!({ "settled": true }));
    assert!(rig.slot(rig.bridge.link.slot - 1).contains("more={settled=true}"), "{}", rig.slot(rig.bridge.link.slot - 1));
}

#[test]
fn every_stop_tells_the_game_how_it_went_and_stopping_ends_once_the_run_has() {
    let mut rig = Rig::new(31_000_000);
    *rig.t3.links.lock().unwrap() = json!([]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    let last_note = |rig: &Rig| str_of(&rig.bridge.snapshot()["notes"].as_array().unwrap().last().unwrap()["x"]).to_string();
    let outcome = |rig: &Rig, s: u64| rig.bridge.snapshot()["out"].as_array().into_iter().flatten().find(|o| o["s"] == s).cloned();
    let poll = |rig: &mut Rig| {
        rig.advance(5_000);
        for _ in 0..10 {
            rig.bridge.tick();
        }
    };

    // Running: T3 takes the interrupt, and the game hears so.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 2, "t": "stop", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 2), Some(json!({ "s": 2, "ok": true, "st": "stopping" })));
    assert_eq!(last_note(&rig), "Stopping.");
    // Still winding down: still stopping.
    poll(&mut rig);
    assert_eq!(last_note(&rig), "Stopping.");
    // The run ended: the note says so, instead of "Stopping." until it ages out.
    rig.t3.set("interrupted", "2026-11-06T10:05:00Z");
    poll(&mut rig);
    assert_eq!(last_note(&rig), "Stopped.");
    // Later lists don't say it again.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 3, "t": "refresh" }] }));
    poll(&mut rig);
    assert_eq!(rig.bridge.snapshot()["notes"].as_array().unwrap().iter().filter(|n| n["x"] == "Stopped.").count(), 1);

    // Already stopped: nothing to interrupt, and the game hears that rather than "Stopping.".
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 4, "t": "stop", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 4), Some(json!({ "s": 4, "ok": true, "st": "idle" })));
    assert_eq!(last_note(&rig), "Nothing to stop: the run had already ended.");
    rig.t3.set("idle", "2026-11-06T10:06:00Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 5, "t": "stop", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 5), Some(json!({ "s": 5, "ok": true, "st": "idle" })));

    // Refused (or failed, or timed out): a failure with T3's reason, like any command.
    rig.t3.set("running", "2026-11-06T10:07:00Z");
    rig.t3.failing.lock().unwrap().insert("t3_thread_interrupt".into(), "thread_not_interruptible: it runs elsewhere".into());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 6, "t": "stop", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 6), Some(json!({ "s": 6, "ok": false, "x": "thread_not_interruptible: it runs elsewhere" })));
    assert_eq!(last_note(&rig), "stop failed: thread_not_interruptible: it runs elsewhere");
    // A refused stop isn't waited on: the run ending later isn't "Stopped." by the game.
    rig.t3.set("completed", "2026-11-06T10:08:00Z");
    poll(&mut rig);
    assert_eq!(last_note(&rig), "stop failed: thread_not_interruptible: it runs elsewhere");
}

#[test]
fn force_stop_is_an_explicit_second_command_for_the_run_that_ignored_stop() {
    let mut rig = Rig::new(31_000_000);
    rig.t3.versions.lock().unwrap().extend([("local".into(), "0.1.16"), ("mac".into(), "0.1.16")]);
    // The list names a queued follow-up. Only a thread read names the run still active.
    rig.t3.threads.lock().unwrap()[0]["latestRunId"] = json!("next");
    rig.t3.threads.lock().unwrap()[0]["activeRunId"] = json!("stuck");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    let offer = |rig: &Rig| rig.bridge.snapshot()["threads"].as_array().unwrap().iter().find(|t| t["e"] == 2).unwrap()["force"].clone();
    let stop = json!({ "t": "stop", "e": "mac", "id": "t1" });
    let force = json!({ "t": "forceStop", "e": "mac", "id": "t1", "run": "stuck" });
    rig.bridge.run("c1", None, stop.clone(), true);
    assert!(offer(&rig).is_null());
    assert_eq!(rig.bridge.run("c1", None, force.clone(), true).unwrap()["ok"], false);
    rig.advance(65_000);
    rig.bridge.tick();
    assert_eq!(offer(&rig), "stuck");
    assert!(rig.t3.calls_to("t3_thread_force_stop").is_empty());

    // A new run starts between the update reaching the game and the click.
    rig.t3.threads.lock().unwrap()[0]["activeRunId"] = json!("next");
    let refused = rig.bridge.run("c1", None, force, true).unwrap();
    assert!(str_of(&refused["x"]).contains("A new turn started"));
    assert_eq!(rig.t3.thread(&json!("t1"))["status"], "running");
    assert!(offer(&rig).is_null());
    rig.advance(65_000);
    rig.bridge.tick();
    assert!(offer(&rig).is_null());

    rig.bridge.run("c1", None, stop, true);
    rig.advance(65_000);
    rig.bridge.tick();
    let result = rig.bridge.run("c1", None, json!({ "t": "forceStop", "e": "mac", "id": "t1", "run": offer(&rig) }), true).unwrap();
    assert_eq!(result["st"], "forced");
    assert_eq!(rig.t3.calls_to("t3_thread_force_stop"), vec![
        json!({ "environmentId": "mac", "threadId": "t1", "runId": "stuck" }),
        json!({ "environmentId": "mac", "threadId": "t1", "runId": "next" }),
    ]);
    assert!(offer(&rig).is_null());
}

/// The `lid` an update in a slot carries.
fn lid_in(lua: &str) -> String {
    let at = lua.find(",lid=\"").unwrap_or_else(|| panic!("no lid in {lua}")) + 6;
    lua[at..].chars().take_while(|c| *c != '"').collect()
}

#[test]
fn moved_to_another_t3_everything_from_the_previous_one_goes_even_before_the_new_one_answers() {
    let mut rig = Rig::new(9_500_000);
    rig.bridge.set_login("local");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "e": "mac", "id": "t1" }] }));
    rig.bridge.tick();
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.advance(5000);
    rig.bridge.tick();
    let before = rig.bridge.snapshot();
    assert_eq!(before["threads"].as_array().unwrap().len(), 2);
    assert!(before["view"].is_object() && !before["events"].as_array().unwrap().is_empty());
    let old_lid = before["lid"].as_str().unwrap().to_string();
    assert_eq!(lid_in(&rig.slot(2)), old_lid);

    // `login --origin` points the companion at a T3 that doesn't answer yet.
    let other = FakeT3::new();
    other.failing.lock().unwrap().insert("t3_environment_links".into(), "connection refused".into());
    other.failing.lock().unwrap().insert("t3_thread_list".into(), "connection refused".into());
    rig.bridge.set_client(other.clone());
    rig.bridge.set_login("http://box:3773");
    // The slots holding the previous T3's threads were blanked, then the new state written.
    assert_eq!(rig.written.lock().unwrap().cleared, 2, "once for the first sign-in, once for this one");
    rig.advance(5000);
    rig.bridge.tick();
    let after = rig.bridge.snapshot();
    let new_lid = after["lid"].as_str().unwrap().to_string();
    assert_ne!(new_lid, old_lid);
    assert_eq!(after["threads"], json!([]));
    assert_eq!(after["projects"], json!([]));
    assert_eq!(after["events"], json!([]));
    assert!(after["view"].is_null());
    assert_eq!(after["envs"].as_array().unwrap().len(), 1, "only the placeholder for the server itself: {}", after["envs"]);
    assert_eq!(after["envs"][0]["id"], "");
    assert!(!rig.bridge.status().t3_ok);
    // Published with the new stamp, and nothing in the slots still has the old one.
    let slots: Vec<String> = rig.written.lock().unwrap().slots.values().cloned().collect();
    assert!(!slots.is_empty());
    assert!(slots.iter().all(|lua| lid_in(lua) == new_lid && !lua.contains("Fix tests")), "{slots:?}");
    assert!(other.calls_to("t3_thread_read").is_empty(), "the old open thread isn't read on the new T3");
}

#[test]
fn the_same_t3_on_another_port_keeps_its_sign_in_and_what_it_showed() {
    let mut rig = Rig::new(9_600_000);
    rig.bridge.set_login("local");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "e": "mac", "id": "t1" }] }));
    rig.bridge.tick();
    let lid = rig.bridge.snapshot()["lid"].clone();
    rig.bridge.set_client(rig.t3.clone());
    rig.bridge.set_login("local");
    assert_eq!(rig.written.lock().unwrap().cleared, 1, "blanked once, when the first sign-in was set");
    rig.advance(5000);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["lid"], lid);
    assert!(snapshot["view"].is_object());
}

#[test]
fn a_restart_after_moving_to_another_t3_starts_the_game_afresh_and_one_without_keeps_the_stamp() {
    let dir = std::env::temp_dir().join(format!("t3wow-login-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let state = dir.join("state.json");
    let start = |key: &str| {
        let written = Arc::new(Mutex::new(Written::default()));
        let mut bridge = Bridge::new(FakeT3::new(), Box::new(FakeSlots(Arc::clone(&written))), Some(state.clone()), Box::new(|_| {}), Box::new(|| 1_000_000));
        bridge.set_login(key);
        let cleared = written.lock().unwrap().cleared;
        (bridge.link.login.clone().unwrap(), cleared)
    };
    let (first, cleared) = start("local");
    assert_eq!(cleared, 1, "no record of which T3 the slots were written for: blank them");
    let (again, cleared) = start("local");
    assert_eq!((again.as_str(), cleared), (first.as_str(), 0), "the same T3 after a restart");
    let (moved, cleared) = start("http://box:3773");
    assert_ne!(moved, first);
    assert_eq!(cleared, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_restart_doesnt_say_wow_runs_until_the_capture_has_looked() {
    let dir = std::env::temp_dir().join(format!("t3wow-wow-seen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let state = dir.join("state.json");
    // The last run saw WoW, and saved its process.
    let link = LinkState { wow_key: Some("456@1".into()), ui_session: Some("ui1".into()), ..LinkState::default() };
    std::fs::write(&state, serde_json::to_string(&link).unwrap()).unwrap();
    let start = || Bridge::new(FakeT3::new(), Box::new(FakeSlots(Arc::new(Mutex::new(Written::default())))), Some(state.clone()), Box::new(|_| {}), Box::new(|| 1_000_000));

    // WoW was closed meanwhile: until the capture's first look, the saved process proves
    // nothing (a "restart WoW" notice would go out for a game that isn't there).
    let mut bridge = start();
    assert!(!bridge.status().wow_running);
    bridge.on_capture(CaptureMessage::Wow(None));
    assert!(!bridge.status().wow_running);

    // The same WoW still running: running as soon as the capture says so, with nothing reset.
    std::fs::write(&state, serde_json::to_string(&link).unwrap()).unwrap();
    let mut bridge = start();
    assert!(!bridge.status().wow_running);
    bridge.on_capture(CaptureMessage::Wow(Some("456@1".into())));
    assert!(bridge.status().wow_running);
    assert_eq!(bridge.link.ui_session.as_deref(), Some("ui1"), "the same game keeps its UI session");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn signing_out_drops_what_was_read_with_that_sign_in() {
    let mut rig = Rig::new(9_700_000);
    rig.bridge.set_login("local");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    let lid = rig.bridge.snapshot()["lid"].clone();
    assert!(!rig.bridge.snapshot()["threads"].as_array().unwrap().is_empty());
    rig.bridge.sign_out();
    let snapshot = rig.bridge.snapshot();
    assert_ne!(snapshot["lid"], lid);
    assert_eq!(snapshot["threads"], json!([]));
    assert_eq!(rig.bridge.link.login_key.as_deref(), Some("local"), "still the same T3");
}

#[test]
fn a_command_drawn_under_the_previous_sign_ins_stamp_comes_back_refused() {
    let mut rig = Rig::new(9_800_000);
    rig.bridge.set_login("local");
    let old = rig.bridge.link.login.clone().unwrap();
    rig.bridge.set_login("http://box:3773");
    let lid = rig.bridge.link.login.clone().unwrap();
    // The game still shows the previous T3: a message to one of its threads, a start, and
    // harmless ones.
    let q = json!([
        { "s": 1, "t": "hello", "o": true },
        { "s": 2, "t": "send", "e": "mac", "id": "t1", "m": "meant for the other T3" },
        { "s": 3, "t": "new", "m": "a task for the other T3" },
        { "s": 4, "t": "refresh" },
    ]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "lid": old, "q": q }));
    rig.bridge.tick();
    assert!(rig.t3.calls_to("t3_thread_send").is_empty());
    assert!(rig.t3.calls_to("t3_thread_launch").is_empty());
    assert_eq!(rig.bridge.link.acked["c1"], 4, "refused commands count as done");
    let out = rig.bridge.snapshot()["out"].clone();
    let refused: Vec<u64> = out.as_array().unwrap().iter().filter(|o| o["ok"] == false).map(|o| o["s"].as_u64().unwrap()).collect();
    assert_eq!(refused, vec![2, 3], "{out}");
    assert!(out[0]["x"].as_str().unwrap().contains("another T3"));

    // Once the game has the new stamp, its commands run; so do an older addon's (no stamp).
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "lid": lid, "q": [{ "s": 5, "t": "send", "id": "t1", "m": "now" }] }));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 6, "t": "send", "id": "t1", "m": "old addon" }] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 2);
}

/// Draws nothing: records what it was asked, and answers a 7x3 picture for a page (a page
/// whose HTML says BROKEN fails), a 5x2 one for a file and a 6x4 one for a video.
#[derive(Clone, Default)]
struct FakePainter(Arc<Mutex<Vec<String>>>);

impl crate::render::Painter for FakePainter {
    fn page(&self, html: &str, height: u32) -> Result<crate::render::Bitmap, String> {
        self.0.lock().unwrap().push(format!("page {height} {html}"));
        if html.contains("BROKEN") {
            return Err("the browser drew nothing".into());
        }
        Ok(crate::render::Bitmap { width: 7, height: 3, rgba: vec![9; 7 * 3 * 4] })
    }
    fn picture(&self, path: &std::path::Path) -> Result<crate::render::Bitmap, String> {
        self.0.lock().unwrap().push(format!("picture {}", path.display()));
        Ok(crate::render::Bitmap { width: 5, height: 2, rgba: vec![9; 5 * 2 * 4] })
    }
    fn poster(&self, path: &std::path::Path) -> Result<crate::render::Bitmap, String> {
        self.0.lock().unwrap().push(format!("poster {}", path.display()));
        Ok(crate::render::Bitmap { width: 6, height: 4, rgba: vec![9; 6 * 4 * 4] })
    }
}

impl FakePainter {
    fn calls(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

/// An html_render call as T3's activity shows it.
fn page_call(title: &str, height: u64, html: &str) -> String {
    serde_json::to_string_pretty(&json!({
        "toolName": "mcp__t3-code__html_render",
        "input": { "title": title, "height": height, "html": html },
        "output": { "message": "Shown to the reader above your reply." },
    }))
    .unwrap()
}

/// A rig whose game can show pictures, with thread t1 open: a user message (0), a page the
/// agent showed (1) and the agent's reply (2).
fn picture_rig(start_ms: i64, html: &str) -> (Rig, FakePainter) {
    let mut rig = Rig::new(start_ms);
    let painter = FakePainter::default();
    rig.bridge.set_painter(Some(Box::new(painter.clone())));
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["chart it", "Here it is."]));
    let page = json!({ "position": 1, "itemId": "item-page", "type": "dynamic_tool", "status": "completed", "text": page_call("Sales", 880, html) });
    let activity = vec![
        json!({ "position": 0, "itemId": "m0", "type": "user_message", "status": "completed", "text": "chart it" }),
        page,
        json!({ "position": 2, "itemId": "m2", "type": "assistant_message", "status": "completed", "text": "Here it is." }),
    ];
    rig.t3.activity.lock().unwrap().insert("t1".into(), activity);
    rig.t3.item_texts.lock().unwrap().insert("item-page".into(), page_call("Sales", 880, html));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "im": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    (rig, painter)
}

fn view_items(rig: &Rig) -> Vec<Value> {
    rig.bridge.snapshot()["view"]["items"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_page_an_agent_showed_reaches_the_game_as_a_picture_where_t3_shows_it() {
    let (mut rig, painter) = picture_rig(30_000_000, "<p>chart</p>");
    rig.bridge.tick();
    assert_eq!(painter.calls(), vec!["page 880 <p>chart</p>".to_string()]);
    let items = view_items(&rig);
    assert_eq!(items.len(), 3, "{items:?}");
    assert_eq!(items[0]["x"], "chart it");
    assert_eq!(items[1], json!({ "r": "a", "x": "[Page: Sales]", "im": { "f": 1, "w": 7, "h": 3 } }));
    assert_eq!(items[2]["x"], "Here it is.");
    let tga = rig.written.lock().unwrap().images.get(&1).cloned().unwrap();
    assert_eq!(tga.len(), 18 + 7 * 3 * 4, "a 32-bit TGA");
    assert_eq!(rig.bridge.link.images_shown, vec![1], "named to the game: kept until WoW quits");
    // It went out in the update.
    rig.advance(2_000);
    rig.bridge.tick();
    let sent = rig.written.lock().unwrap().slots.values().any(|lua| lua.contains("im={f=1,w=7,h=3}"));
    assert!(sent, "the update names the slot");

    // Nothing new: the page isn't drawn or read again, and the activity is read on from
    // where the last read stopped.
    let reads_before = rig.t3.calls_to("t3_thread_read").len();
    rig.t3.set("running", "2026-11-06T10:00:05Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(painter.calls().len(), 1);
    let reads: Vec<Value> = rig.t3.calls_to("t3_thread_read").into_iter().skip(reads_before).collect();
    assert!(reads.iter().all(|a| !a["itemId"].is_string()), "{reads:?}");
    let scan = reads.iter().find(|a| is_scan(a)).unwrap();
    assert_eq!(scan["afterPosition"], 2);
    assert_eq!(view_items(&rig)[1]["im"]["f"], 1);
}

#[test]
fn without_an_addon_that_shows_pictures_nothing_more_is_read_or_drawn() {
    let mut rig = Rig::new(31_000_000);
    let painter = FakePainter::default();
    rig.bridge.set_painter(Some(Box::new(painter.clone())));
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["chart it", "Here it is."]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    assert!(!rig.t3.calls_to("t3_thread_read").iter().any(is_scan));
    assert!(painter.calls().is_empty());
    assert_eq!(view_items(&rig).len(), 2);
}

#[test]
fn a_long_page_is_read_a_piece_at_a_time() {
    let html = format!("<p>{}</p>", "x".repeat(120_000));
    let (mut rig, painter) = picture_rig(32_000_000, &html);
    rig.bridge.tick();
    let offsets: Vec<Value> = rig.t3.calls_to("t3_thread_read").iter().filter(|a| a["itemId"] == "item-page").map(|a| a["textOffset"].clone()).collect();
    assert_eq!(offsets, vec![Value::Null, json!(50_000), json!(100_000)]);
    assert_eq!(painter.calls(), vec![format!("page 880 {html}")]);
    assert_eq!(view_items(&rig)[1]["im"]["f"], 1);
}

#[test]
fn a_page_that_cant_be_drawn_says_why_and_is_tried_again_later() {
    let (mut rig, painter) = picture_rig(33_000_000, "<p>BROKEN</p>");
    rig.bridge.tick();
    let item = view_items(&rig)[1].clone();
    assert!(item.get("im").is_none());
    assert_eq!(item["x"], "|cff808080[Page: Sales] (couldn't show it in the game: the browser drew nothing)|r");
    rig.t3.set("running", "2026-11-06T10:00:05Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(painter.calls().len(), 1, "not tried again at once");
    rig.t3.set("running", "2026-11-06T10:10:05Z");
    rig.advance(PICTURE_RETRY_MS);
    rig.bridge.tick();
    assert_eq!(painter.calls().len(), 2, "tried again later");
}

#[test]
fn image_slots_the_game_has_seen_keep_their_picture_until_wow_restarts() {
    let (mut rig, painter) = picture_rig(34_000_000, "<p>chart</p>");
    // Every slot holds a picture this game process was told about.
    for n in 1..=IMAGE_COUNT {
        rig.bridge.link.images.insert(n, ImageSlot { key: format!("old{n}"), w: 1, h: 1, used: n as i64 });
        rig.bridge.link.images_shown.push(n);
    }
    rig.bridge.tick();
    assert!(rig.written.lock().unwrap().images.is_empty(), "none written over");
    assert!(painter.calls().len() == 1);
    assert_eq!(view_items(&rig)[1]["x"], format!("|cff808080[Page: Sales] (couldn't show it in the game: {IMAGES_OUT})|r"));

    // WoW restarts: every slot can be written again, and the oldest give their space back.
    rig.bridge.on_capture(CaptureMessage::Wow(Some("456@2".into())));
    assert!(rig.bridge.link.images_shown.is_empty());
    assert_eq!(rig.written.lock().unwrap().blanked.len(), IMAGE_COUNT as usize - IMAGES_KEPT);
    assert_eq!(rig.bridge.link.images.len(), IMAGES_KEPT);
    rig.bridge.picture_errors.clear();
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "im": 1, "q": [{ "s": 3, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(painter.calls().len(), 2);
    let slot = view_items(&rig)[1]["im"]["f"].as_u64().unwrap() as u32;
    assert!(slot <= IMAGE_COUNT - IMAGES_KEPT as u32, "an emptied slot: {slot}");
}

#[test]
fn an_image_a_message_embeds_from_a_file_follows_that_message() {
    let dir = std::env::temp_dir().join(format!("t3wow-embed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("chart one.png");
    std::fs::write(&file, b"png bytes").unwrap();
    let mut rig = Rig::new(35_000_000);
    let painter = FakePainter::default();
    rig.bridge.set_painter(Some(Box::new(painter.clone())));
    let text = format!("Saved it:\n\n![the chart]({})\n\n![gone](C:\\nowhere\\x.png)", file.display());
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["chart it", &text, "thanks"]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "im": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(painter.calls(), vec![format!("picture {}", file.display())]);
    let items = view_items(&rig);
    let texts: Vec<String> = items.iter().map(|i| i["x"].as_str().unwrap_or("").to_string()).collect();
    assert_eq!(texts.len(), 4, "{texts:?}");
    // The picture stands where T3 shows the image, with no line of its alt text as well; the
    // one whose file is gone keeps that line, as nothing else shows it.
    assert_eq!(texts[1], "Saved it:

[gone]");
    assert_eq!(items[2], json!({ "r": "a", "x": "[Image: the chart]", "im": { "f": 1, "w": 5, "h": 2 } }));
    assert_eq!(texts[3], "thanks");

    // A game that can't show pictures shows the image as the line it always did.
    let mut rig = Rig::new(35_100_000);
    rig.bridge.set_painter(Some(Box::new(FakePainter::default())));
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["chart it", &text, "thanks"]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items.len(), 3, "{items:?}");
    assert_eq!(items[1]["x"], "Saved it:

[the chart]

[gone]");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_quote_of_an_image_embed_adds_no_picture_to_your_message() {
    let dir = std::env::temp_dir().join(format!("t3wow-quoted-embed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("chart.png");
    std::fs::write(&file, b"png bytes").unwrap();
    let embed = format!("![the chart]({})", file.display().to_string().replace('\\', "/"));
    let quote = crate::cites::Cite {
        env: "local".into(), thread: "t1".into(), message: "m-answer".into(), text: embed.clone(), start: 0, end: embed.encode_utf16().count() as u64,
        prefix: String::new(), suffix: String::new(), comment: None,
    };
    let mut rig = Rig::new(35_000_000);
    let painter = FakePainter::default();
    rig.bridge.set_painter(Some(Box::new(painter.clone())));
    let mut messages = conversation(&["chart it", &embed, &format!("[Assistant quote]({}) Why?", crate::cites::href(&quote))]);
    messages[1]["messageId"] = json!("m-answer");
    rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "im": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    // The agent's image only: the quote (read into T3 0.1.17's block) embeds nothing.
    assert_eq!(painter.calls(), vec![format!("picture {}", file.display().to_string().replace('\\', "/"))]);
    let items = view_items(&rig);
    assert_eq!(items.len(), 3, "{items:?}");
    assert_eq!(items[2]["g"][0]["q"], embed.as_str(), "{}", items[2]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plays nothing: records what it was asked, and plays until stopped (or `ended`).
#[derive(Clone, Default)]
struct FakePlayer {
    calls: Arc<Mutex<Vec<String>>>,
    on: Arc<Mutex<bool>>,
}

impl crate::audio::Player for FakePlayer {
    fn play(&mut self, path: &std::path::Path) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("play {}", path.display()));
        *self.on.lock().unwrap() = true;
        Ok(())
    }
    fn stop(&mut self) {
        self.calls.lock().unwrap().push("stop".into());
        *self.on.lock().unwrap() = false;
    }
    fn playing(&mut self) -> bool {
        *self.on.lock().unwrap()
    }
}

impl FakePlayer {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn ended(&self) {
        *self.on.lock().unwrap() = false;
    }
}

/// A rig with thread t1 open, whose agent's reply embeds a video and an audio file (made in
/// `dir`), and whose game can show pictures when `pictures` says so.
fn media_rig(start_ms: i64, dir: &std::path::Path, pictures: bool) -> (Rig, FakePainter, FakePlayer, PathBuf, PathBuf) {
    std::fs::create_dir_all(dir).unwrap();
    let (video, audio) = (dir.join("demo run.mp4"), dir.join("tone.mp3"));
    std::fs::write(&video, b"mp4 bytes").unwrap();
    std::fs::write(&audio, b"mp3 bytes").unwrap();
    let mut rig = Rig::new(start_ms);
    let painter = FakePainter::default();
    rig.bridge.set_painter(Some(Box::new(painter.clone())));
    let player = FakePlayer::default();
    rig.bridge.player = Box::new(player.clone());
    let text = format!("Recorded it:\n\n![the demo]({})\n\n![]({})", video.display(), audio.display());
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["record it", &text]));
    // This addon draws rows and cards, so it gets audio cards with or without pictures.
    let im = if pictures { json!(1) } else { Value::Null };
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "im": im, "wk": 1, "dc": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    (rig, painter, player, video, audio)
}

/// The play key the view gives a video or audio file.
fn play_key(items: &[Value], label: &str) -> String {
    items.iter().find(|i| i["x"].as_str().is_some_and(|x| x.contains(label))).and_then(|i| i["pl"]["k"].as_str()).unwrap_or_else(|| panic!("no {label} in {items:?}")).to_string()
}

#[test]
fn a_video_shows_as_its_frame_and_audio_as_a_card_where_t3_plays_them() {
    let dir = std::env::temp_dir().join(format!("t3wow-media-{}", std::process::id()));
    let (rig, painter, _, video, _) = media_rig(35_500_000, &dir, true);
    assert_eq!(painter.calls(), vec![format!("poster {}", video.display())], "the video's frame, not the audio");
    let items = view_items(&rig);
    assert_eq!(items.len(), 4, "{items:?}");
    // Their players stand where T3 shows them, with no line of alt text ("[the demo]", "[]").
    assert_eq!(items[1]["x"], "Recorded it:");
    let (video_key, audio_key) = (play_key(&items, "Video"), play_key(&items, "Audio"));
    assert_eq!(items[2], json!({ "r": "a", "x": "[Video: the demo]", "im": { "f": 1, "w": 6, "h": 4 }, "pl": { "k": video_key, "v": 1 } }));
    assert_eq!(items[3], json!({ "r": "a", "x": "[Audio: tone.mp3]", "pl": { "k": audio_key, "n": "tone.mp3" } }), "named by its file, as T3 does");
    assert_ne!(video_key, audio_key);
    let _ = std::fs::remove_dir_all(&dir);

    // A game that can't show pictures (no image slots when it started) still gets the
    // audio, and the video as a line that plays it.
    let dir = std::env::temp_dir().join(format!("t3wow-media-no-pictures-{}", std::process::id()));
    let (rig, painter, _, _, _) = media_rig(35_600_000, &dir, false);
    assert!(painter.calls().is_empty());
    let items = view_items(&rig);
    assert_eq!(items.len(), 4, "{items:?}");
    assert_eq!(items[1]["x"], "Recorded it:");
    assert_eq!(items[2], json!({ "r": "a", "x": "[Video: the demo]", "pl": { "k": play_key(&items, "Video"), "v": 1 } }));
    assert_eq!(items[3]["x"], "[Audio: tone.mp3]");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reply_that_is_only_an_embedded_file_is_just_its_player() {
    let dir = std::env::temp_dir().join(format!("t3wow-media-only-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let chime = dir.join("chime.wav");
    std::fs::write(&chime, b"wav bytes").unwrap();
    let mut rig = Rig::new(35_650_000);
    let text = format!("![chime]({})", chime.display());
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["play it", &text]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "wk": 1, "dc": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items.len(), 2, "no empty message over the card: {items:?}");
    assert_eq!(items[1]["x"], "[Audio: chime.wav]");

    // A message of yours that started a fresh session: its New session line goes over the card.
    let mut rig = Rig::new(35_660_000);
    let mut thread = conversation(&["go", "ok", &text]);
    thread[2]["freshContext"] = json!(true);
    rig.t3.messages.lock().unwrap().insert("t1".into(), thread);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "wk": 1, "dc": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items.len(), 3, "{items:?}");
    assert_eq!((&items[2]["x"], &items[2]["ns"], &items[2]["r"]), (&json!("[Audio: chime.wav]"), &json!(1), &json!("u")));

    // An addon that scans nothing gets no card, so the message keeps its line.
    let mut rig = Rig::new(35_670_000);
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["play it", &text]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(items[1]["x"], "[chime]");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn play_opens_a_video_on_this_pc_and_plays_or_stops_audio_named_by_the_open_thread() {
    let dir = std::env::temp_dir().join(format!("t3wow-play-{}", std::process::id()));
    let (mut rig, _, player, video, _) = media_rig(35_700_000, &dir, true);
    let items = view_items(&rig);
    let (video_key, audio_key) = (play_key(&items, "Video"), play_key(&items, "Audio"));
    let play = |rig: &mut Rig, s: u64, key: &str| {
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": s, "t": "play", "id": "t1", "k": key }] }));
        rig.advance(1_000);
        rig.bridge.tick();
    };

    play(&mut rig, 3, &video_key);
    let opened = rig.opened();
    assert_eq!(opened.len(), 1);
    assert!(opened[0].ends_with("demo run.mp4") && !opened[0].starts_with(r"\\"), "the checked file, in this PC's player: {opened:?}");
    assert_eq!(outcome(&rig, 3), json!({ "s": 3, "ok": true }));

    play(&mut rig, 4, &audio_key);
    let calls = player.calls();
    assert!(calls.len() == 1 && calls[0].starts_with("play ") && calls[0].ends_with("tone.mp3"), "{calls:?}");
    play(&mut rig, 5, &audio_key);
    assert_eq!(player.calls().last().unwrap(), "stop", "the same one again stops it");
    play(&mut rig, 6, &audio_key);
    player.ended();
    rig.bridge.tick();
    assert_eq!(player.calls().last().unwrap(), "stop", "audio that ended is closed");
    play(&mut rig, 7, &audio_key);
    assert_eq!(player.calls().iter().filter(|c| c.starts_with("play")).count(), 3, "once it ended, it plays again");

    // Read-only still plays: it changes nothing in T3.
    rig.bridge.set_trust(Trust::ReadOnly);
    play(&mut rig, 13, &audio_key);
    assert_eq!(outcome(&rig, 13), json!({ "s": 13, "ok": true }), "the same one again stops it, under Read-only");
    play(&mut rig, 14, &audio_key);
    assert_eq!(outcome(&rig, 14), json!({ "s": 14, "ok": true }));
    assert!(player.calls().last().unwrap().starts_with("play "), "and plays it, under Read-only");
    rig.bridge.set_trust(Trust::Full);

    // Only what the open thread shows plays, from a file that's still a video or audio.
    play(&mut rig, 18, "deadbeef");
    assert_eq!(outcome(&rig, 18), json!({ "s": 18, "ok": false, "x": "that isn't in the open thread any more" }));
    std::fs::remove_file(&video).unwrap();
    play(&mut rig, 19, &video_key);
    assert_eq!(outcome(&rig, 19), json!({ "s": 19, "ok": false, "x": "its file is gone" }));
    assert_eq!(rig.opened().len(), 1);

    // Another addon's strip can't play anything.
    rig.signer = None;
    play(&mut rig, 20, &audio_key);
    assert_eq!(outcome(&rig, 20), json!({ "s": 20, "ok": false, "x": UNSIGNED_REASON }));
    rig.signer = Some(TEST_KEY);

    // Opening another thread stops what this one plays: its card goes with it.
    let before = player.calls().len();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 21, "t": "open", "id": "t2" }] }));
    rig.bridge.tick();
    assert_eq!(player.calls()[before..], ["stop".to_string()]);
    play(&mut rig, 22, &audio_key);
    assert_eq!(outcome(&rig, 22)["x"], "that isn't in the open thread any more");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Can't play anything, as Windows' own player can't play Ogg without a codec pack.
struct DeafPlayer;

impl crate::audio::Player for DeafPlayer {
    fn play(&mut self, _path: &std::path::Path) -> Result<(), String> {
        Err("Windows couldn't open it: unsupported format".into())
    }
    fn stop(&mut self) {}
    fn playing(&mut self) -> bool {
        false
    }
}

#[test]
fn audio_the_player_cant_take_opens_in_the_default_one_on_windows_and_audio_whose_card_goes_stops() {
    let dir = std::env::temp_dir().join(format!("t3wow-play-more-{}", std::process::id()));
    let (mut rig, _, player, _, audio) = media_rig(35_800_000, &dir, true);
    let audio_key = play_key(&view_items(&rig), "Audio");
    // As the addon draws every frame: it shows pictures, rows and cards.
    let play = |rig: &mut Rig, s: u64| {
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "im": 1, "wk": 1, "dc": 1, "q": [{ "s": s, "t": "play", "id": "t1", "k": audio_key }] }));
        rig.advance(1_000);
        rig.bridge.tick();
    };

    // Playing, its file goes: the same click still stops it.
    play(&mut rig, 3);
    std::fs::remove_file(&audio).unwrap();
    play(&mut rig, 4);
    assert_eq!(outcome(&rig, 4), json!({ "s": 4, "ok": true }));
    assert_eq!(player.calls().last().unwrap(), "stop");
    std::fs::write(&audio, b"mp3 bytes").unwrap();

    // Playing, its message leaves the view: it stops, as its card went.
    play(&mut rig, 5);
    assert!(player.calls().last().unwrap().starts_with("play "));
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["record it", "Never mind."]));
    rig.t3.set("completed", "2026-11-06T11:00:00Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert!(!view_items(&rig).iter().any(|i| i["pl"].is_object()), "the card is gone: {:?}", view_items(&rig));
    assert_eq!(player.calls().last().unwrap(), "stop", "and its audio with it");

    // Playing, a message goes to another thread, which opens: it stops too.
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["record it", &format!("![]({})", audio.display())]));
    rig.t3.set("completed", "2026-11-06T11:10:00Z");
    rig.advance(5_000);
    rig.bridge.tick();
    let key = play_key(&view_items(&rig), "Audio");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "im": 1, "wk": 1, "dc": 1, "q": [{ "s": 6, "t": "play", "id": "t1", "k": key }] }));
    rig.bridge.tick();
    assert!(player.calls().last().unwrap().starts_with("play "));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "im": 1, "wk": 1, "dc": 1, "q": [{ "s": 7, "t": "send", "id": "t2", "m": "hi" }] }));
    rig.bridge.tick();
    assert_eq!(player.calls().last().unwrap(), "stop", "the thread it came from was left");
    let _ = std::fs::remove_dir_all(&dir);

    // A format the built-in player can't take opens in the default player.
    let dir = std::env::temp_dir().join(format!("t3wow-play-deaf-{}", std::process::id()));
    let (mut rig, _, _, _, _) = media_rig(35_900_000, &dir, true);
    rig.bridge.player = Box::new(DeafPlayer);
    let key = play_key(&view_items(&rig), "Audio");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "im": 1, "wk": 1, "dc": 1, "q": [{ "s": 3, "t": "play", "id": "t1", "k": key }] }));
    rig.bridge.tick();
    #[cfg(not(target_os = "macos"))]
    {
        assert_eq!(outcome(&rig, 3), json!({ "s": 3, "ok": true }));
        let opened = rig.opened();
        assert!(opened.len() == 1 && opened[0].ends_with("tone.mp3"), "{opened:?}");
    }
    // A stock Mac has no app for what afplay refuses: the game hears why.
    #[cfg(target_os = "macos")]
    {
        assert_eq!(outcome(&rig, 3)["x"], "Windows couldn't open it: unsupported format");
        assert!(rig.opened().is_empty());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_t3_plays_are_told_from_images_by_their_extension() {
    let kind = |p: &str| media_kind(std::path::Path::new(p));
    for video in ["a.mp4", "a.MOV", "a.webm", "a.mkv", "a.m4v", "a.avi", "a.ogv"] {
        assert_eq!(kind(video), Some(MediaKind::Video), "{video}");
    }
    for audio in ["a.mp3", "a.wav", "a.ogg", "a.oga", "a.flac", "a.aac", "a.M4A", "a.opus", "a.aiff", "a.weba"] {
        assert_eq!(kind(audio), Some(MediaKind::Audio), "{audio}");
    }
    for other in ["a.png", "a.gif", "a.exe", "mp4", "a"] {
        assert_eq!(kind(other), None, "{other}");
    }
    // A file named like a video that is really a program doesn't play.
    let dir = std::env::temp_dir().join(format!("t3wow-playable-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("x.mp4"), b"x").unwrap();
    let checked = playable(&dir.join("x.mp4"), MediaKind::Video).unwrap();
    assert!(checked.ends_with("x.mp4") && !checked.to_string_lossy().starts_with(r"\\"), "the file itself, as players take it: {checked:?}");
    assert_eq!(playable(&dir.join("x.mp4"), MediaKind::Audio), Err("its file isn't a video or audio file".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An html_render call that passed a file, as T3 0.1.8's activity shows it: its result names
/// the snapshot T3 saved.
fn path_call(title: &str, path: &std::path::Path, attachment: &str) -> String {
    let render = json!({ "htmlRender": { "attachmentId": attachment, "title": title, "height": 120 }, "message": "Shown to the reader above your reply." });
    serde_json::to_string_pretty(&json!({
        "toolName": "mcp__t3-code__html_render",
        "input": { "title": title, "height": 120, "path": path.display().to_string() },
        "output": { "content": render.to_string(), "structuredContent": render },
    }))
    .unwrap()
}

#[test]
fn a_page_passed_as_a_file_is_drawn_from_the_snapshot_t3_saved() {
    let dir = std::env::temp_dir().join(format!("t3wow-page-file-{}", std::process::id()));
    let attachments = dir.join("userdata").join("attachments");
    std::fs::create_dir_all(&attachments).unwrap();
    let file = dir.join("chart.html");
    std::fs::write(&file, "<p>edited since</p>").unwrap();
    let snapshot = "<!doctype html><html><head><meta name=\"viewport\" content=\"width=device-width\"><style id=\"t3-theme\">:root{color-scheme:dark}@media (prefers-color-scheme: light){:root{color-scheme:light}}</style><script>(function(){parent.postMessage(1,\"*\")})();</script><title>Chart</title></head><body><p>as shown</p></body></html>";
    std::fs::write(attachments.join("t1-abc-html.html"), snapshot).unwrap();

    let (mut rig, painter) = picture_rig(36_000_000, "<p>x</p>");
    rig.t3.item_texts.lock().unwrap().insert("item-page".into(), path_call("Sales", &file, "t1-abc-html"));
    rig.bridge.set_t3_settings(Some(dir.join("userdata").join("settings.json")));
    rig.bridge.tick();
    let drawn = "page 120 <!doctype html><html><head><meta name=\"viewport\" content=\"width=device-width\"><title>Chart</title></head><body><p>as shown</p></body></html>";
    assert_eq!(painter.calls(), vec![drawn.to_string()], "the snapshot, without T3's theme and script");
    assert_eq!(view_items(&rig)[1]["im"]["f"], 1);

    // Without the snapshot, the file as it is now; with neither, a line says why.
    let text = path_call("Sales", &file, "t1-gone-html");
    assert_eq!(page_html(&text, Some(&attachments)).as_deref(), Ok("<p>edited since</p>"));
    let gone = path_call("Sales", &dir.join("deleted.html"), "t1-gone-html");
    assert_eq!(page_html(&gone, Some(&attachments)), Err("its file is gone".to_string()));
    let txt = dir.join("notes.txt");
    std::fs::write(&txt, "<p>").unwrap();
    assert_eq!(page_html(&path_call("Sales", &txt, ""), Some(&attachments)), Err("its file isn't an .html file".to_string()));
    let escape = path_call("Sales", &file, "..\\..\\chart");
    assert_eq!(page_html(&escape, Some(&attachments)).as_deref(), Ok("<p>edited since</p>"), "an odd id isn't a path");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_page_passed_as_a_file_on_another_machine_says_why_it_isnt_shown() {
    let (mut rig, painter) = picture_rig(37_000_000, "<p>x</p>");
    // No T3 settings: the T3 in use isn't the one on this PC.
    rig.t3.item_texts.lock().unwrap().insert("item-page".into(), path_call("Sales", std::path::Path::new("/box/chart.html"), "t1-abc-html"));
    rig.bridge.tick();
    assert!(painter.calls().is_empty());
    assert_eq!(view_items(&rig)[1]["x"], "|cff808080[Page: Sales] (couldn't show it in the game: the page is a file on another machine)|r");
}

#[test]
fn pages_and_embedded_files_are_found_in_t3s_text() {
    assert!(is_page_item(&page_call("x", 100, "<p>")));
    assert!(is_page_item(&path_call("x", std::path::Path::new("/a.html"), "id")));
    assert_eq!(page_title(&path_call("Q4", std::path::Path::new("/a.html"), "id")), "Q4");
    assert!(is_page_item(r#"{"toolName":"t3-code.html_render","input":{"#));
    assert!(!is_page_item(r#"{"toolName":"mcp__t3-code__html_preview","input":{"#));
    assert!(!is_page_item("I used html_render"));
    assert_eq!(page_title(&page_call("Q3 \"sales\"", 100, "<p>")), "Q3 \"sales\"");
    assert_eq!(page_title(r#"{"toolName":"html_render","input":{"height":3"#), "");
    let found = embedded_files(r#"a ![one](C:\a b\one.png) b ![](file:///D:/two%20x.jpg "t") ![web](https://x/y.png) ![rel](pics/z.png) `![code](C:/c.png)`"#);
    assert_eq!(
        found,
        vec![
            ("one".to_string(), PathBuf::from(r"C:\a b\one.png"), r"![one](C:\a b\one.png)".to_string()),
            (String::new(), PathBuf::from("D:/two x.jpg"), r#"![](file:///D:/two%20x.jpg "t")"#.to_string()),
            ("code".to_string(), PathBuf::from("C:/c.png"), "![code](C:/c.png)".to_string()),
        ]
    );
}

#[cfg(not(windows))]
#[test]
fn off_windows_embedded_files_are_found_by_their_absolute_paths() {
    let found = embedded_files(r#"![one](/Users/you/one.png) ![](file:///Users/you/two%20x.jpg) ![rel](pics/z.png) ![host](file://box/three.png)"#);
    let found: Vec<(String, PathBuf)> = found.into_iter().map(|(alt, path, _)| (alt, path)).collect();
    assert_eq!(found, vec![("one".to_string(), PathBuf::from("/Users/you/one.png")), (String::new(), PathBuf::from("/Users/you/two x.jpg"))]);
}

#[test]
fn a_picture_whose_file_is_gone_is_forgotten_at_start() {
    let dir = std::env::temp_dir().join(format!("t3wow-state-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let state = dir.join("state.json");
    let mut link = LinkState::default();
    for n in [1, 2] {
        link.images.insert(n, ImageSlot { key: format!("page{n}"), w: 7, h: 3, used: 1 });
    }
    // An image you sent stays listed even so: nothing can draw it again, and its message
    // says it couldn't be loaded.
    link.images.insert(3, ImageSlot { key: "sent:mac:t1:m1:0".into(), w: 7, h: 3, used: 1 });
    std::fs::write(&state, serde_json::to_string(&link).unwrap()).unwrap();
    // Only slot 2's file still holds its picture (a reinstall blanked the rest).
    let written = Arc::new(Mutex::new(Written::default()));
    written.lock().unwrap().images.insert(2, b"tga".to_vec());
    let bridge = Bridge::new(FakeT3::new(), Box::new(FakeSlots(written)), Some(state), Box::new(|_| {}), Box::new(|| 0));
    assert_eq!(bridge.link.images.keys().copied().collect::<Vec<_>>(), vec![2, 3]);
    let _ = std::fs::remove_dir_all(&dir);
}

const TASK_LINK: &str = "<t3-thread://v2/local/thread:delegated-task:command%3Amcp%3Ax%3Adelegate-task%3Ar1>";

#[test]
fn agents_opens_direct_children_on_the_threads_machine_even_past_the_first_page() {
    let mut rig = Rig::new(40_000_000);
    rig.t3.threads.lock().unwrap().extend([
        json!({ "threadId": "fork", "projectId": "p1", "parentThreadId": "t1", "relationshipToParent": "fork" }),
        json!({ "threadId": "nested", "projectId": "p1", "parentThreadId": "kid", "relationshipToParent": "subagent", "title": "Check", "status": "running" }),
    ]);
    rig.t3.threads.lock().unwrap().extend((0..100).map(|i| json!({ "threadId": format!("other{i}"), "projectId": "p1", "relationshipToParent": "subagent", "parentThreadId": "other" })));
    rig.t3.settled.lock().unwrap().push(json!({
        "threadId": "kid", "projectId": "p1", "parentThreadId": "t1", "relationshipToParent": "subagent",
        "creationSource": "provider", "title": "Review", "status": "completed", "settled": true
    }));
    rig.t3.messages.lock().unwrap().insert("kid".into(), conversation(&["Review it", "Looks good"]));
    let mut command = |s, t, id| {
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": s, "t": t, "e": "mac", "id": id }] }));
        rig.bridge.tick();
        rig.bridge.snapshot()
    };
    let parent = command(1, "open", "t1");
    assert_eq!(parent["view"]["agents"], true);
    assert!(parent["threads"].as_array().unwrap().iter().all(|t| t["id"] != "kid"));
    assert_eq!(command(2, "agents", "t1")["out"][0]["children"], json!([{ "id": "kid", "t": "Review", "s": "completed", "ro": true }]));
    let child = command(3, "open", "kid");
    assert_eq!(child["view"]["parent"], "t1");
    assert_eq!(child["view"]["ro"], true);
    assert_eq!(child["view"]["items"][1]["x"], "Looks good");
    let family = command(4, "agents", "kid");
    assert_eq!(family["out"][1]["parent"]["t"], "Fix tests");
    assert_eq!(family["out"][1]["children"], json!([{ "id": "nested", "t": "Check", "s": "running" }]));
    let pages: Vec<_> = rig.t3.calls_to("t3_thread_list").into_iter().filter(|a| a["projectId"] == "p1").collect();
    assert_eq!(pages.len(), 4);
    assert!(pages.iter().all(|a| a["environmentId"] == "mac" && a["includeSubagents"] == true));
}

/// t1 as the copy a finished move to the Mac left behind.
fn move_t1_to_the_mac(rig: &Rig) {
    let mut threads = rig.t3.threads.lock().unwrap();
    threads[0]["status"] = json!("completed");
    threads[0]["updatedAt"] = json!("2026-11-06T10:05:00Z");
    threads[0]["handoff"] = json!({ "state": "departed", "handoffId": "handoff:1", "environmentId": "mac", "label": "Mac", "threadId": "thread:import:1" });
}

#[test]
fn a_moved_threads_old_copy_says_where_it_continues_and_takes_no_messages() {
    let mut rig = Rig::new(41_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "e": "local", "id": "t1" }] }));
    rig.bridge.tick();
    let before = rig.bridge.snapshot();
    assert!(before["view"]["mv"].is_null() && before["threads"].as_array().unwrap().iter().all(|t| t["mv"].is_null()));

    // It moves while it's open.
    move_t1_to_the_mac(&rig);
    rig.advance(15_000);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["view"]["mv"], "Mac");
    assert!(snapshot["view"]["ro"].is_null(), "it isn't a subagent");
    let row = snapshot["threads"].as_array().unwrap().iter().find(|t| t["e"] == 1 && t["id"] == "t1").cloned().expect("nothing lists where it continues, so the copy stays");
    assert_eq!(row["mv"], "Mac");

    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 3, "t": "send", "e": "local", "id": "t1", "m": "go" }, { "s": 4, "t": "settle", "e": "local", "id": "t1" }] }));
    rig.bridge.tick();
    let out = rig.bridge.snapshot()["out"].clone();
    assert_eq!(out, json!([{ "s": 3, "ok": false, "x": "This thread continues on Mac. This copy is read-only." }]));
    assert!(rig.t3.calls_to("t3_thread_send").is_empty());
    assert_eq!(rig.t3.calls_to("t3_thread_organize").len(), 1, "T3 still settles it");
}

#[test]
fn a_moved_threads_old_copy_leaves_the_list_once_the_thread_it_continues_as_is_listed() {
    let mut rig = Rig::new(42_000_000);
    move_t1_to_the_mac(&rig);
    {
        // Settled, it counts under Settled, where its copy no longer shows.
        let mut copy = rig.t3.threads.lock().unwrap().remove(0);
        copy["settled"] = json!(true);
        rig.t3.settled.lock().unwrap().push(copy);
        // T3 records an import as an agent's: with no branch and one run, it reads like a
        // delegated task, which gets no row while it's idle.
        rig.t3.threads.lock().unwrap().push(json!({
            "threadId": "thread:import:1", "projectId": "p1", "title": "Fix tests", "status": "completed", "settled": false,
            "createdBy": "agent", "creationSource": "mcp", "opening": "Fix the tests", "runCount": 1, "updatedAt": "2026-11-06T10:05:00Z",
        }));
    }
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert!(snapshot["threads"].as_array().unwrap().iter().all(|t| t["id"] != "t1"), "{}", snapshot["threads"]);
    assert_eq!(snapshot["settledTotal"], 0);
    assert!(!marked_agent_made(&rig, "thread:import:1"), "neither copy would show");

    // The Mac unlinked: the copy is all there is of it.
    *rig.t3.links.lock().unwrap() = json!([]);
    rig.advance(61_000);
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert!(snapshot["threads"].as_array().unwrap().iter().any(|t| t["id"] == "t1" && t["mv"] == "Mac"), "{}", snapshot["threads"]);
    assert_eq!(snapshot["settledTotal"], 1);
}

/// A rig with thread t1 open: you asked (0), it delegated a review (1, `status`, with
/// `result`), and said where it runs (2), linking the task and the thread itself.
fn delegate_rig(start_ms: i64, cards: bool, status: &str, result: &str) -> Rig {
    let mut rig = Rig::new(start_ms);
    let said = format!("Sol is reviewing in {TASK_LINK}. Back in <t3-thread://v2/local/t1> after.");
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["review it", &said]));
    let task = json!({
        "position": 1, "itemId": "turn-item:delegated-task:command%3Amcp%3Ax%3Adelegate-task%3Ar1", "type": "subagent",
        "status": status, "title": "Sol review (round 1)", "text": result, "updatedAt": "2026-11-06T10:00:30Z",
    });
    let activity = vec![
        json!({ "position": 0, "itemId": "m0", "type": "user_message", "status": "completed", "text": "review it" }),
        task,
        json!({ "position": 2, "itemId": "m2", "type": "assistant_message", "status": "completed", "text": said }),
    ];
    rig.t3.activity.lock().unwrap().insert("t1".into(), activity);
    let mut frame = json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] });
    if cards {
        frame["dc"] = json!(1);
    }
    rig.frame(frame);
    rig
}

fn card_reads(rig: &Rig) -> Vec<Value> {
    rig.t3.calls_to("t3_thread_read").into_iter().filter(|a| a["view"] == "activity" && a["limit"] == 1).collect()
}

#[test]
fn a_delegated_task_shows_as_a_card_where_t3_shows_it_and_links_to_it_say_its_title() {
    let result = format!("VERDICT: APPROVE\n\nS1 [nit] {}", "a".repeat(500));
    let mut rig = delegate_rig(40_000_000, true, "completed", &result);
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items.len(), 3, "{items:?}");
    let card = &items[1]["d"];
    assert_eq!(card["t"], "Sol review (round 1)");
    assert_eq!(card["s"], "completed");
    assert_eq!(card["at"], iso_seconds("2026-11-06T10:00:30Z"));
    // The scan reads 200 chars of it; the card reads more once (it ended), and shows 400.
    let body = card["b"].as_str().unwrap();
    assert!(body.starts_with("VERDICT: APPROVE\n\nS1 [nit] aaa"), "{body}");
    assert!(body.chars().count() > 300 && body.ends_with('…'), "{body}");
    assert!(str_of(&items[1]["x"]).starts_with("Sol review (round 1) (finished)\nVERDICT"), "{}", items[1]["x"]);
    let reads = card_reads(&rig);
    assert_eq!(reads.len(), 1);
    assert_eq!((reads[0]["afterPosition"].clone(), reads[0]["maxCharsPerItem"].clone()), (json!(0), json!(CARD_CHARS)));
    assert_eq!(items[2]["x"], "Sol is reviewing in “Sol review (round 1)”. Back in “Fix tests” after.");
    // Nothing new: it isn't read again.
    rig.t3.set("running", "2026-11-06T10:00:05Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(card_reads(&rig).len(), 1);
    assert_eq!(view_items(&rig)[1]["d"]["b"], json!(body));
}

#[test]
fn a_running_delegated_task_says_so_and_its_card_fills_in_once_it_ends() {
    let mut rig = delegate_rig(41_000_000, true, "running", "");
    rig.bridge.tick();
    let card = view_items(&rig)[1].clone();
    assert_eq!((card["d"]["s"].clone(), card["d"]["b"].clone()), (json!("running"), json!("")));
    assert_eq!(card["x"], "Sol review (round 1) (working)");
    // It ends: T3 tells the thread, which changes, and the card is read again.
    rig.t3.activity.lock().unwrap().get_mut("t1").unwrap()[1]["status"] = json!("completed");
    rig.t3.activity.lock().unwrap().get_mut("t1").unwrap()[1]["text"] = json!("VERDICT: APPROVE");
    rig.t3.set("running", "2026-11-06T10:01:00Z");
    rig.advance(5_000);
    rig.bridge.tick();
    let card = view_items(&rig)[1].clone();
    assert_eq!((card["d"]["s"].clone(), card["d"]["b"].clone()), (json!("completed"), json!("VERDICT: APPROVE")));
}

#[test]
fn a_compaction_shows_as_a_line_where_t3_shows_it_once_it_is_done() {
    let mut rig = Rig::new(43_000_000);
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["/compact", "after it"]));
    let activity = vec![
        json!({ "position": 0, "itemId": "m0", "type": "user_message", "status": "completed", "text": "/compact" }),
        json!({ "position": 1, "itemId": "c1", "type": "compaction", "status": "running", "title": "Context compacted", "text": null, "updatedAt": "2026-11-06T10:00:30Z" }),
        json!({ "position": 2, "itemId": "m2", "type": "assistant_message", "status": "completed", "text": "after it" }),
    ];
    rig.t3.activity.lock().unwrap().insert("t1".into(), activity);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "dc": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(view_items(&rig).len(), 2, "still under way");
    rig.t3.activity.lock().unwrap().get_mut("t1").unwrap()[1]["status"] = json!("completed");
    rig.t3.set("running", "2026-11-06T10:01:00Z");
    rig.advance(5_000);
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items.len(), 3, "{items:?}");
    assert_eq!(items[0]["x"], "/compact");
    assert_eq!(items[1], json!({ "r": "a", "x": "Context compacted", "rule": 1 }));
    assert_eq!(items[2]["x"], "after it");
}

/// A compaction of run `run`, as T3's read gives it.
fn compaction(position: u64, run: &str, status: &str) -> Value {
    json!({
        "position": position, "itemId": format!("c{position}"), "runId": run, "type": "compaction", "status": status,
        "title": "Context compacted", "text": null, "updatedAt": "2026-11-06T10:00:30Z",
    })
}

/// Thread t1 open in a game that draws rows and cards, with `activity` and the given runs.
fn compaction_rig(start_ms: i64, activity: Vec<Value>, runs: Value) -> Rig {
    let mut rig = fold_rig(start_ms, "completed", activity, runs);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "wk": 1, "dc": 1, "q": [{ "s": 3, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    rig
}

const COMPACTED: &str = "Context compacted";

#[test]
fn back_to_back_compactions_of_a_run_show_as_one_line_where_the_last_is() {
    let ask = |last: Value| vec![said(0, "user_message", "go"), compaction(1, "r1", "completed"), last];
    // T3 0.1.18 joins them; what the game doesn't draw (a failed one) is nothing between.
    let mut activity = ask(compaction(2, "r1", "failed"));
    activity.push(compaction(3, "r1", "completed"));
    activity.push(in_run(said(4, "assistant_message", "done"), "r1"));
    assert_eq!(texts(&compaction_rig(43_100_000, activity, json!([]))), ["go", COMPACTED, "done"]);
    // Another run's is a line of its own.
    assert_eq!(texts(&compaction_rig(43_200_000, ask(compaction(2, "r2", "completed")), json!([]))), ["go", COMPACTED, COMPACTED]);
    // So is one after something shown: a message, a row, a card or a notice.
    let task = json!({ "position": 2, "itemId": "task", "type": "subagent", "status": "completed", "title": "Review", "text": "ok", "updatedAt": "2026-11-06T10:00:30Z", "runId": "r1" });
    for between in [in_run(said(2, "assistant_message", "on it"), "r1"), in_run(tool_item(2, "Read", None), "r1"), task, notice(2, "Usage limit", "Usage limit reached")] {
        let mut activity = ask(between);
        activity.push(compaction(3, "r1", "completed"));
        let shown = texts(&compaction_rig(43_300_000, activity, json!([])));
        assert_eq!(shown.len(), 4, "{shown:?}");
        assert_eq!((shown[1].as_str(), shown[3].as_str()), (COMPACTED, COMPACTED));
    }
}

#[test]
fn compactions_read_apart_still_show_as_one_line() {
    // The second one ends after the first was shown.
    let activity = vec![said(0, "user_message", "go"), compaction(1, "r1", "completed"), compaction(2, "r1", "running")];
    let mut rig = compaction_rig(43_400_000, activity, json!([]));
    assert_eq!(texts(&rig), ["go", COMPACTED]);
    rig.t3.activity.lock().unwrap().get_mut("t1").unwrap()[2]["status"] = json!("completed");
    rig.t3.set("completed", "2026-11-06T10:04:00Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.scan.as_ref().unwrap().compactions, [1, 2]);
    assert_eq!(texts(&rig), ["go", COMPACTED]);

    // Both are before the messages shown, until earlier ones are.
    let mut activity = vec![said(0, "user_message", "go"), compaction(1, "r1", "completed"), compaction(2, "r1", "completed")];
    activity.extend((3..3 + VIEW_MESSAGES as u64).map(|p| in_run(said(p, "assistant_message", &format!("m{p}")), "r1")));
    let mut rig = compaction_rig(43_500_000, activity, json!([]));
    assert_eq!(texts(&rig)[0], "m3");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "wk": 1, "dc": 1, "q": [{ "s": 4, "t": "more" }] }));
    rig.bridge.tick();
    assert_eq!(texts(&rig)[..3], ["go", COMPACTED, "m3"]);
}

#[test]
fn a_finished_turn_folds_every_compaction_but_its_last() {
    let mut activity = a_turn();
    activity.pop();
    activity.insert(1, compaction(1, "r1", "completed"));
    activity.push(compaction(5, "r1", "completed"));
    activity.push(in_run(said(6, "assistant_message", "all done"), "r1"));
    for (n, item) in activity.iter_mut().enumerate() {
        item["position"] = json!(n);
    }
    let rig = compaction_rig(43_600_000, activity, json!([run_of("r1", "completed")]));
    let items = view_items(&rig);
    assert_eq!(texts(&rig), ["go", "Worked for 2m 47s", COMPACTED, "thinking it over", "working on it", "Read 1 file", COMPACTED, "all done"]);
    assert_eq!(items[2]["f"], items[1]["w"]["l"]);
    assert!(items[6]["f"].is_null() && items[7]["f"].is_null(), "{items:?}");

    // One before a steer folds too when the work is all after it, as in T3.
    let activity = vec![
        said(0, "user_message", "go"),
        compaction(1, "r1", "completed"),
        in_run(said(2, "user_message", "check too"), "r1"),
        in_run(tool_item(3, "Read", None), "r1"),
        compaction(4, "r1", "completed"),
        in_run(said(5, "assistant_message", "all done"), "r1"),
    ];
    let rig = compaction_rig(43_650_000, activity, json!([run_of("r1", "completed")]));
    let items = view_items(&rig);
    assert_eq!(items[2]["f"], items[1]["w"]["l"], "{items:?}");
    assert_eq!((items[1]["x"].as_str(), items[2]["x"].as_str(), items[3]["x"].as_str()), (Some("Worked for 2m 47s"), Some(COMPACTED), Some("check too")));

    // With nothing else to fold there is no row, and both show.
    let activity = vec![
        said(0, "user_message", "go"),
        compaction(1, "r1", "completed"),
        notice(2, "Usage limit", "Usage limit reached"),
        compaction(3, "r1", "completed"),
        in_run(said(4, "assistant_message", "all done"), "r1"),
    ];
    let rig = compaction_rig(43_700_000, activity, json!([run_of("r1", "completed")]));
    assert_eq!(texts(&rig), ["go", COMPACTED, "Usage limit reached", COMPACTED, "all done"]);
}

#[test]
fn without_an_addon_that_draws_cards_links_still_read_as_words_and_no_activity_is_read() {
    let mut rig = delegate_rig(42_000_000, false, "completed", "VERDICT: APPROVE");
    rig.bridge.tick();
    assert!(!rig.t3.calls_to("t3_thread_read").iter().any(is_scan));
    let items = view_items(&rig);
    assert_eq!(items.len(), 2);
    assert_eq!(items[1]["x"], "Sol is reviewing in a delegated task. Back in “Fix tests” after.");
}

// ---- pasted images ----

/// A rig whose game can show pictures, with an image on the clipboard (`w` x `h`, its PNG
/// `png_bytes` long) and Ctrl+V presses set by the test.
fn paste_rig(start_ms: i64, w: u32, h: u32, png_bytes: usize) -> (Rig, Arc<Mutex<(u64, i64)>>) {
    let mut rig = Rig::new(start_ms);
    let presses = Arc::new(Mutex::new((0u64, 0i64)));
    let read = Arc::clone(&presses);
    rig.bridge.presses = Box::new(move || *read.lock().unwrap());
    rig.bridge.clipboard = Box::new(move || Ok(vec![Clipped { png: vec![7; png_bytes], bitmap: Bitmap { width: w, height: h, rgba: vec![200; (w * h * 4) as usize] } }]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "im": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    (rig, presses)
}

/// You press Ctrl+V in WoW now.
fn press(rig: &Rig, presses: &Mutex<(u64, i64)>) {
    let mut p = presses.lock().unwrap();
    *p = (p.0 + 1, *rig.clock.lock().unwrap());
}

/// The outcome the game hears for command `s`.
fn outcome(rig: &Rig, s: u64) -> Value {
    rig.bridge.snapshot()["out"].as_array().into_iter().flatten().find(|o| o["s"] == s).cloned().unwrap_or(Value::Null)
}

#[test]
fn a_paste_right_after_ctrl_v_in_wow_shows_above_the_box_and_goes_with_the_message() {
    let (mut rig, presses) = paste_rig(50_000_000, 1920, 1080, 5000);
    rig.advance(2000);
    press(&rig, &presses);
    rig.advance(300);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "im": 1, "q": [{ "s": 2, "t": "paste", "d": "local:t1" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 2), json!({ "s": 2, "ok": true }));
    // Its small picture is in an image slot, named to the game process.
    let att = rig.bridge.snapshot()["att"].clone();
    assert_eq!(att, json!([{ "d": "local:t1", "i": 1, "w": 1920, "h": 1080, "f": 1, "tw": 142, "th": 80, "bf": 2, "bw": 1024, "bh": 576 }]));
    assert!(rig.written.lock().unwrap().images.contains_key(&1));
    assert!(rig.bridge.link.images_shown.contains(&1));
    assert!(rig.slot(2).contains("att={{d=\"local:t1\",i=1,"), "{}", rig.slot(2));

    // The message carries it: uploaded, then sent with T3's send for attachments.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 3, "t": "send", "e": "local", "id": "t1", "m": "what's this?" }] }));
    rig.bridge.tick();
    let prepared = rig.t3.calls_to("t3_attachment_prepare_upload");
    assert_eq!(prepared, vec![json!({ "upload": { "type": "image", "name": "pasted-image-1.png", "mimeType": "image/png", "sizeBytes": 5000 } })]);
    assert_eq!(rig.t3.uploads.lock().unwrap().clone(), vec![("/api/attachments/upload/token0".to_string(), "image/png".to_string(), 5000)]);
    let sends = rig.t3.calls_to("t3_thread_send_attachments");
    assert_eq!(sends, vec![json!({
        "threadId": "t1",
        "attachments": [{ "type": "image", "id": "pending-0", "name": "pasted-image-1.png", "mimeType": "image/png", "sizeBytes": 5000 }],
        "message": "what's this?",
    })]);
    assert!(rig.t3.calls_to("t3_thread_send").is_empty());
    assert!(rig.bridge.snapshot()["att"].is_null(), "sent: no longer above the box");
    assert!(rig.bridge.sent_messages.contains(&(3, "attachment:what's this?".to_string())), "its message is remembered for the view to name");

    // The next message has none: an ordinary send.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [{ "s": 4, "t": "send", "e": "local", "id": "t1", "m": "thanks" }] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 1);
    assert_eq!(rig.t3.calls_to("t3_thread_send_attachments").len(), 1);
}

/// A rig on T3 Code `version` that pasted an image into t1's box, sent `send` with it, and
/// had the game send it again.
fn sent_with_image(version: &'static str, send: &Value) -> (Rig, Arc<Mutex<(u64, i64)>>) {
    let (mut rig, presses) = paste_rig(50_000_000, 1920, 1080, 5000);
    rig.t3.versions.lock().unwrap().insert("local".to_string(), version);
    rig.advance(61_000);
    rig.bridge.tick();
    press(&rig, &presses);
    rig.advance(300);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "im": 1, "q": [{ "s": 2, "t": "paste", "d": "local:t1" }] }));
    rig.bridge.tick();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [send] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.attachment_messages.lock().unwrap().len(), 1);
    // Run, but the ack never reached the game before a /reload, or a crash rolled it back:
    // the new UI session draws it again.
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "im": 1, "q": [send] }));
    rig.advance(5000);
    rig.bridge.tick();
    (rig, presses)
}

#[test]
fn a_message_with_images_run_again_goes_to_t3_with_the_same_key_and_is_sent_once() {
    // Images alone: no words for an ordinary send to carry either.
    let send = json!({ "s": 3, "t": "send", "e": "local", "id": "t1" });
    let (mut rig, presses) = sent_with_image("0.1.17", &send);
    // The same uploads under the same key: T3 answers with the message it already sent.
    let sends = rig.t3.calls_to("t3_thread_send_attachments");
    assert_eq!(sends.len(), 2);
    assert_eq!(sends[0], sends[1]);
    assert!(sends[0]["clientRequestId"].as_str().unwrap().starts_with("t3wow:c1:3:"), "{}", sends[0]);
    assert_eq!(rig.t3.attachment_messages.lock().unwrap().len(), 1);
    assert_eq!(rig.t3.calls_to("t3_attachment_prepare_upload").len(), 1);

    // A crash gives the same numbers out again, to the same image pasted and sent the same
    // way: it goes out, under a key of its own.
    rig.advance(1000);
    press(&rig, &presses);
    rig.advance(300);
    rig.frame(json!({ "k": "c1", "u": "ui3", "n": 0, "l": 2, "im": 1, "q": [{ "s": 2, "t": "paste", "d": "local:t1" }] }));
    rig.bridge.tick();
    rig.frame(json!({ "k": "c1", "u": "ui3", "n": 0, "l": 3, "im": 1, "q": [send] }));
    rig.bridge.tick();
    let sends = rig.t3.calls_to("t3_thread_send_attachments");
    assert_eq!(sends.len(), 3);
    assert_ne!(sends[2]["clientRequestId"], sends[0]["clientRequestId"]);
    assert_eq!(rig.t3.attachment_messages.lock().unwrap().len(), 2);
    assert_eq!(rig.t3.calls_to("t3_attachment_prepare_upload").len(), 2);
}

#[test]
fn an_older_t3_gets_no_key_and_a_message_with_images_run_again_isnt_sent_again() {
    let (rig, _) = sent_with_image("0.1.16", &json!({ "s": 3, "t": "send", "e": "local", "id": "t1", "m": "what's this?" }));
    let sends = rig.t3.calls_to("t3_thread_send_attachments");
    assert_eq!(sends.len(), 1, "{sends:?}");
    assert!(sends[0]["clientRequestId"].is_null(), "{}", sends[0]);
    assert!(rig.t3.calls_to("t3_thread_send").is_empty(), "went again as words alone");
    assert!(rig.bridge.sent_messages.contains(&(3, "attachment:what's this?".to_string())));
}

#[test]
fn a_sent_image_shows_under_its_own_message_and_not_under_older_words_like_it() {
    let (mut rig, presses) = paste_rig(58_000_000, 1920, 1080, 5000);
    rig.bridge.set_painter(Some(Box::new(FakePainter::default())));
    // The same words said long before, with no image.
    let old = json!({ "position": 0, "messageId": "old", "type": "user_message", "text": "look", "updatedAt": "1970-01-01T10:00:00Z" });
    rig.t3.messages.lock().unwrap().insert("t1".into(), vec![old.clone()]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "im": 1, "q": [{ "s": 2, "t": "open", "e": "local", "id": "t1" }] }));
    rig.bridge.tick();
    press(&rig, &presses);
    rig.advance(200);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "im": 1, "q": [{ "s": 3, "t": "paste", "d": "local:t1" }] }));
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["att"][0]["bf"], 2);

    // Sent, but T3 doesn't show it yet: the older message doesn't take the picture.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "im": 1, "q": [{ "s": 4, "t": "send", "e": "local", "id": "t1", "m": "look" }] }));
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["att"].is_null());
    assert!(view_items(&rig).iter().all(|item| item["im"].is_null()), "{:?}", view_items(&rig));

    // T3 shows it: the large picture follows that message, with no second copy written.
    let written = rig.written.lock().unwrap().images.len();
    let new = json!({ "position": 2, "messageId": "mcp:new", "type": "user_message", "text": "look", "updatedAt": "1970-01-01T16:06:50Z" });
    rig.t3.messages.lock().unwrap().insert("t1".into(), vec![old.clone(), new.clone()]);
    rig.t3.set("completed", "1970-01-01T16:06:51Z");
    rig.advance(5_000);
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items.len(), 3, "{items:?}");
    assert_eq!(items[2], json!({ "r": "u", "x": "[Pasted image]", "im": { "f": 2, "w": 1024, "h": 576, "sm": 1 } }));
    assert_eq!(rig.written.lock().unwrap().images.len(), written);
    assert_eq!(rig.bridge.link.images[&2].key, "sent:local:t1:mcp:new:0");

    // A new game process still finds it: it's filed under the message now.
    rig.bridge.on_capture(CaptureMessage::Wow(Some("456@2".into())));
    rig.t3.set("completed", "1970-01-01T16:06:59Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(view_items(&rig)[2]["im"]["f"], 2);
    assert!(rig.bridge.link.images_shown.contains(&2), "named to the new game process");
}

#[test]
fn a_sent_image_whose_file_was_emptied_says_so_and_its_slot_is_never_named() {
    let (mut rig, presses) = paste_rig(60_000_000, 4, 4, 100);
    rig.bridge.set_painter(Some(Box::new(FakePainter::default())));
    rig.t3.messages.lock().unwrap().insert("t1".into(), Vec::new());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "im": 1, "q": [{ "s": 2, "t": "open", "e": "local", "id": "t1" }] }));
    rig.bridge.tick();
    press(&rig, &presses);
    rig.advance(200);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "im": 1, "q": [{ "s": 3, "t": "paste", "d": "local:t1" }] }));
    rig.bridge.tick();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "im": 1, "q": [{ "s": 4, "t": "send", "e": "local", "id": "t1", "m": "" }] }));
    rig.bridge.tick();
    let new = json!({ "position": 0, "messageId": "mcp:new", "type": "user_message", "text": "", "updatedAt": "1970-01-01T16:40:10Z" });
    rig.t3.messages.lock().unwrap().insert("t1".into(), vec![new]);
    rig.t3.set("completed", "1970-01-01T16:40:11Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(view_items(&rig)[0]["im"]["f"], 2);

    // A reinstall empties the file while the companion runs, with the thread unchanged in
    // T3; then a new game process.
    rig.written.lock().unwrap().images.remove(&2);
    rig.bridge.republish();
    rig.bridge.on_capture(CaptureMessage::Wow(Some("456@2".into())));
    rig.advance(5_000);
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items, vec![json!({ "r": "u", "x": "|cff808080[Pasted image] (couldn't be loaded)|r", "lost": 1 })], "no empty bubble, and no slot named");
    assert!(!rig.bridge.link.images_shown.contains(&2), "the game must never ask for the blank file");
    // The new game's window connects, and the update reaches it.
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "im": 1, "q": [] }));
    rig.advance(2_000);
    rig.bridge.tick();
    assert!(rig.written.lock().unwrap().slots.values().any(|lua| lua.contains("lost=1")), "the update says so");
}

#[test]
fn a_page_whose_file_was_emptied_is_drawn_again_in_another_slot() {
    let (mut rig, painter) = picture_rig(61_000_000, "<p>chart</p>");
    rig.bridge.tick();
    assert_eq!(view_items(&rig)[1]["im"]["f"], 1);

    // Emptied while this game process may already have asked for slot 1: it isn't used again.
    rig.written.lock().unwrap().images.remove(&1);
    rig.t3.set("completed", "2026-11-06T10:00:09Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(painter.calls().len(), 2);
    assert_eq!(view_items(&rig)[1]["im"]["f"], 2);
}

#[test]
fn an_image_sent_with_no_words_is_only_its_picture_and_other_blank_messages_stay() {
    let (mut rig, presses) = paste_rig(59_000_000, 4, 4, 100);
    rig.bridge.set_painter(Some(Box::new(FakePainter::default())));
    let blank = json!({ "position": 0, "messageId": "blank", "type": "user_message", "text": "", "updatedAt": "1970-01-01T10:00:00Z" });
    rig.t3.messages.lock().unwrap().insert("t1".into(), vec![blank.clone()]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "im": 1, "q": [{ "s": 2, "t": "open", "e": "local", "id": "t1" }] }));
    rig.bridge.tick();
    press(&rig, &presses);
    rig.advance(200);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "im": 1, "q": [{ "s": 3, "t": "paste", "d": "local:t1" }] }));
    rig.bridge.tick();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "im": 1, "q": [{ "s": 4, "t": "send", "e": "local", "id": "t1", "m": "" }] }));
    rig.bridge.tick();
    let new = json!({ "position": 2, "messageId": "mcp:new", "type": "user_message", "text": "", "updatedAt": "1970-01-01T16:23:30Z" });
    rig.t3.messages.lock().unwrap().insert("t1".into(), vec![blank, new]);
    rig.t3.set("completed", "1970-01-01T16:23:31Z");
    rig.advance(5_000);
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(items[0]["x"], "", "a blank message with no picture stays");
    assert_eq!(items[1], json!({ "r": "u", "x": "[Pasted image]", "im": { "f": 2, "w": 4, "h": 4, "sm": 1 } }));
}

#[test]
fn ctrl_v_is_looked_for_only_while_the_window_is_open() {
    let mut rig = Rig::new(60_000_000);
    let armed = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&armed);
    rig.bridge.arm_keys = Box::new(move |on| log.lock().unwrap().push(on));
    let states = [
        json!({ "o": true, "f": false }),
        json!({ "o": true, "f": true }),
        json!({ "o": true, "f": false }),
        json!({ "o": false, "f": true }),
        // This addon doesn't say whether you're typing; an older one does, and it doesn't matter.
        json!({ "o": true }),
        json!({ "o": false }),
    ];
    for (i, state) in states.iter().enumerate() {
        let s = i as u64 + 1;
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": s, "q": [{ "s": s, "t": "ui", "o": state["o"], "f": state["f"] }] }));
        rig.bridge.tick();
    }
    assert_eq!(*armed.lock().unwrap(), [true, true, true, false, true, false]);
}

#[test]
fn a_paste_refused_while_macos_may_hide_the_keys_says_how_to_let_them_through() {
    let (mut rig, presses) = paste_rig(51_500_000, 4, 4, 100);
    rig.bridge.keys_hidden = Box::new(|| true);
    let paste = |rig: &mut Rig, s: u64| {
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": s, "t": "paste", "d": "mac:t1" }] }));
        rig.bridge.tick();
        outcome(rig, s)
    };
    let refused = paste(&mut rig, 2);
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["x"], crate::app::shown(KEYS_HIDDEN));
    #[cfg(target_os = "macos")]
    assert!(refused["x"].as_str().unwrap().contains("Input Monitoring"));
    // A press that was seen pastes all the same: this is only what a refusal says.
    press(&rig, &presses);
    rig.advance(200);
    assert_eq!(paste(&mut rig, 3)["ok"], true);
}

#[test]
fn no_addon_can_paste_without_your_ctrl_v_and_each_press_pastes_once() {
    let (mut rig, presses) = paste_rig(51_000_000, 4, 4, 100);
    let paste = |rig: &mut Rig, s: u64| {
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": s, "t": "paste", "d": "mac:t1" }] }));
        rig.bridge.tick();
        outcome(rig, s)
    };
    // No Ctrl+V at all: another addon drew it.
    let refused = paste(&mut rig, 2);
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["x"], UNPROVEN_PASTE);
    // A Ctrl+V long before: refused too.
    press(&rig, &presses);
    rig.advance(PASTE_PRESS_MS + 1000);
    assert_eq!(paste(&mut rig, 3)["ok"], false);
    // Right after one: taken, once.
    press(&rig, &presses);
    rig.advance(200);
    assert_eq!(paste(&mut rig, 4)["ok"], true);
    rig.advance(200);
    assert_eq!(paste(&mut rig, 5)["x"], UNPROVEN_PASTE, "that press was used");
    // A paste drawn before the press it would ride on (the frame was read first).
    let count = presses.lock().unwrap().0;
    *presses.lock().unwrap() = (count + 1, *rig.clock.lock().unwrap() + 1);
    assert_eq!(paste(&mut rig, 6)["ok"], false);
    assert_eq!(rig.bridge.snapshot()["att"].as_array().map(Vec::len), Some(1));
    // Removing one needs no press: it only takes back what you pasted.
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 7, "t": "unpaste", "d": "mac:t1", "i": 1 }] }));
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["att"].is_null());
}

#[test]
fn a_paste_reads_the_frame_time_not_when_a_slow_t3_let_it_run() {
    let (mut rig, presses) = paste_rig(52_000_000, 4, 4, 100);
    press(&rig, &presses);
    rig.advance(300);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "paste", "d": "new" }] }));
    // The worker was busy with a slow request: the command runs much later.
    rig.advance(PASTE_PRESS_MS * 3);
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 2)["ok"], true);
}

#[test]
fn a_new_thread_starts_with_its_pasted_images_and_a_failed_send_keeps_them() {
    let (mut rig, presses) = paste_rig(53_000_000, 4, 4, 100);
    for s in 2..4 {
        press(&rig, &presses);
        rig.advance(100);
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": s, "t": "paste", "d": "new" }] }));
        rig.bridge.tick();
    }
    assert_eq!(rig.bridge.snapshot()["att"].as_array().map(Vec::len), Some(2));
    // The launch fails: what was uploaded is given back, and the images stay for another try.
    rig.t3.failing.lock().unwrap().insert("t3_thread_launch".into(), "T3 is busy".into());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 4, "t": "new", "e": "local", "m": "" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 4)["ok"], false);
    let discarded: Vec<Value> = rig.t3.calls_to("t3_attachment_discard").iter().map(|a| a["attachmentId"].clone()).collect();
    assert_eq!(discarded, vec![json!("pending-0"), json!("pending-1")]);
    assert_eq!(rig.bridge.snapshot()["att"].as_array().map(Vec::len), Some(2));
    // Again, and it starts: images only, so it gets a title of its own.
    rig.t3.failing.lock().unwrap().clear();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [{ "s": 5, "t": "new", "e": "local", "m": "" }] }));
    rig.bridge.tick();
    let launched = rig.t3.calls_to("t3_thread_launch").last().cloned().unwrap();
    assert_eq!(launched["title"], "Pasted image");
    assert!(launched["message"].is_null());
    let ids: Vec<Value> = launched["attachments"].as_array().unwrap().iter().map(|a| a["id"].clone()).collect();
    assert_eq!(ids, vec![json!("pending-2"), json!("pending-3")]);
    assert_eq!(outcome(&rig, 5)["id"], "new1");
    assert!(rig.bridge.snapshot()["att"].is_null());
}

#[test]
fn a_failed_upload_sends_nothing_and_says_why() {
    let (mut rig, presses) = paste_rig(54_000_000, 4, 4, 100);
    press(&rig, &presses);
    rig.advance(100);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "paste", "d": ":t1" }] }));
    rig.bridge.tick();
    rig.t3.failing.lock().unwrap().insert("upload".into(), "T3 refused the image (413): too large".into());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 3, "t": "send", "id": "t1", "m": "look" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 3)["x"], "couldn't upload the image: T3 refused the image (413): too large");
    assert!(rig.t3.calls_to("t3_thread_send_attachments").is_empty());
    assert!(rig.t3.calls_to("t3_thread_send").is_empty(), "not sent without its image");
    assert_eq!(rig.t3.calls_to("t3_attachment_discard").len(), 1);
    assert_eq!(rig.bridge.snapshot()["att"].as_array().map(Vec::len), Some(1));
}

/// T3 sends attachments only to its own threads: its send for them takes no machine, and a
/// launch on a linked one refuses them. The game says so before anything is uploaded.
#[test]
fn pasted_images_for_a_thread_on_another_machine_are_refused_before_any_upload() {
    let (mut rig, presses) = paste_rig(54_500_000, 4, 4, 100);
    for (s, draft) in [(2, "mac:t1"), (3, "new")] {
        press(&rig, &presses);
        rig.advance(100);
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": s, "q": [{ "s": s, "t": "paste", "d": draft }] }));
        rig.bridge.tick();
    }
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [{ "s": 4, "t": "send", "e": "mac", "id": "t1", "m": "look" }, { "s": 5, "t": "new", "e": "mac", "p": "p1", "m": "look" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 4), json!({ "s": 4, "ok": false, "x": "T3 can't send pasted images to a thread on another machine: their × takes them back" }));
    assert_eq!(outcome(&rig, 5), json!({ "s": 5, "ok": false, "x": "T3 can't start a thread on another machine with pasted images: their × takes them back" }));
    for tool in ["t3_attachment_prepare_upload", "t3_thread_send_attachments", "t3_thread_send", "t3_thread_launch"] {
        assert!(rig.t3.calls_to(tool).is_empty(), "{tool} was called");
    }
    assert!(rig.t3.uploads.lock().unwrap().is_empty());
    assert_eq!(rig.bridge.snapshot()["att"].as_array().map(Vec::len), Some(2), "the images stay");
}

#[test]
fn image_files_copied_together_paste_together_as_many_as_fit() {
    let (mut rig, presses) = paste_rig(55_500_000, 4, 4, 100);
    let image = |w: u32| Clipped { png: vec![1; 10], bitmap: Bitmap { width: w, height: 2, rgba: vec![0; (w * 2 * 4) as usize] } };
    let last_note = |rig: &Rig| str_of(&rig.bridge.snapshot()["notes"].as_array().unwrap().last().unwrap()["x"]).to_string();
    // Three files copied in Explorer: three images, in the order copied, from one Ctrl+V.
    rig.bridge.clipboard = Box::new(move || Ok(vec![image(1), image(2), image(3)]));
    press(&rig, &presses);
    rig.advance(100);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "paste", "d": "new" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 2), json!({ "s": 2, "ok": true }));
    let widths: Vec<Value> = rig.bridge.snapshot()["att"].as_array().unwrap().iter().map(|a| a["w"].clone()).collect();
    assert_eq!(widths, [json!(1), json!(2), json!(3)]);
    assert_eq!(last_note(&rig), "3 images pasted.");
    // Seven more: five fit, and the window says the rest didn't.
    rig.bridge.clipboard = Box::new(move || Ok((0..7).map(|_| image(4)).collect()));
    press(&rig, &presses);
    rig.advance(100);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 3, "t": "paste", "d": "new" }] }));
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["att"].as_array().map(Vec::len), Some(MAX_PASTED));
    assert_eq!(last_note(&rig), "5 of the 7 images pasted: a message takes 8 at most.");
    // Copied files of which none is an image: the reason, not "no image".
    rig.bridge.clipboard = Box::new(|| Err("the copied file isn't an image (PNG, JPEG, GIF, BMP or TIFF)".into()));
    press(&rig, &presses);
    rig.advance(100);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [{ "s": 4, "t": "paste", "d": "mac:t1" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 4)["x"], "the copied file isn't an image (PNG, JPEG, GIF, BMP or TIFF)");
}

#[test]
fn pastes_stop_at_eight_need_an_image_and_follow_the_tray_setting() {
    let (mut rig, presses) = paste_rig(55_000_000, 4, 4, 100);
    for s in 2..=10 {
        press(&rig, &presses);
        rig.advance(100);
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": s, "t": "paste", "d": "new" }] }));
        rig.bridge.tick();
    }
    assert_eq!(rig.bridge.snapshot()["att"].as_array().map(Vec::len), Some(MAX_PASTED));
    assert_eq!(outcome(&rig, 10)["x"], "a message takes 8 images at most");

    rig.bridge.clipboard = Box::new(|| Ok(Vec::new()));
    press(&rig, &presses);
    rig.advance(100);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 11, "t": "paste", "d": "mac:t1" }] }));
    rig.bridge.tick();
    assert_eq!(outcome(&rig, 11)["x"], NO_IMAGE);

    // Read-only: no paste (it would only be sent), but taking one back still works.
    rig.bridge.set_trust(Trust::ReadOnly);
    press(&rig, &presses);
    rig.advance(100);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [{ "s": 12, "t": "paste", "d": "mac:t1" }, { "s": 13, "t": "unpaste", "d": "new", "i": 1 }] }));
    rig.bridge.tick();
    #[cfg(not(target_os = "macos"))]
    assert!(str_of(&outcome(&rig, 12)["x"]).starts_with("blocked by the T3 WoW tray setting"));
    // A Mac: the menu bar app names its own setting; tests run as `t3wow run`, which has no
    // menu, so the reason names the setting in the config file.
    #[cfg(target_os = "macos")]
    {
        assert!(str_of(&outcome(&rig, 12)["x"]).starts_with("blocked by T3 WoW's setting \"Commands from the game\" (gameCommands in its config.json)"));
        assert_eq!(TRUST_SETTING.0, "the T3 WoW menu bar setting \"Commands from the game\"");
    }
    assert_eq!(rig.bridge.snapshot()["att"].as_array().map(Vec::len), Some(MAX_PASTED - 1));
}

#[test]
fn pasted_images_go_with_the_sign_in_and_the_game_process_they_came_from() {
    let (mut rig, presses) = paste_rig(56_000_000, 4, 4, 100);
    press(&rig, &presses);
    rig.advance(100);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "paste", "d": "new" }] }));
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["att"].is_array());
    // A /reload keeps them: the game shows them again from the next update.
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "im": 1, "q": [{ "s": 3, "t": "hello", "o": false }] }));
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["att"].is_array());
    // WoW restarted: gone.
    rig.bridge.on_capture(CaptureMessage::Wow(Some("456@2".into())));
    assert!(rig.bridge.snapshot()["att"].is_null());
    // And so with another sign-in.
    press(&rig, &presses);
    rig.frame(json!({ "k": "c1", "u": "ui3", "n": 0, "l": 1, "im": 1, "q": [{ "s": 4, "t": "paste", "d": "new" }] }));
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["att"].is_array());
    rig.bridge.set_login("another-t3");
    assert!(rig.bridge.snapshot()["att"].is_null());
}

#[test]
fn without_pictures_in_the_game_a_paste_still_works_with_no_small_picture() {
    let mut rig = Rig::new(57_000_000);
    rig.bridge.presses = Box::new(|| (1, 57_000_050));
    rig.bridge.clipboard = Box::new(|| Ok(vec![Clipped { png: vec![1; 10], bitmap: Bitmap { width: 2, height: 2, rgba: vec![0; 16] } }]));
    rig.advance(100);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "paste", "d": "new" }] }));
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["att"], json!([{ "d": "new", "i": 1, "w": 2, "h": 2 }]));
    assert!(rig.written.lock().unwrap().images.is_empty());
    // The game is only told it can paste where the clipboard can be read.
    #[cfg(any(windows, target_os = "macos"))]
    assert_eq!(rig.bridge.snapshot()["pi"], true);
    #[cfg(not(any(windows, target_os = "macos")))]
    assert!(rig.bridge.snapshot().get("pi").is_none());
}

/// What T3 says a machine offers, in the shape it answers (see the probe in the PR).
fn capabilities() -> Value {
    json!({
        "runtimeMode": "full-access",
        "providers": [
            { "providerInstanceId": "codex", "displayName": "Codex", "constraints": [], "models": [
                { "id": "gpt-6.3-astra", "options": [
                    { "id": "reasoningEffort", "values": ["low", "medium", "high", "xhigh", "max", "ultra", "persistent"] },
                ] },
                { "id": "gpt-luna", "options": [
                    { "id": "reasoningEffort", "values": ["low", "medium"], "default": "medium" },
                    { "id": "serviceTier", "values": ["default", "priority"], "default": "default" },
                ] },
            ] },
            { "providerInstanceId": "claudeAgent", "displayName": "Claude", "constraints": [], "models": [
                { "id": "claude-opus", "label": "Claude Opus", "options": [
                    { "id": "effort", "values": ["low", "high"], "default": "medium" },
                    { "id": "fastMode", "values": [false, true] },
                ] },
                { "id": "claude-haiku", "label": "Claude Haiku", "options": [{ "id": "effort", "values": ["low"], "default": "low" }] },
            ] },
            { "providerInstanceId": "picky", "displayName": "Picky", "constraints": [], "runtimeModes": ["approval-required"], "models": [{ "id": "only", "label": "Only" }] },
            // Disabled ones still list models.
            { "providerInstanceId": "grok", "displayName": "Grok", "constraints": ["Provider instance is disabled."], "models": [{ "id": "grok-build" }] },
            { "providerInstanceId": "empty", "displayName": "Empty", "constraints": [], "models": [] },
        ],
    })
}

/// A rig whose machines have been read once, with the window open.
fn rig_with_catalog(start_ms: i64) -> Rig {
    let mut rig = Rig::new(start_ms);
    *rig.t3.capabilities.lock().unwrap() = capabilities();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    rig
}

#[test]
fn known_models_go_by_one_style_of_name_and_new_ones_by_what_t3_calls_them() {
    let listed = |model: Value| {
        let capabilities = json!({ "providers": [{ "providerInstanceId": "p", "constraints": [], "models": [model] }] });
        str_of(&compact_providers(&capabilities)[0]["m"][0]["t"]).to_string()
    };
    assert_eq!(listed(json!({ "id": "gpt-6.1-sol" })), "GPT-6.1 Sol", "T3 gives it no label");
    assert_eq!(listed(json!({ "id": "claude-opus-5-5", "label": "something else" })), "Claude Opus 5.5");
    assert_eq!(listed(json!({ "id": "brand-new", "label": "Brand New 1" })), "Brand New 1", "not ours: T3's label");
    assert_eq!(listed(json!({ "id": "brand-new" })), "brand-new", "no label either: its id");

    // A thread on a model the short list leaves out, and the handoff line's name for one.
    let thread = |model: &str| json!({ "model": model, "providerInstanceId": "codex", "runtimeMode": "auto" });
    assert_eq!(thread_settings(&thread("gpt-6-sol"), None).unwrap()["mt"], "GPT-6 Sol");
    assert!(thread_settings(&thread("brand-new"), None).unwrap()["mt"].is_null());
    let rig = Rig::new(40_000_000);
    assert_eq!(rig.bridge.model_name("e", &json!("codex"), &json!("gpt-6-sol")), "GPT-6 Sol");
    assert_eq!(rig.bridge.model_name("e", &json!("codex"), &json!("brand-new")), "brand-new");
}

#[test]
fn the_game_hears_what_each_machine_offers_and_a_new_threads_default_permissions() {
    let rig = rig_with_catalog(40_000_000);
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["sel"], true);
    let models = snapshot["models"].as_array().unwrap();
    let on_local: Vec<&str> = models.iter().filter(|p| p["e"] == 1).map(|p| str_of(&p["id"])).collect();
    assert_eq!(on_local, ["codex", "claudeAgent", "picky"], "disabled and empty providers stay out");
    let on_mac: Vec<&str> = models.iter().filter(|p| p["e"] == 2).map(|p| str_of(&p["id"])).collect();
    assert_eq!(on_mac, ["codex", "claudeAgent", "picky"]);
    assert_eq!(snapshot["envs"][0]["dm"], "full-access");

    let claude = models.iter().find(|p| p["id"] == "claudeAgent" && p["e"] == 1).unwrap();
    assert_eq!(claude["t"], "Claude");
    assert_eq!(claude["m"][0], json!({ "id": "claude-opus", "t": "Claude Opus", "o": "effort", "ef": ["low", "high"] }));
    assert!(claude["rm"].is_null(), "a provider with no list takes every mode");
    let codex = models.iter().find(|p| p["id"] == "codex" && p["e"] == 1).unwrap();
    assert_eq!(codex["m"][0], json!({
        "id": "gpt-6.3-astra", "t": "GPT-6.3 Astra", "o": "reasoningEffort",
        "ef": ["low", "medium", "high", "xhigh", "max", "ultra", "persistent"]
    }));
    assert_eq!(codex["m"][1]["t"], "gpt-luna", "a model with no label goes by its id");
    assert_eq!(codex["m"][1]["o"], "reasoningEffort");
    let picky = models.iter().find(|p| p["id"] == "picky" && p["e"] == 1).unwrap();
    assert_eq!(picky["rm"], json!(["approval-required"]));
    assert!(picky["m"][0]["ef"].is_null(), "no efforts to list");
}

#[test]
fn what_a_machine_offers_is_read_every_few_minutes_and_a_failed_read_keeps_the_last() {
    let mut rig = rig_with_catalog(41_000_000);
    // One read a machine, though the machines were read twice.
    assert_eq!(rig.t3.calls_to("orchestrator_capabilities").len(), 2);
    assert!(rig.t3.calls_to("orchestrator_capabilities").iter().any(|a| a["environmentId"] == "mac"));
    rig.advance(CATALOG_TTL_MS);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("orchestrator_capabilities").len(), 4);

    rig.t3.failing.lock().unwrap().insert("orchestrator_capabilities".into(), "no such tool".into());
    rig.advance(CATALOG_TTL_MS);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("orchestrator_capabilities").len(), 6);
    assert!(!rig.bridge.snapshot()["models"].as_array().unwrap().is_empty(), "lost what it knew");
    // Not asked again every minute.
    rig.advance(61_000);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("orchestrator_capabilities").len(), 6);
}

#[test]
fn what_a_machine_offers_goes_when_it_is_unlinked_or_the_t3_changes() {
    let mut rig = rig_with_catalog(42_000_000);
    *rig.t3.links.lock().unwrap() = json!([]);
    rig.advance(61_000);
    rig.bridge.tick();
    let models = rig.bridge.snapshot()["models"].clone();
    assert!(models.as_array().unwrap().iter().all(|p| p["e"] == 1), "{models}");
    rig.bridge.set_login("another");
    assert!(rig.bridge.snapshot()["models"].is_null());
}

#[test]
fn a_model_named_in_a_message_reads_as_its_name_when_the_machine_has_it() {
    let mut rig = Rig::new(43_500_000);
    *rig.t3.capabilities.lock().unwrap() = capabilities();
    let said = "Asking model:claudeAgent/claude-opus, not model:claudeAgent/gone or model:nobody/x.\n\n\
                | Who | Why |\n|---|---|\n| model:codex/gpt-luna | `model:codex/gpt-luna` |";
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["delegate to (model:codex/gpt-luna)(fast)", said]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items[0]["x"], "delegate to (gpt-luna)(fast)");
    assert_eq!(items[0]["cx"], "delegate to (model:codex/gpt-luna)(fast)", "copying keeps T3's text");
    let x = str_of(&items[1]["x"]);
    assert!(x.starts_with("Asking Claude Opus, not model:claudeAgent/gone or model:nobody/x."), "{x}");
    assert!(str_of(&items[1]["cx"]).starts_with("Asking model:claudeAgent/claude-opus, not"), "{}", items[1]["cx"]);
    // A table's cells are named too; code keeps the reference.
    let table = items[1]["g"].as_array().unwrap().iter().find(|s| s["t"].is_array()).unwrap();
    assert_eq!(table["t"][1], json!(["gpt-luna", "model:codex/gpt-luna"]));
    assert!(!rig.bridge.snapshot().to_string().contains('\u{5}'), "a mark left in");
}

#[test]
fn the_copy_box_keeps_a_model_reference_with_the_marks_drawn_for_emoji() {
    let mut rig = Rig::new(43_500_000);
    *rig.t3.capabilities.lock().unwrap() = capabilities();
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["✅ ask model:codex/gpt-luna 🚀 now"]));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items[0]["x"], "✓ ask gpt-luna now");
    assert_eq!(items[0]["cx"], "✓ ask model:codex/gpt-luna now");
}

#[test]
fn a_provider_says_its_driver_when_that_isnt_its_id() {
    let capabilities = json!({ "providers": [
        { "providerInstanceId": "claudeAgent", "driverKind": "claudeAgent", "displayName": "Claude", "constraints": [], "models": [{ "id": "a" }] },
        { "providerInstanceId": "work", "driverKind": "claudeAgent", "displayName": "Work", "constraints": [], "models": [{ "id": "a" }] },
    ] });
    let providers = compact_providers(&capabilities);
    assert!(providers[0]["dk"].is_null(), "the same as its id");
    assert_eq!(providers[1]["dk"], "claudeAgent");
}

#[test]
fn the_open_thread_says_what_it_runs_on_even_if_t3_wont_say_its_effort() {
    let mut rig = rig_with_catalog(43_000_000);
    {
        let mut threads = rig.t3.threads.lock().unwrap();
        threads[0]["providerInstanceId"] = json!("claudeAgent");
        threads[0]["model"] = json!("claude-opus");
        threads[0]["runtimeMode"] = json!("auto");
    }
    rig.t3.configs.lock().unwrap().insert("t1".into(), json!({
        "modelSelection": { "instanceId": "claudeAgent", "model": "claude-opus", "options": [{ "id": "effort", "value": "high" }, { "id": "fastMode", "value": false }] },
        "runtimeMode": "approval-required",
    }));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "open", "e": "local", "id": "t1" }] }));
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["view"]["cfg"], json!({ "pv": "claudeAgent", "m": "claude-opus", "ef": "high", "rm": "approval-required" }));

    // Without T3's read of its settings, the thread's own read still names the model.
    rig.t3.failing.lock().unwrap().insert("t3_thread_configure".into(), "no such tool".into());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 3, "t": "refresh" }] }));
    rig.advance(5_000);
    rig.bridge.tick();
    let view = rig.bridge.snapshot()["view"].clone();
    assert_eq!(view["cfg"], json!({ "pv": "claudeAgent", "m": "claude-opus", "rm": "auto" }));
    assert_eq!(view["id"], "t1", "the conversation is still shown");
}

#[test]
fn a_new_thread_starts_on_the_picks_and_on_t3s_defaults_for_the_rest() {
    let mut rig = rig_with_catalog(44_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 2, "t": "new", "e": "mac", "m": "All picked", "pv": "claudeAgent", "md": "claude-opus", "ef": "high", "rm": "approval-required" },
        { "s": 3, "t": "new", "e": "mac", "m": "Only a model", "pv": "codex", "md": "gpt-luna" },
        { "s": 4, "t": "new", "e": "mac", "m": "Nothing picked" },
    ] }));
    rig.bridge.tick();
    let launches = rig.t3.calls_to("t3_thread_launch");
    assert_eq!(launches[0]["modelSelection"], json!({ "instanceId": "claudeAgent", "model": "claude-opus", "options": [{ "id": "effort", "value": "high" }] }));
    assert_eq!(launches[0]["runtimeMode"], "approval-required");
    assert_eq!(launches[0]["message"], "All picked");
    assert_eq!(launches[1]["modelSelection"], json!({ "instanceId": "codex", "model": "gpt-luna" }));
    assert!(launches[1]["runtimeMode"].is_null(), "{}", launches[1]);
    assert!(launches[2]["modelSelection"].is_null() && launches[2]["runtimeMode"].is_null(), "{}", launches[2]);
}

#[test]
fn a_permission_mode_or_effort_it_cant_name_starts_nothing() {
    let mut rig = rig_with_catalog(45_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 2, "t": "new", "e": "mac", "m": "Oops", "rm": "root" },
        { "s": 3, "t": "new", "e": "mac", "m": "Oops", "pv": "claudeAgent", "md": "claude-opus", "ef": "nonsense" },
    ] }));
    rig.bridge.tick();
    assert!(rig.t3.calls_to("t3_thread_launch").is_empty(), "started at T3's default instead");
    let out = rig.bridge.snapshot()["out"].clone();
    assert_eq!(out[0]["ok"], false);
    assert_eq!(out[0]["x"], "unknown permission mode \"root\"");
    assert_eq!(out[1]["x"], "claude-opus has no effort \"nonsense\"");
}

#[test]
fn changing_a_threads_effort_keeps_its_other_options_and_a_new_model_starts_clean() {
    let mut rig = rig_with_catalog(46_000_000);
    rig.t3.configs.lock().unwrap().insert("t1".into(), json!({
        "modelSelection": { "instanceId": "claudeAgent", "model": "claude-opus", "options": [{ "id": "effort", "value": "high" }, { "id": "fastMode", "value": true }] },
        "runtimeMode": "auto",
    }));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "model", "e": "mac", "id": "t1", "pv": "claudeAgent", "md": "claude-opus", "ef": "low" }] }));
    rig.bridge.tick();
    let sets: Vec<Value> = rig.t3.calls_to("t3_thread_configure").into_iter().filter(|a| a["modelSelection"].is_object()).collect();
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0]["environmentId"], "mac");
    assert_eq!(sets[0]["threadId"], "t1");
    let mut options = sets[0]["modelSelection"]["options"].as_array().unwrap().clone();
    options.sort_by_key(|o| str_of(&o["id"]).to_string());
    assert_eq!(options, vec![json!({ "id": "effort", "value": "low" }), json!({ "id": "fastMode", "value": true })]);

    // Another model: its options are its own (fast mode may not exist there).
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 3, "t": "model", "e": "mac", "id": "t1", "pv": "claudeAgent", "md": "claude-haiku", "ef": "low" }] }));
    rig.bridge.tick();
    let sets: Vec<Value> = rig.t3.calls_to("t3_thread_configure").into_iter().filter(|a| a["modelSelection"].is_object()).collect();
    assert_eq!(sets[1]["modelSelection"], json!({ "instanceId": "claudeAgent", "model": "claude-haiku", "options": [{ "id": "effort", "value": "low" }] }));
}

#[test]
fn a_thread_moved_to_another_provider_takes_that_providers_effort_option_and_none_of_the_old_ones() {
    let mut rig = rig_with_catalog(46_500_000);
    rig.t3.configs.lock().unwrap().insert("t1".into(), json!({
        "modelSelection": { "instanceId": "claudeAgent", "model": "claude-opus", "options": [{ "id": "effort", "value": "low" }, { "id": "fastMode", "value": true }] },
        "runtimeMode": "auto",
    }));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "model", "e": "mac", "id": "t1", "pv": "codex", "md": "gpt-luna", "ef": "low" }] }));
    rig.bridge.tick();
    let sets: Vec<Value> = rig.t3.calls_to("t3_thread_configure").into_iter().filter(|a| a["modelSelection"].is_object()).collect();
    assert_eq!(sets[0]["modelSelection"], json!({ "instanceId": "codex", "model": "gpt-luna", "options": [{ "id": "reasoningEffort", "value": "low" }] }));
}

#[test]
fn the_first_message_on_a_new_provider_has_the_handoff_line_and_a_new_model_on_the_same_one_doesnt() {
    let mut rig = rig_with_catalog(46_700_000);
    let message = |position: u64, kind: &str, run: &str| json!({ "position": position, "type": kind, "text": format!("m{position}"), "runId": run });
    let run = |id: &str, provider: &str, model: &str| json!({ "runId": id, "providerInstanceId": provider, "model": model });
    rig.t3.messages.lock().unwrap().insert("t1".into(), vec![
        message(0, "user_message", "r1"), message(1, "assistant_message", "r1"),
        // Another model on the same provider: no line.
        message(2, "user_message", "r2"), message(3, "assistant_message", "r2"),
        // Another provider, with a model the machine doesn't list.
        message(4, "user_message", "r3"), message(5, "assistant_message", "r3"),
        // And back: named as the machine names it.
        message(6, "user_message", "r4"),
        // A run T3 didn't list: passed over, no line.
        message(7, "assistant_message", "gone"),
    ]);
    *rig.t3.runs.lock().unwrap() = json!([
        run("r4", "claudeAgent", "claude-opus"), run("r3", "codex", "unlisted-model"),
        run("r2", "claudeAgent", "claude-haiku"), run("r1", "claudeAgent", "claude-opus"),
    ]);
    rig.t3.threads.lock().unwrap()[0]["itemCount"] = json!(8);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "open", "e": "local", "id": "t1" }] }));
    rig.advance(5_000);
    rig.bridge.tick();
    let view = rig.bridge.snapshot()["view"].clone();
    let lines: Vec<(&str, &Value)> = view["items"].as_array().unwrap().iter().map(|i| (str_of(&i["x"]), &i["ho"])).filter(|(_, ho)| !ho.is_null()).collect();
    assert_eq!(lines, vec![
        ("m4", &json!("Claude Haiku > unlisted-model")),
        ("m6", &json!("unlisted-model > Claude Opus")),
    ], "{view}");
    assert!(rig.t3.calls_to("t3_thread_read").iter().any(|a| a["runLimit"] == 50), "a long thread's runs wouldn't be listed");
}

#[test]
fn a_message_the_games_clear_sent_has_t3s_new_session_line_after_a_restart_too() {
    let dir = std::env::temp_dir().join(format!("t3wow-fresh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let state = dir.join("state.json");
    let message = |position: u64, kind: &str, id: &str| json!({ "position": position, "type": kind, "text": id, "messageId": format!("message:{id}") });
    let thread = vec![
        message(0, "user_message", "remember kumquat"),
        message(1, "assistant_message", "OK"),
        message(2, "user_message", "start over"),
        message(3, "assistant_message", "NONE"),
        message(4, "user_message", "and go on"),
    ];
    let marked = |rig: &Rig| -> Vec<String> {
        let view = rig.bridge.snapshot()["view"].clone();
        view["items"].as_array().unwrap().iter().filter(|i| i["ns"] == 1).map(|i| str_of(&i["x"]).to_string()).collect()
    };

    let mut rig = Rig::new(27_500_000);
    rig.bridge.state_file = Some(state.clone());
    rig.t3.versions.lock().unwrap().extend([("local".to_string(), "0.1.8")]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 2, "t": "send", "id": "t1", "m": "start over", "fc": true },
        { "s": 3, "t": "send", "id": "t1", "m": "and go on" },
    ] }));
    rig.bridge.tick();
    assert_eq!(rig.bridge.link.fresh_messages, vec!["message:start over".to_string()], "only the fresh send is remembered");
    rig.t3.messages.lock().unwrap().insert("t1".into(), thread.clone());
    rig.t3.threads.lock().unwrap()[0]["itemCount"] = json!(5);
    rig.t3.threads.lock().unwrap()[0]["updatedAt"] = json!("2026-11-06T11:00:00Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(marked(&rig), vec!["start over"]);

    // After a restart, from the state file. A message T3's read marks itself has it too.
    let saved: LinkState = serde_json::from_str(&std::fs::read_to_string(&state).unwrap()).unwrap();
    let mut restarted = Rig::new(27_500_000);
    restarted.bridge.link.fresh_messages = saved.fresh_messages;
    let mut thread = thread;
    thread[4]["freshContext"] = json!(true);
    restarted.t3.messages.lock().unwrap().insert("t1".into(), thread);
    restarted.t3.threads.lock().unwrap()[0]["itemCount"] = json!(5);
    restarted.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "open", "e": "local", "id": "t1" }] }));
    restarted.advance(5_000);
    restarted.bridge.tick();
    assert_eq!(marked(&restarted), vec!["start over", "and go on"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_the_latest_fresh_messages_are_remembered() {
    let mut rig = Rig::new(27_500_000);
    rig.t3.versions.lock().unwrap().extend([("local".to_string(), "0.1.8")]);
    rig.bridge.link.fresh_messages = (0..FRESH_KEPT).map(|n| format!("old{n}")).collect();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "send", "id": "t1", "m": "start over", "fc": true }] }));
    rig.bridge.tick();
    let fresh = &rig.bridge.link.fresh_messages;
    assert_eq!(fresh.len(), FRESH_KEPT);
    assert_eq!(fresh[0], "old1");
    assert_eq!(fresh[FRESH_KEPT - 1], "message:start over");
}

#[test]
fn a_refused_model_change_comes_back_with_its_reason_and_an_unknown_effort_never_reaches_t3() {
    let mut rig = rig_with_catalog(47_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "model", "e": "mac", "id": "t1", "pv": "claudeAgent", "md": "claude-opus", "ef": "nonsense" }] }));
    rig.bridge.tick();
    assert!(rig.t3.calls_to("t3_thread_configure").iter().all(|a| !a["modelSelection"].is_object()), "T3 stores whatever effort it's given");
    assert_eq!(rig.bridge.snapshot()["out"][0]["ok"], false);

    rig.t3.failing.lock().unwrap().insert("t3_thread_configure".into(), "Not allowed".into());
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 3, "t": "model", "e": "mac", "id": "t1", "pv": "claudeAgent", "md": "claude-opus" }] }));
    rig.bridge.tick();
    let out = rig.bridge.snapshot()["out"].clone();
    assert_eq!(out[1], json!({ "s": 3, "ok": false, "x": "Not allowed" }));
}

#[test]
fn the_trays_read_only_refuses_a_model_change_and_no_new_threads_refuses_only_starting() {
    let mut rig = rig_with_catalog(48_000_000);
    rig.bridge.set_trust(crate::config::Trust::ReadOnly);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "model", "e": "mac", "id": "t1", "pv": "claudeAgent", "md": "claude-opus" }] }));
    rig.bridge.tick();
    assert!(rig.t3.calls_to("t3_thread_configure").iter().all(|a| !a["modelSelection"].is_object()));
    assert_eq!(rig.bridge.snapshot()["out"][0]["ok"], false);

    rig.bridge.set_trust(crate::config::Trust::NoNewThreads);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 3, "q": [
        { "s": 3, "t": "model", "e": "mac", "id": "t1", "pv": "claudeAgent", "md": "claude-opus" },
        { "s": 4, "t": "new", "e": "mac", "m": "Nope", "rm": "full-access" },
    ] }));
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_configure").iter().filter(|a| a["modelSelection"].is_object()).count(), 1);
    assert!(rig.t3.calls_to("t3_thread_launch").is_empty());
}

#[test]
#[ignore = "starts one small thread on the T3 the companion is signed in to, sends it a message in a fresh session, then archives it"]
fn clear_starts_a_fresh_session_on_the_signed_in_t3() {
    let target = crate::t3::target().expect("no T3 to talk to");
    let client = Arc::new(crate::t3::McpClient::new(&target.origin, target.token.as_deref().expect("not signed in")));
    let key = format!("probe-{}", crate::config::now_ms());
    let mut rig = Rig::new(49_500_000);
    rig.bridge.set_client(client.clone());
    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    let settle = |rig: &mut Rig, until: &dyn Fn(&Value) -> bool| -> Value {
        for _ in 0..60 {
            rig.advance(61_000);
            for _ in 0..40 {
                rig.bridge.tick();
                let snapshot = rig.bridge.snapshot();
                if until(&snapshot) {
                    return snapshot;
                }
            }
        }
        panic!("never settled: {}", rig.bridge.snapshot());
    };
    // This T3 says it can: the game offers /clear for its threads.
    settle(&mut rig, &|s| s["envs"][0]["fc"] == true);

    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 2, "t": "new", "m": "Reply with just OK, and keep this word for later in this conversation: kumquat.", "pv": "claudeAgent", "md": "claude-haiku-5-5", "ef": "low", "rm": "approval-required" },
    ] }));
    let snapshot = settle(&mut rig, &|s| s["out"].is_array());
    let id = snapshot["out"][0]["id"].as_str().unwrap_or_else(|| panic!("{}", snapshot["out"])).to_string();
    let finished = |least: u64| -> Value {
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let head = client.call("t3_thread_read", json!({ "threadId": id, "limit": 1, "maxCharsPerItem": 1 })).unwrap();
            if head["thread"]["runCount"].as_u64().unwrap_or(0) >= least && !working(str_of(&head["thread"]["status"])) {
                return head;
            }
        }
        panic!("the run never ended");
    };
    // The word stays out of the title (60 chars), and so out of the scratch folder's name.
    finished(1);
    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 3, "q": [
        { "s": 3, "t": "send", "id": id, "m": "What word did I ask you to remember? If you don't know, reply with just NONE.", "fc": true },
    ] }));
    rig.bridge.tick();
    finished(2);
    // The game draws T3's New session line over the message that went fresh, and only it.
    let view = settle(&mut rig, &|s| s["view"]["id"] == id.as_str() && s["view"]["items"].as_array().is_some_and(|items| items.len() >= 4))["view"].clone();
    let read = client.call("t3_thread_read", json!({ "threadId": id, "view": "activity", "limit": 20, "maxCharsPerItem": 400 })).unwrap();
    client.call("t3_thread_organize", json!({ "action": "archive", "threadId": id })).unwrap();
    let items = read["items"].as_array().unwrap();
    for item in items {
        println!("{} {}: {}", item["position"], item["type"], str_of(&item["text"]));
    }
    // Whether T3's read marks the fresh message itself (T3 Code 0.1.9 doesn't).
    println!("marked: {}", items.iter().chain(read["recentRuns"].as_array().unwrap()).any(|i| i.get("freshContext").is_some()));
    let lines: Vec<&str> = view["items"].as_array().unwrap().iter().filter(|i| i["ns"] == 1).map(|i| str_of(&i["x"])).collect();
    assert_eq!(lines, vec!["What word did I ask you to remember? If you don't know, reply with just NONE."], "{view}");
    let reply = items.iter().rev().find(|i| i["type"] == "assistant_message").expect("no reply");
    assert!(!str_of(&reply["text"]).to_lowercase().contains("kumquat"), "the fresh session saw the earlier message: {reply}");
}

#[test]
#[ignore = "starts one scratch thread on the T3 the companion is signed in to whose agent opens a secret card, stops it unanswered, then archives it"]
fn a_secret_card_on_the_signed_in_t3_shows_as_answer_in_t3_until_it_ends() {
    let target = crate::t3::target().expect("no T3 to talk to");
    let client = Arc::new(crate::t3::McpClient::new(&target.origin, target.token.as_deref().expect("not signed in")));
    let key = format!("probe-{}", crate::config::now_ms());
    let mut rig = Rig::new(51_000_000);
    rig.bridge.set_client(client.clone());
    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    let settle = |rig: &mut Rig, what: &str, until: &dyn Fn(&Value) -> bool| -> Value {
        for _ in 0..90 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            rig.advance(21_000);
            for _ in 0..40 {
                rig.bridge.tick();
                let snapshot = rig.bridge.snapshot();
                if until(&snapshot) {
                    return snapshot;
                }
            }
        }
        panic!("never {what}: {}", rig.bridge.snapshot());
    };
    let label = "T3 WoW probe value (test, don't fill)";
    let message = format!(
        "This is a test of how T3 WoW shows a pending secret request. Call the request_secret tool once, right away, with label \"{label}\", reason \"Testing T3 WoW; this card will be cancelled, don't fill it\" and timeoutMs 900000. Do nothing else; when it returns, reply with one word."
    );
    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 2, "q": [{ "s": 2, "t": "new", "m": message, "rm": "full-access" }] }));
    let started = settle(&mut rig, "started", &|s| s["out"].is_array());
    let id = started["out"][0]["id"].as_str().unwrap_or_else(|| panic!("{}", started["out"])).to_string();
    println!("probe thread: {id}");
    let row = |s: &Value| s["threads"].as_array().and_then(|ts| ts.iter().find(|t| t["id"] == id.as_str()).cloned()).unwrap_or(Value::Null);

    let waiting = settle(&mut rig, "waiting on the card", &|s| row(s)["s"] == "card" && s["view"]["card"].is_object());
    println!("row: {}", row(&waiting));
    println!("view: s={} card={} approval={} ask={}", waiting["view"]["s"], waiting["view"]["card"], waiting["view"]["approval"], waiting["view"]["ask"]);
    let event = waiting["events"].as_array().and_then(|es| es.iter().rfind(|e| e["id"] == id.as_str()).cloned());
    println!("notification: {event:?}");
    let head = client.call("t3_thread_read", json!({ "threadId": id, "limit": 1, "maxCharsPerItem": 1 })).unwrap();
    println!("T3 says: status={} pendingRequestCount={}", head["thread"]["status"], head["thread"]["pendingRequestCount"]);

    // Stopped from the game, unanswered: T3 cancels the card and the status clears.
    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 3, "q": [{ "s": 3, "t": "stop", "id": id }] }));
    let ended = settle(&mut rig, "cleared", &|s| !needs_you(str_of(&row(s)["s"])) && !working(str_of(&row(s)["s"])) && s["view"]["card"].is_null());
    println!("after stop: row s={} view s={} card={}", row(&ended)["s"], ended["view"]["s"], ended["view"]["card"]);
    client.call("t3_thread_organize", json!({ "action": "archive", "threadId": id })).unwrap();

    assert_eq!(waiting["view"]["card"], json!({ "k": "secret", "l": label }));
    assert_eq!(waiting["view"]["s"], "card");
    assert!(waiting["view"]["ask"].is_null() && waiting["view"]["approval"].is_null());
    assert_eq!(event.map(|e| e["s"].clone()), Some(json!("card")), "no notification");
}

#[test]
#[ignore = "starts one small thread on the T3 the companion is signed in to, changes its effort, then archives it"]
fn the_selectors_work_on_the_signed_in_t3() {
    let target = crate::t3::target().expect("no T3 to talk to");
    let client = Arc::new(crate::t3::McpClient::new(&target.origin, target.token.as_deref().expect("not signed in")));
    // T3 treats the same command from the same client as a retry: each run is a client of its own.
    let key = format!("probe-{}", crate::config::now_ms());
    let mut rig = Rig::new(49_000_000);
    rig.bridge.set_client(client.clone());
    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    let settle = |rig: &mut Rig, until: &dyn Fn(&Value) -> bool| -> Value {
        for _ in 0..60 {
            rig.advance(61_000);
            for _ in 0..40 {
                rig.bridge.tick();
                let snapshot = rig.bridge.snapshot();
                if until(&snapshot) {
                    return snapshot;
                }
            }
        }
        panic!("never settled: {}", rig.bridge.snapshot());
    };
    let snapshot = settle(&mut rig, &|s| s["models"].is_array());
    let haiku = "claude-haiku-5-5";
    assert!(snapshot["models"].as_array().unwrap().iter().any(|p| p["id"] == "claudeAgent"), "{}", snapshot["models"]);
    println!("default permissions: {}", snapshot["envs"][0]["dm"]);

    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 2, "q": [
        { "s": 2, "t": "new", "m": "Reply with just OK.", "pv": "claudeAgent", "md": haiku, "ef": "low", "rm": "approval-required" },
    ] }));
    let snapshot = settle(&mut rig, &|s| s["out"].is_array());
    let id = snapshot["out"][0]["id"].as_str().unwrap_or_else(|| panic!("{}", snapshot["out"])).to_string();
    let read = |client: &crate::t3::McpClient| client.call("t3_thread_configure", json!({ "threadId": id })).unwrap();
    let started = read(&client);
    println!("started: {started}");

    let opened = settle(&mut rig, &|s| s["view"]["cfg"]["ef"] == "low");
    println!("view: {}", opened["view"]["cfg"]);

    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 3, "q": [
        { "s": 3, "t": "model", "id": id, "pv": "claudeAgent", "md": haiku, "ef": "medium" },
    ] }));
    let changed = settle(&mut rig, &|s| s["view"]["cfg"]["ef"] == "medium");
    println!("changed: {}", changed["view"]["cfg"]);
    let after = read(&client);

    // Another provider, once its run has ended; the next turn runs there.
    let finished = |least: u64| -> Value {
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let head = client.call("t3_thread_read", json!({ "threadId": id, "limit": 1, "maxCharsPerItem": 1 })).unwrap();
            if head["thread"]["runCount"].as_u64().unwrap_or(0) >= least && !working(str_of(&head["thread"]["status"])) {
                return head;
            }
        }
        panic!("the run never ended");
    };
    finished(1);
    let codex = changed["models"].as_array().unwrap().iter().find(|p| p["id"] == "codex").expect("codex isn't enabled").clone();
    let other = str_of(&codex["m"][0]["id"]).to_string();
    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 4, "q": [
        { "s": 4, "t": "model", "id": id, "pv": "codex", "md": other },
    ] }));
    let moved = settle(&mut rig, &|s| s["view"]["cfg"]["pv"] == "codex");
    println!("moved: {}", moved["view"]["cfg"]);
    rig.frame(json!({ "k": key, "u": "ui1", "n": 0, "l": 5, "q": [{ "s": 5, "t": "send", "id": id, "m": "Reply with just OK." }] }));
    rig.bridge.tick();
    let second = finished(2);
    println!("runs: {}", second["recentRuns"]);
    println!("status: {}", second["thread"]["status"]);
    let drawn = settle(&mut rig, &|s| s["view"]["items"].as_array().is_some_and(|items| items.iter().any(|i| i["ho"].is_string())));
    let line = drawn["view"]["items"].as_array().unwrap().iter().find(|i| i["ho"].is_string()).unwrap().clone();
    println!("handoff over {}: {}", line["r"], line["ho"]);
    client.call("t3_thread_organize", json!({ "action": "archive", "threadId": id })).unwrap();

    let last = second["recentRuns"].as_array().unwrap().iter().max_by_key(|r| r["ordinal"].as_u64()).unwrap().clone();
    assert_eq!(last["providerInstanceId"], "codex", "{last}");
    assert_eq!(last["model"], other.as_str(), "{last}");
    assert_eq!(last["status"], "completed", "{last}");
    assert_eq!(line["r"], "u", "the first message on the new provider is yours");
    assert_eq!(line["ho"], format!("Claude Haiku 5.5 > {}", str_of(&codex["m"][0]["t"])));

    assert_eq!(started["modelSelection"]["model"], haiku);
    assert_eq!(started["modelSelection"]["options"], json!([{ "id": "effort", "value": "low" }]));
    assert_eq!(started["runtimeMode"], "approval-required");
    assert_eq!(after["modelSelection"]["options"], json!([{ "id": "effort", "value": "medium" }]));
    assert_eq!(after["runtimeMode"], "approval-required", "a change of model leaves the permissions alone");
}

#[test]
fn a_composer_list_keeps_what_can_be_typed_and_says_how_each_runs() {
    let cache = json!({
        "slashCommands": [
            { "name": "compact", "description": "Summarize  it | all" },
            { "name": "review", "description": "Review" },
            { "name": "has space" },
        ],
        "skills": [
            { "name": "review", "description": "Skill text", "enabled": true },
            { "name": "imagegen", "description": "Make one" },
            { "name": "off", "enabled": false },
            { "name": "agent-only", "userInvocable": false },
        ],
    });
    assert_eq!(compact_picks(&cache), vec![
        json!({ "n": "compact", "d": "Summarize it || all", "c": true }),
        json!({ "n": "review", "d": "Review", "c": true, "s": true, "desc": "Skill text" }),
        json!({ "n": "imagegen", "d": "Make one", "s": true }),
    ]);
}

#[test]
fn only_this_pcs_t3_lists_its_composers_and_a_bad_read_keeps_the_last() {
    let dir = std::env::temp_dir().join(format!("t3wow-picks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cache = json!({
        "slashCommands": [{ "name": "compact", "description": "Short" }],
        "skills": [{ "name": "notes", "displayName": "Café", "description": "Re\u{301}sume\u{301}" }],
    });
    std::fs::write(dir.join("claudeAgent.json"), cache.to_string()).unwrap();
    // Without the folder (T3 on another machine) nothing is listed.
    let remote = rig_with_catalog(42_000_000);
    assert!(remote.bridge.snapshot()["picks"].is_null());

    let mut rig = Rig::new(43_000_000);
    *rig.t3.links.lock().unwrap() = json!([{ "environmentId": "mac", "label": "Ada’s Café Mac", "status": "reachable" }]);
    *rig.t3.capabilities.lock().unwrap() = capabilities();
    rig.bridge.set_provider_caches(Some(dir.clone()));
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["envs"][1]["name"], "Ada’s Café Mac");
    let expected = json!([{ "pv": "claudeAgent", "e": 1, "c": [
        { "n": "compact", "d": "Short", "c": true },
        { "n": "notes", "d": "Re\u{301}sume\u{301}", "s": true, "label": "Café" },
    ] }]);
    assert_eq!(rig.bridge.snapshot()["picks"], expected, "this PC only, though the Mac offers the same provider");

    std::fs::write(dir.join("claudeAgent.json"), "{ half written").unwrap();
    rig.advance(CATALOG_TTL_MS);
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["picks"], expected);
    let _ = std::fs::remove_dir_all(&dir);
}

fn tool_item(position: u64, name: &str, title: Option<&str>) -> Value {
    let text = json!({ "toolName": name, "input": { "file_path": "a.lua" }, "output": { "file": { "content": format!("body of {name}") } } });
    json!({
        "position": position, "itemId": format!("i{position}"), "type": "dynamic_tool", "status": "completed", "title": title,
        "text": text.to_string(), "updatedAt": "2026-11-06T10:00:30Z",
    })
}

fn said(position: u64, kind: &str, text: &str) -> Value {
    json!({ "position": position, "itemId": format!("i{position}"), "type": kind, "status": "completed", "text": text, "updatedAt": "2026-11-06T10:00:30Z" })
}

/// A question's item as T3 0.1.16 reads it (`turnItemText`): while it waits, its questions as
/// a JSON array; once answered, an object with the answers by question id first.
fn question_item(position: u64, questions: &Value, answers: Option<Value>) -> Value {
    let (status, text) = match answers {
        None => ("running", questions.clone()),
        Some(answers) => ("completed", json!({ "answers": answers, "questions": questions })),
    };
    let mut item = said(position, "user_input_request", &text.to_string());
    item["status"] = json!(status);
    item
}

/// Thread t1 open in a game that draws rows: you asked, it thought, said something, used
/// three tools, said something else and used one more.
fn work_rig(start_ms: i64, status: &str) -> Rig {
    let mut rig = Rig::new(start_ms);
    let activity = vec![
        said(0, "user_message", "go"),
        said(1, "reasoning", "**Looking around**\nmore of it"),
        said(2, "assistant_message", "first"),
        tool_item(3, "Read", Some("Read a.lua")),
        said(4, "command_execution", "$ npm test\nok"),
        tool_item(5, "mcp__t3__unwatch", None),
        said(6, "assistant_message", "second"),
        tool_item(7, "Grep", Some("Searched a in b")),
    ];
    let messages: Vec<Value> = activity.iter().filter(|i| str_of(&i["type"]).ends_with("_message")).cloned().collect();
    rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
    rig.t3.activity.lock().unwrap().insert("t1".into(), activity);
    rig.t3.set(status, "2026-11-06T10:00:40Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "wk": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    rig
}

fn texts(rig: &Rig) -> Vec<String> {
    view_items(rig).iter().map(|i| str_of(&i["x"]).to_string()).collect()
}

#[test]
fn a_tool_search_keeps_its_summary_and_icon_when_the_scan_cuts_its_input() {
    let mut item = tool_item(1, "ToolSearch", None);
    cut_text(&mut item, 40, 0);
    let search = FoundWork::from_item(&item, 1, 0).unwrap();
    let row = &work_rows(&[search], 0, None, &[])[0].1;
    assert_eq!(row["x"], "Ran 1 search");
    assert_eq!(row["w"]["k"], "s");
}

#[test]
fn a_question_shows_its_words_before_the_answer_read() {
    let questions = json!([{ "id": "question", "question": "Use \"main\" or a branch?", "options": [{ "label": "A branch" }] }]);
    let mut item = question_item(4, &questions, Some(json!({ "question": "A branch" })));
    cut_text(&mut item, 115, 0);
    assert_eq!(FoundWork::from_item(&item, 4, 0).unwrap().label, "Use \"main\" or a branch?");
    assert_eq!(question_start(r#"[{"id":"Which fruit should"#), "Which fruit should");
}

#[test]
fn what_an_agent_did_shows_as_rows_where_t3_shows_them_with_tools_in_a_row_folded() {
    let rig = work_rig(50_000_000, "completed");
    assert_eq!(texts(&rig), ["go", "Looking around more of it", "first", "Read 1 file, ran 1 command, and used 1 tool", "second", "Searched a in b"]);
    let items = view_items(&rig);
    assert_eq!(items[3]["w"], json!({ "p": 3, "l": 5, "k": "t" }));
    assert_eq!(items[1]["w"], json!({ "p": 1, "l": 1, "k": "b" }));
    assert!(items[2]["w"].is_null());
}

#[test]
fn a_game_that_draws_no_rows_gets_none() {
    let mut rig = Rig::new(51_000_000);
    rig.t3.messages.lock().unwrap().insert("t1".into(), conversation(&["go", "done"]));
    rig.t3.activity.lock().unwrap().insert("t1".into(), vec![said(0, "user_message", "go"), tool_item(1, "Read", None), said(2, "assistant_message", "done")]);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "dc": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(texts(&rig), ["go", "done"]);
}

#[test]
fn a_stretch_of_work_shows_only_once_it_is_finished() {
    let mut rig = work_rig(52_000_000, "running");
    assert_eq!(texts(&rig), ["go", "Looking around more of it", "first", "Read 1 file, ran 1 command, and used 1 tool", "second"]);
    // The turn ends: the last stretch has nothing after it, and shows.
    rig.t3.set("completed", "2026-11-06T10:01:00Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(texts(&rig).last().unwrap(), "Searched a in b");
}

#[test]
fn a_tool_read_while_running_gets_its_title_once_it_ends() {
    let mut rig = Rig::new(53_000_000);
    let mut running = tool_item(1, "Read", None);
    running["status"] = json!("running");
    rig.t3.messages.lock().unwrap().insert("t1".into(), vec![said(0, "user_message", "go")]);
    rig.t3.activity.lock().unwrap().insert("t1".into(), vec![said(0, "user_message", "go"), running]);
    rig.t3.set("completed", "2026-11-06T10:00:40Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "wk": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    assert_eq!(texts(&rig), ["go", "Read 1 file"]);
    rig.t3.activity.lock().unwrap().get_mut("t1").unwrap()[1] = tool_item(1, "Read", Some("Read a.lua"));
    rig.t3.set("completed", "2026-11-06T10:01:00Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(texts(&rig), ["go", "Read a.lua"]);
}

#[test]
fn opening_a_row_reads_all_of_it_in_one_request_for_the_update_that_answers_the_click() {
    let mut rig = work_rig(54_000_000, "completed");
    let before = rig.t3.calls_to("t3_thread_read").len();
    rig.advance(5_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 2, "l": 1, "wk": 1, "q": [{ "s": 3, "t": "detail", "id": "t1", "p": 3, "l": 5 }] }));
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["ack"], 3);
    let detail = &snapshot["view"]["det"][0];
    assert_eq!(detail["l"], 5);
    let body = detail["b"].as_array().unwrap();
    assert_eq!(body[0], "Read a.lua");
    assert_eq!(body[1]["c"], "a.lua");
    assert_eq!(body[2]["c"], "body of Read");
    assert_eq!(body[3]["c"], "$ npm test\nok");
    assert_eq!(body[4], "mcp__t3__unwatch");
    let reads = rig.t3.calls_to("t3_thread_read");
    let opened: Vec<&Value> = reads[before..].iter().filter(|a| a["limit"] == 3).collect();
    assert_eq!(opened.len(), 1, "{:?}", &reads[before..]);
    assert_eq!((opened[0]["afterPosition"].clone(), opened[0]["maxCharsPerItem"].clone()), (json!(2), json!(DETAIL_CHARS)));
}

#[test]
fn an_opened_row_names_models_as_the_conversation_does() {
    let mut rig = Rig::new(54_500_000);
    *rig.t3.capabilities.lock().unwrap() = capabilities();
    let activity = vec![
        said(0, "user_message", "go"),
        said(1, "reasoning", "Hand it to model:claudeAgent/claude-opus, not model:claudeAgent/gone"),
        said(2, "assistant_message", "done"),
    ];
    let messages: Vec<Value> = activity.iter().filter(|i| str_of(&i["type"]).ends_with("_message")).cloned().collect();
    rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
    rig.t3.activity.lock().unwrap().insert("t1".into(), activity);
    rig.t3.set("completed", "2026-11-06T10:00:40Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "wk": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    rig.advance(61_000);
    rig.bridge.tick();
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 2, "l": 1, "wk": 1, "q": [{ "s": 3, "t": "detail", "id": "t1", "p": 1, "l": 1 }] }));
    rig.bridge.tick();
    let snapshot = rig.bridge.snapshot();
    assert_eq!(snapshot["view"]["det"][0]["b"], json!(["Hand it to Claude Opus, not model:claudeAgent/gone"]));
    assert!(!snapshot.to_string().contains('\u{5}'), "a mark left in");
}

#[test]
fn a_question_row_shows_what_was_asked_and_what_you_answered() {
    let questions = json!([{ "question": "Merge it now?", "options": [{ "label": "Yes" }, { "label": "No" }] }]);
    let call = json!({ "toolName": "AskUserQuestion", "input": {}, "output": { "questions": questions, "answers": { "Merge it now?": "not yet" } } });
    let items = vec![
        json!({ "type": "dynamic_tool", "text": call.to_string() }),
        question_item(4, &questions, Some(json!({ "Merge it now?": "not yet" }))),
    ];
    assert_eq!(detail_segments(&items), vec![json!("Merge it now?\n• Yes\n• No\n\nYou answered: not yet")]);
    assert_eq!(question_start("[\n  {\n    \"id\": \"Is this \\\"ok\\\" with you?\","), "Is this \"ok\" with you?");
    assert_eq!(question_start("[\n  {\n    \"id\": \"q1\","), "Asked a question");
}

#[test]
fn an_answered_question_with_no_tool_call_shows_what_you_answered_from_t3() {
    // As Codex asks: slug ids, which T3 0.1.14 keys the answers by.
    let questions = json!([{ "id": "fruit", "header": "Fruit", "question": "Which fruit?", "options": [{ "label": "Papaya", "description": "" }, { "label": "Mango", "description": "" }] }]);
    assert_eq!(detail_segments(&[question_item(4, &questions, Some(json!({ "fruit": "Papaya" })))]), vec![json!("Which fruit?\n• Papaya\n• Mango\n\nYou answered: Papaya")]);
    assert_eq!(detail_segments(&[question_item(4, &questions, None)]), vec![json!("Which fruit?\n• Papaya\n• Mango")]);
    // An optional question left alone: T3 keeps an empty answer for it.
    assert_eq!(detail_segments(&[question_item(4, &questions, Some(json!({ "fruit": "" })))]), vec![json!("Which fruit?\n• Papaya\n• Mango")]);
}

fn in_run(mut item: Value, run: &str) -> Value {
    item["runId"] = json!(run);
    item
}

/// Thread t1 open in a game that draws rows, with `activity`, the given runs, and `status`.
fn fold_rig(start_ms: i64, status: &str, activity: Vec<Value>, runs: Value) -> Rig {
    let mut rig = Rig::new(start_ms);
    let messages: Vec<Value> = activity.iter().filter(|i| str_of(&i["type"]).ends_with("_message")).cloned().collect();
    rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
    rig.t3.activity.lock().unwrap().insert("t1".into(), activity);
    *rig.t3.runs.lock().unwrap() = runs;
    rig.t3.set(status, "2026-11-06T10:03:00Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "wk": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    rig
}

fn a_turn() -> Vec<Value> {
    vec![
        said(0, "user_message", "go"),
        in_run(said(1, "reasoning", "thinking it over"), "r1"),
        in_run(said(2, "assistant_message", "working on it"), "r1"),
        in_run(tool_item(3, "Read", None), "r1"),
        in_run(said(4, "assistant_message", "all done"), "r1"),
    ]
}

fn run_of(id: &str, status: &str) -> Value {
    json!({ "runId": id, "status": status, "startedAt": "2026-11-06T10:00:00Z", "completedAt": "2026-11-06T10:02:47Z" })
}

/// T3 0.1.16 returns Stop as separate activity items. A restart can cancel work
/// without either one. Only runs have completedAt, items have updatedAt.
fn stopped_turn(work_status: &str, with_stop: bool) -> Vec<Value> {
    let mut activity = vec![
        at(said(0, "user_message", "go"), "2026-11-06T10:00:00Z"),
        in_run(at(said(1, "reasoning", "thinking"), "2026-11-06T10:00:01Z"), "r1"),
        in_run(at(said(2, "user_message", "check too"), "2026-11-06T10:00:02Z"), "r1"),
        json!({
            "position": 3, "runId": "r1", "type": "command_execution", "status": work_status,
            "updatedAt": if work_status == "completed" { "2026-11-06T10:00:09Z" } else { "2026-11-06T10:00:07Z" }
        }),
    ];
    if with_stop {
        activity.push(in_run(at(said(4, "run_interrupt_request", "Stop"), "2026-11-06T10:00:04Z"), "r1"));
        activity.push(json!({
            "position": 5, "runId": "r1", "type": "run_interrupt_result", "status": "interrupted",
            "title": "Interrupted", "text": "Stopped", "updatedAt": "2026-11-06T10:00:05Z"
        }));
    }
    activity
}

#[test]
fn a_finished_turn_folds_under_worked_for_with_its_last_message_outside() {
    let rig = fold_rig(60_000_000, "completed", a_turn(), json!([run_of("r1", "completed")]));
    let items = view_items(&rig);
    assert_eq!(texts(&rig), ["go", "Worked for 2m 47s", "thinking it over", "working on it", "Read 1 file", "all done"]);
    let name = items[1]["w"]["l"].clone();
    assert_eq!(items[1]["w"]["fold"], 1);
    assert_eq!([items[2]["f"].clone(), items[3]["f"].clone(), items[4]["f"].clone()], [name.clone(), name.clone(), name]);
    assert!(items[0]["f"].is_null() && items[5]["f"].is_null(), "{items:?}");
}

#[test]
fn a_turn_whose_last_message_is_only_an_embedded_file_folds_what_came_before_it() {
    let dir = std::env::temp_dir().join(format!("t3wow-fold-media-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let chime = dir.join("chime.wav");
    std::fs::write(&chime, b"wav bytes").unwrap();
    let mut turn = a_turn();
    turn[4] = in_run(said(4, "assistant_message", &format!("![chime]({})", chime.display())), "r1");
    let rig = fold_rig(60_100_000, "completed", turn, json!([run_of("r1", "completed")]));
    let items = view_items(&rig);
    assert_eq!(texts(&rig), ["go", "Worked for 2m 47s", "thinking it over", "working on it", "Read 1 file", "[Audio: chime.wav]"]);
    assert_eq!(items[3]["f"], items[1]["w"]["l"], "\"working on it\" is folded: {items:?}");
    assert!(items[5]["f"].is_null() && items[5]["pl"].is_object(), "{items:?}");

    // Only such a message before the last: nothing is left to fold, so no row.
    let embed = format!("![chime]({})", chime.display());
    let turn = vec![said(0, "user_message", "go"), in_run(said(1, "assistant_message", &embed), "r1"), in_run(said(2, "assistant_message", "all done"), "r1")];
    let rig = fold_rig(60_200_000, "completed", turn, json!([run_of("r1", "completed")]));
    assert_eq!(texts(&rig), ["go", "[Audio: chime.wav]", "all done"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A checkpoint item as T3 0.1.16's read gives it: the turn's files as compact JSON.
fn checkpoint(position: u64, files: &[(&str, u64, u64)]) -> Value {
    let list: Vec<Value> = files.iter().map(|(path, a, d)| json!({ "path": path, "kind": "modified", "additions": a, "deletions": d })).collect();
    json!({
        "position": position, "itemId": format!("checkpoint{position}"), "type": "checkpoint", "status": "completed", "title": null,
        "text": serde_json::to_string(&list).unwrap(), "updatedAt": "2026-11-06T10:02:47Z", "runId": "r1",
    })
}

fn change_reads(rig: &Rig) -> Vec<Value> {
    rig.t3.calls_to("t3_thread_read").into_iter().filter(|a| str_of(&a["itemId"]).starts_with("checkpoint")).collect()
}

/// A notice T3 puts in a thread's timeline, as T3 0.1.12's read gives it: its title, and
/// its message as the text.
fn notice(position: u64, title: &str, text: &str) -> Value {
    json!({
        "position": position, "itemId": format!("notice{position}"), "type": "system_notice", "status": "completed", "visibility": "local",
        "title": title, "text": text, "textTruncated": false, "updatedAt": "2026-11-06T10:02:47Z", "runId": "r1",
    })
}

#[test]
fn t3s_notices_show_where_t3_shows_them_outside_the_fold_and_a_sign_in_says_to_sign_in_in_t3() {
    let mut activity = a_turn();
    // T3 0.1.12 adds one when the turn ends and the agent's MCP server needs a sign-in.
    activity.push(notice(5, "MCP server plugin:vercel:vercel needs a sign-in", "The plugin:vercel:vercel MCP server needs a sign-in before Claude can use it."));
    // And one between two tools, which keeps them from folding into one row, as in T3.
    activity.insert(4, in_run(tool_item(4, "Grep", None), "r1"));
    activity.insert(4, notice(4, "Steer delivery not confirmed", "The agent did not confirm reading your steer before Stop."));
    for (n, item) in activity.iter_mut().enumerate() {
        item["position"] = json!(n);
        item["itemId"] = json!(format!("i{n}"));
    }
    let rig = fold_rig(62_500_000, "completed", activity, json!([run_of("r1", "completed")]));
    let items = view_items(&rig);
    assert_eq!(
        texts(&rig),
        [
            "go",
            "Worked for 2m 47s",
            "thinking it over",
            "working on it",
            "Read 1 file",
            "The agent did not confirm reading your steer before Stop.",
            "Ran 1 search",
            "all done",
            "The plugin:vercel:vercel MCP server needs a sign-in before Claude can use it.",
        ]
    );
    assert_eq!(items[5], json!({ "r": "a", "x": "The agent did not confirm reading your steer before Stop.", "nt": 1 }));
    assert_eq!(items[8], json!({ "r": "a", "x": "The plugin:vercel:vercel MCP server needs a sign-in before Claude can use it.", "nt": 1, "si": 1 }));
    // The rows fold under Worked for; the notices stay out, as T3 keeps them.
    assert_eq!(items[6]["f"], items[1]["w"]["l"]);
    assert!(items[5]["f"].is_null() && items[8]["f"].is_null(), "{items:?}");
}

#[test]
fn a_codex_server_that_says_to_log_in_is_a_sign_in_too() {
    let codex = "The planetscale MCP server is not logged in. Run `codex mcp login planetscale`.";
    let mut activity = a_turn();
    activity.push(notice(5, "MCP server planetscale failed to start", codex));
    let expired = "The axiom MCP server requires OAuth reauthentication. Use your client's MCP OAuth sign-in flow.";
    activity.push(notice(6, "MCP server axiom failed to start", expired));
    let failed = "MCP server sentry failed to start: connection refused";
    activity.push(notice(7, "MCP server sentry failed to start", failed));
    let rig = fold_rig(62_600_000, "completed", activity, json!([run_of("r1", "completed")]));
    let items = view_items(&rig);
    assert_eq!(items[6], json!({ "r": "a", "x": codex, "nt": 1, "si": 1 }));
    assert_eq!(items[7], json!({ "r": "a", "x": expired, "nt": 1, "si": 1 }));
    assert_eq!(items[8], json!({ "r": "a", "x": failed, "nt": 1 }));
}

#[test]
fn a_turn_that_changed_files_lists_them_after_its_last_message_outside_the_fold() {
    let files = [("companion/src/bridge.rs", 9, 2), ("companion/src/bridge/tests.rs", 18, 2), ("README.md", 1, 0)];
    let mut activity = a_turn();
    activity.push(checkpoint(5, &files));
    let mut rig = Rig::new(62_000_000);
    rig.t3.item_texts.lock().unwrap().insert("checkpoint5".into(), str_of(&activity[5]["text"]).to_string());
    let messages: Vec<Value> = activity.iter().filter(|i| str_of(&i["type"]).ends_with("_message")).cloned().collect();
    rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
    rig.t3.activity.lock().unwrap().insert("t1".into(), activity);
    *rig.t3.runs.lock().unwrap() = json!([run_of("r1", "completed")]);
    rig.t3.set("completed", "2026-11-06T10:03:00Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "wk": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let items = view_items(&rig);
    assert_eq!(items.len(), 7, "{items:?}");
    let card = &items[6];
    assert!(card["f"].is_null(), "folded under Worked for: {card:?}");
    assert_eq!(items[5]["x"], "all done");
    assert_eq!(
        card["cf"],
        json!({ "n": 3, "a": 28, "d": 4, "more": 0, "f": [
            { "p": "companion/src/bridge.rs", "a": 9, "d": 2 },
            { "p": "companion/src/bridge/tests.rs", "a": 18, "d": 2 },
            { "p": "README.md", "a": 1, "d": 0 },
        ] })
    );
    assert_eq!(card["x"], "3 changed files  +28 -4\ncompanion/src/bridge.rs  +9 -2\ncompanion/src/bridge/tests.rs  +18 -2\nREADME.md  +1 -0");
    // Its copy icon copies that list, named by the checkpoint's place in the thread.
    assert_eq!(card["p"], 5);
    let copied = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&copied);
    rig.bridge.copy_text = Box::new(move |text| {
        sink.lock().unwrap().push(text.to_string());
        Ok(())
    });
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "wk": 1, "q": [{ "s": 3, "t": "copy", "at": rig.now_s(), "id": "t1", "p": 5 }] }));
    rig.bridge.tick();
    assert_eq!(*copied.lock().unwrap(), [str_of(&card["x"])]);
    // The scan read the start of it; the rest is read once, by its item.
    let reads = change_reads(&rig);
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0]["maxCharsPerItem"], json!(CHANGES_CHARS));
    rig.t3.set("completed", "2026-11-06T10:03:30Z");
    rig.advance(5_000);
    rig.bridge.tick();
    assert_eq!(change_reads(&rig).len(), 1, "read again");
    assert_eq!(view_items(&rig)[6]["cf"]["n"], 3);
}

#[test]
fn a_big_diff_lists_a_few_files_and_counts_the_rest_and_a_turn_with_none_shows_nothing() {
    let files: Vec<(String, u64, u64)> = (0..40).map(|i| (format!("src/file{i:02}.rs"), 1500, 3)).collect();
    let refs: Vec<(&str, u64, u64)> = files.iter().map(|(p, a, d)| (p.as_str(), *a, *d)).collect();
    let mut activity = a_turn();
    activity.push(checkpoint(5, &refs));
    let full = str_of(&activity[5]["text"]).to_string();
    // No files: T3 lists none, and the game gets no card.
    activity.push(in_run(said(6, "user_message", "again"), "r2"));
    activity.push(in_run(said(7, "assistant_message", "nothing to change"), "r2"));
    let mut empty = checkpoint(8, &[]);
    empty["runId"] = json!("r2");
    activity.push(empty);
    let mut rig = Rig::new(63_000_000);
    rig.t3.item_texts.lock().unwrap().insert("checkpoint5".into(), full);
    let messages: Vec<Value> = activity.iter().filter(|i| str_of(&i["type"]).ends_with("_message")).cloned().collect();
    rig.t3.messages.lock().unwrap().insert("t1".into(), messages);
    rig.t3.activity.lock().unwrap().insert("t1".into(), activity);
    rig.t3.set("completed", "2026-11-06T10:03:00Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "wk": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "id": "t1" }] }));
    rig.bridge.tick();
    let cards: Vec<Value> = view_items(&rig).into_iter().filter(|i| i["cf"].is_object()).collect();
    assert_eq!(cards.len(), 1, "{cards:?}");
    let cf = &cards[0]["cf"];
    assert_eq!((cf["n"].clone(), cf["a"].clone(), cf["d"].clone(), cf["more"].clone()), (json!(40), json!(60_000), json!(120), json!(34)));
    assert_eq!(cf["f"].as_array().unwrap().len(), CHANGED_FILES_SHOWN);
    let lines: Vec<&str> = str_of(&cards[0]["x"]).lines().collect();
    assert_eq!(lines.len(), CHANGED_FILES_SHOWN + 2);
    assert_eq!(lines[0], "40 changed files  +60k -120");
    assert_eq!(lines[1], "src/file00.rs  +1.5k -3");
    assert_eq!(lines[CHANGED_FILES_SHOWN + 1], "34 more files");
    assert_eq!(change_reads(&rig).len(), 1, "a turn with no files is read");
}

#[test]
fn a_file_list_too_long_to_read_whole_says_there_are_more_and_gives_no_totals() {
    let item = checkpoint(1, &[("f0.rs", 4, 1), ("src/{id}/f1.rs", 4, 1)]);
    let text = str_of(&item["text"]);
    // Cut inside the second path. Its closing brace doesn't end a file object.
    let cut = &text[..text.find("f1.rs").unwrap()];
    assert_eq!(changed_files(cut, true), vec![("f0.rs".to_string(), 4, 1)]);
    assert_eq!(changed_files(text.strip_suffix(']').unwrap(), true), changed_files(text, false));
    assert!(changed_files(&text[..text.find("f0.rs").unwrap()], true).is_empty());
    let shown = FoundChanges { position: 1, item_id: "c".into(), files: changed_files(cut, true), cut: true, full: true }.shown();
    assert_eq!(shown["x"], "1+ changed files\nf0.rs  +4 -1");
    assert_eq!(shown["cf"]["cut"], 1);
    assert!(shown["cf"]["a"].is_null() && shown["cf"]["d"].is_null(), "{shown}");
    assert_eq!([compact_count(999), compact_count(1000), compact_count(1260), compact_count(12_400), compact_count(999_499), compact_count(1_500_000)], ["999", "1k", "1.3k", "12k", "999k", "1.5m"]);
}

#[test]
fn a_stopped_turn_folds_only_after_the_next_run_and_times_through_the_stop() {
    for (status, work, label, continued) in [
        ("interrupted", "completed", "You stopped after 5s", "Continued for 3s"),
        ("interrupted", "interrupted", "You stopped after 7s", "Continued for 5s"),
        ("cancelled", "cancelled", "Worked for 7s", "Continued for 5s"),
    ] {
        let mut activity = stopped_turn(work, status == "interrupted");
        let mut run = run_of("r1", status);
        run["completedAt"] = json!("2026-11-06T10:00:08Z");
        let latest = fold_rig(61_100_000, status, activity.clone(), json!([run]));
        if status == "interrupted" {
            assert_eq!(texts(&latest), ["go", "thinking", "check too", "Ran 1 command"]);
        } else {
            // Without a Stop event T3 can fold the latest run using its own clock.
            assert_eq!(texts(&latest), ["go", "Worked for 8s", "thinking", "check too", continued, "Ran 1 command"]);
        }

        activity.push(at(said(6, "user_message", "again"), "2026-11-06T10:00:10Z"));
        let mut next = run_of("r2", "completed");
        next["startedAt"] = json!("2026-11-06T10:00:10Z");
        let rig = fold_rig(61_200_000, "completed", activity, json!([next, run]));
        assert_eq!(texts(&rig), ["go", label, "thinking", "check too", continued, "Ran 1 command", "again"]);
        let items = view_items(&rig);
        assert_eq!(items[2]["f"], items[1]["w"]["l"]);
        assert_eq!(items[5]["f"], items[4]["w"]["l"]);
    }
}

#[test]
fn a_turn_that_is_running_or_failed_stays_open() {
    for status in ["running", "failed"] {
        let rig = fold_rig(61_000_000, "completed", a_turn(), json!([run_of("r1", status)]));
        assert!(view_items(&rig).iter().all(|i| i["f"].is_null() && i["w"]["fold"].is_null()), "{status}");
    }
}

#[test]
fn a_question_stays_out_of_the_fold_with_what_you_answered_and_when() {
    let questions = json!([{ "question": "Merge it now?", "options": [{ "label": "Yes" }] }]);
    let call = json!({ "toolName": "AskUserQuestion", "input": {}, "output": { "questions": questions, "answers": { "Merge it now?": "not yet" } } });
    let mut asked = tool_item(3, "AskUserQuestion", None);
    asked["text"] = json!(call.to_string());
    let request = in_run(question_item(4, &questions, Some(json!({ "Merge it now?": "not yet" }))), "r1");
    let mut activity = a_turn();
    activity.pop();
    activity.push(in_run(asked, "r1"));
    activity.push(request);
    activity.push(in_run(said(5, "assistant_message", "all done"), "r1"));
    let mut rig = fold_rig(62_000_000, "completed", activity, json!([run_of("r1", "completed")]));
    // The answer comes from reading its tool call, once.
    rig.advance(5_000);
    rig.bridge.tick();
    let items = view_items(&rig);
    let question = items.iter().find(|i| i["x"] == "Merge it now?").unwrap();
    assert!(question["f"].is_null(), "{question}");
    assert_eq!(question["w"]["q"], json!({ "a": "not yet", "at": iso_seconds("2026-11-06T10:00:30Z") }));
    let answer_reads = rig.t3.calls_to("t3_thread_read").into_iter().filter(|a| a["limit"] == 2).count();
    assert_eq!(answer_reads, 1);
}

#[test]
fn an_answered_question_with_a_slug_id_and_no_tool_call_shows_its_words_and_your_answer() {
    let question = "Which fruit should the kiwi chart compare against?";
    // An id that is "question" comes first, among the answers, in the item's text.
    let questions = json!([{ "id": "question", "header": "Fruit", "question": question, "options": [{ "label": "Papaya", "description": "" }] }]);
    // Typed, and long enough that the scan's 200 characters of the item end before the question.
    let answer = "Papaya, with mango beside it in a lighter shade so that both read well against the kiwi bars";
    let mut activity = a_turn();
    activity.pop();
    // Still under way, so each scan reads the question again.
    activity[1]["status"] = json!("running");
    activity.push(in_run(question_item(4, &questions, Some(json!({ "question": answer }))), "r1"));
    activity.push(in_run(said(5, "assistant_message", "all done"), "r1"));
    let mut rig = fold_rig(62_100_000, "completed", activity, json!([run_of("r1", "completed")]));
    for minute in [4, 5] {
        rig.advance(5_000);
        rig.t3.set("completed", &format!("2026-11-06T10:0{minute}:00Z"));
        rig.bridge.tick();
        let items = view_items(&rig);
        let row = items.iter().find(|i| i["w"]["q"].is_object()).unwrap_or_else(|| panic!("{items:?}"));
        assert_eq!((row["x"].clone(), row["w"]["q"]["a"].clone()), (json!(question), json!(answer)), "{row}");
    }
}

#[test]
fn a_question_still_waiting_for_you_is_never_taken_for_over() {
    let waiting = json!({ "type": "user_input_request", "status": "running", "text": "", "updatedAt": "2026-11-06T10:00:30Z" });
    let long_after = (iso_seconds("2026-11-06T10:00:30Z") + 3_600) * 1000;
    let found = FoundWork::from_item(&waiting, 4, long_after).unwrap();
    assert!(!found.ended);
    assert_eq!(found.label, "Input requested");
    let row = &work_rows(&[found], 0, None, &[])[0].1;
    assert_eq!((row["x"].clone(), row["w"]["k"].clone(), row["w"]["still"].clone()), (json!("Input requested"), json!("q"), json!(1)));
    assert!(row["w"]["q"].is_null(), "{row}");
    let mut tool = tool_item(5, "Read", None);
    tool["status"] = json!("running");
    assert!(FoundWork::from_item(&tool, 5, long_after).unwrap().ended, "a tool left running does count as over");
}

#[test]
fn a_turn_whose_run_is_not_known_to_have_finished_stays_open() {
    let rig = fold_rig(63_000_000, "completed", a_turn(), json!([]));
    assert!(view_items(&rig).iter().all(|i| i["f"].is_null() && i["w"]["fold"].is_null()));
}

fn at(mut item: Value, time: &str) -> Value {
    item["updatedAt"] = json!(time);
    item
}

#[test]
fn a_message_sent_into_a_turn_splits_it_at_that_message_with_each_part_folded_on_its_own() {
    let activity = vec![
        said(0, "user_message", "go"),
        in_run(said(1, "reasoning", "thinking it over"), "r1"),
        in_run(said(2, "assistant_message", "working on it"), "r1"),
        at(in_run(said(3, "user_message", "first rebase"), "r1"), "2026-11-06T10:01:00Z"),
        in_run(tool_item(4, "Read", None), "r1"),
        in_run(said(5, "assistant_message", "rebasing"), "r1"),
        at(in_run(said(6, "assistant_message", "all done"), "r1"), "2026-11-06T10:02:47Z"),
    ];
    let rig = fold_rig(67_000_000, "completed", activity, json!([run_of("r1", "completed")]));
    let items = view_items(&rig);
    assert_eq!(texts(&rig), ["go", "Worked for 2m 47s", "thinking it over", "working on it", "first rebase", "Continued for 1m 47s", "Read 1 file", "rebasing", "all done"]);
    // Each opens only its own part, and the message between them is in neither.
    assert_eq!(items[1]["w"]["l"], "f2");
    assert_eq!((items[2]["f"].clone(), items[3]["f"].clone()), (json!("f2"), json!("f2")));
    assert!(items[4]["f"].is_null(), "{}", items[4]);
    assert_eq!(items[5]["w"]["l"], "f8");
    assert_eq!((items[6]["f"].clone(), items[7]["f"].clone()), (json!("f8"), json!("f8")));
    assert!(items[8]["f"].is_null(), "{}", items[8]);
}

#[test]
fn a_continued_part_lasts_until_the_last_tool_of_its_rows() {
    let activity = vec![
        said(0, "user_message", "go"),
        in_run(said(1, "assistant_message", "working on it"), "r1"),
        at(in_run(said(2, "user_message", "one"), "r1"), "2026-11-06T10:01:00Z"),
        at(in_run(tool_item(3, "Read", None), "r1"), "2026-11-06T10:01:10Z"),
        at(in_run(tool_item(4, "Read", None), "r1"), "2026-11-06T10:01:50Z"),
        at(in_run(said(5, "user_message", "two"), "r1"), "2026-11-06T10:02:00Z"),
        at(in_run(tool_item(6, "Read", None), "r1"), "2026-11-06T10:02:10Z"),
        at(in_run(said(7, "assistant_message", "all done"), "r1"), "2026-11-06T10:02:30Z"),
    ];
    let rig = fold_rig(69_000_000, "completed", activity, json!([run_of("r1", "completed")]));
    assert_eq!(texts(&rig), ["go", "Worked for 2m 47s", "working on it", "one", "Continued for 50s", "Read 2 files", "two", "Continued for 30s", "Read 1 file", "all done"]);
}

#[test]
fn back_to_back_messages_sent_into_a_turn_split_it_once_after_the_last() {
    let activity = vec![
        said(0, "user_message", "go"),
        in_run(said(1, "assistant_message", "working on it"), "r1"),
        at(in_run(said(2, "user_message", "one"), "r1"), "2026-11-06T10:00:40Z"),
        at(in_run(said(3, "user_message", "two"), "r1"), "2026-11-06T10:01:00Z"),
        in_run(tool_item(4, "Read", None), "r1"),
        at(in_run(said(5, "assistant_message", "all done"), "r1"), "2026-11-06T10:02:00Z"),
    ];
    let rig = fold_rig(68_000_000, "completed", activity, json!([run_of("r1", "completed")]));
    assert_eq!(texts(&rig), ["go", "Worked for 2m 47s", "working on it", "one", "two", "Continued for 1m 0s", "Read 1 file", "all done"]);
}

#[test]
fn durations_read_as_t3_says_them() {
    // Seconds show whenever minutes do (T3 0.1.9); hours alone stay bare.
    for (seconds, said) in [
        (22, "22s"),
        (59, "59s"),
        (60, "1m 0s"),
        (167, "2m 47s"),
        (720, "12m 0s"),
        (736, "12m 16s"),
        (3600, "1h"),
        (3605, "1h 5s"),
        (3660, "1h 1m 0s"),
    ] {
        assert_eq!(format_duration(seconds), said, "{seconds}s");
    }
}

#[test]
fn a_row_covers_no_more_than_the_one_read_that_opens_it_can_return() {
    let work: Vec<FoundWork> = (1..=130).map(|position| FoundWork { position, kind: WorkKind::Read, label: String::new(), ended: true, answer: None, answered: false, at: 0 }).collect();
    let spans: Vec<Value> = work_rows(&work, 0, None, &[]).into_iter().map(|(_, row)| row["w"].clone()).collect();
    assert_eq!(spans, [json!({ "p": 1, "l": 100, "k": "r" }), json!({ "p": 101, "l": 130, "k": "r" })]);
}

#[test]
fn a_row_of_one_kind_of_work_has_its_icon_and_a_mix_has_the_hammer() {
    let row_of = |kinds: &[WorkKind]| {
        let work: Vec<FoundWork> = kinds.iter().enumerate().map(|(i, kind)| FoundWork { position: i as u64 + 1, kind: *kind, label: String::new(), ended: true, answer: None, answered: false, at: 0 }).collect();
        work_rows(&work, 0, None, &[])[0].1.clone()
    };
    assert_eq!(row_of(&[WorkKind::Command, WorkKind::Command])["w"]["k"], "c");
    assert_eq!(row_of(&[WorkKind::Read])["w"]["k"], "r");
    assert_eq!(row_of(&[WorkKind::Edit])["w"]["k"], "e");
    assert_eq!(row_of(&[WorkKind::Search])["w"]["k"], "s");
    assert_eq!(row_of(&[WorkKind::Web])["w"]["k"], "w");
    assert_eq!(row_of(&[WorkKind::Read, WorkKind::Command])["w"]["k"], "t");
    assert_eq!(row_of(&[WorkKind::Search, WorkKind::Web])["x"], "Ran 2 searches");
}

#[test]
fn the_turn_still_going_is_headed_by_when_it_started() {
    let rig = fold_rig(64_000_000, "running", a_turn(), json!([run_of("r1", "running"), run_of("r0", "completed")]));
    let items = view_items(&rig);
    assert_eq!(items[0]["x"], "go");
    assert_eq!(items[1]["w"]["live"], iso_seconds("2026-11-06T10:00:00Z"));
    assert_eq!(items[1]["w"]["still"], 1);
    // Not once it has ended.
    let done = fold_rig(65_000_000, "completed", a_turn(), json!([run_of("r1", "completed")]));
    assert!(view_items(&done).iter().all(|i| i["w"]["live"].is_null()));
}

#[test]
fn a_turn_with_nothing_to_show_yet_still_says_it_is_working() {
    let activity = vec![said(0, "user_message", "go")];
    let rig = fold_rig(66_000_000, "running", activity, json!([run_of("r1", "running")]));
    let items = view_items(&rig);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(items[1]["w"]["live"].is_number());
}

#[test]
fn a_long_row_is_cut_into_code_boxes_and_says_when_it_stops() {
    let text = "line of output\n".repeat(3_000);
    let body = detail_segments(&[json!({ "type": "command_execution", "text": text })]);
    assert!(body.len() > 5, "{}", body.len());
    let shown: usize = body.iter().filter_map(|s| s["c"].as_str()).map(|c| c.chars().count()).sum();
    assert_eq!(shown, DETAIL_CHARS);
    assert_eq!(body.last().unwrap(), "… the rest is in T3");
    assert!(body.iter().filter_map(|s| s["c"].as_str()).all(|c| c.chars().count() <= DETAIL_PIECE + 500));
}

#[test]
fn a_thread_only_getting_newer_spends_no_update_until_there_is_something_to_show() {
    let mut rig = work_rig(55_000_000, "running");
    rig.advance(20_000);
    rig.bridge.tick();
    let settled = rig.publishes();
    rig.t3.set("running", "2026-11-06T10:05:00Z");
    rig.advance(20_000);
    rig.bridge.tick();
    assert_eq!(rig.publishes(), settled, "a new time alone spent an update");
    rig.t3.set("completed", "2026-11-06T10:06:00Z");
    rig.advance(20_000);
    rig.bridge.tick();
    assert!(rig.publishes() > settled, "a status change didn't reach the game");
}

#[test]
fn a_read_only_sign_in_shows_on_the_game_s_top_line_until_one_can_change_threads() {
    let mut rig = Rig::new(30_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["auth"].is_null());
    assert!(!rig.bridge.status().sign_in_read_only);
    let latest = |rig: &Rig| {
        let written = rig.written.lock().unwrap();
        written.slots.iter().max_by_key(|(n, _)| **n).map(|(_, lua)| lua.clone()).unwrap_or_default()
    };

    // T3 granted Read only: the game says so where it says a sign-in was refused, right away.
    rig.bridge.set_sign_in_read_only(true);
    rig.advance(2000);
    rig.bridge.tick();
    assert_eq!(rig.bridge.snapshot()["auth"], crate::app::shown(READ_ONLY_LINE));
    // A Mac: the menu bar's item, or under `t3wow run` (no menu, as in tests) t3wow login.
    #[cfg(target_os = "macos")]
    {
        assert_eq!(rig.bridge.snapshot()["auth"], "Read-only T3 sign-in: run t3wow login again, pick Auto or Full access");
        assert_eq!(READ_ONLY_LINE.0, "Read-only T3 sign-in: choose Sign in to T3… in the menu bar, pick Auto or Full access");
    }
    assert!(rig.bridge.status().sign_in_read_only, "the tray's line says it too");
    assert!(latest(&rig).contains("Read-only T3 sign-in"), "{}", latest(&rig));

    // A refused sign-in is the bigger problem, and says what to do about it.
    let refused = format!("T3 refused the sign-in (401). {}", crate::app::shown(crate::t3::SIGN_IN_AGAIN));
    rig.bridge.auth_error = Some(refused.clone());
    assert_eq!(rig.bridge.snapshot()["auth"], refused.as_str());
    rig.bridge.auth_error = None;

    // Signed in again with Auto: the line goes.
    rig.bridge.set_sign_in_read_only(false);
    rig.advance(2000);
    rig.bridge.tick();
    assert!(rig.bridge.snapshot()["auth"].is_null());
    assert!(!latest(&rig).contains("Read-only T3 sign-in"), "{}", latest(&rig));
}

/// The update number (g) in slot `n`.
fn update_in(rig: &Rig, n: u32) -> u64 {
    let lua = rig.slot(n);
    let at = lua.find(",g=").unwrap_or_else(|| panic!("no g in slot {n}: {lua}")) + 3;
    lua[at..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap()
}

/// Whether slot `n` carries the open thread and the thread list, and what it says it left out.
fn parts_in(rig: &Rig, n: u32) -> (bool, bool, String) {
    let lua = rig.slot(n);
    let same = lua.find("same={").map(|at| lua[at + 5..].chars().take_while(|&c| c != '}').collect::<String>() + "}").unwrap_or_default();
    (lua.contains(",view={"), lua.contains(",threads={"), same)
}

/// A change that answers a command but leaves the parts alone: the window losing focus.
fn ack_only(rig: &mut Rig, s: u64, l: u32, g: Option<u64>) {
    let mut frame = json!({ "k": "c1", "u": "ui1", "n": 0, "l": l, "q": [{ "s": s, "t": "ui", "o": true, "f": false }] });
    if let Some(g) = g {
        frame["g"] = json!(g);
    }
    rig.frame(frame);
    rig.advance(2_000);
    rig.bridge.tick();
}

#[test]
fn an_update_leaves_out_what_the_game_holds_but_the_first_slots_carry_everything() {
    let mut rig = Rig::new(5_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "e": "mac", "id": "t1" }] }));
    rig.bridge.tick();
    let first = update_in(&rig, 1);
    assert_eq!(parts_in(&rig, 1), (true, true, String::new()));
    assert!(rig.slot(1).contains(",hx={"), "{}", rig.slot(1));

    // Until the game says it holds them, every slot carries the parts.
    ack_only(&mut rig, 3, 4, None);
    assert_eq!(parts_in(&rig, 4), (true, true, String::new()));

    // The game says it is in step with the latest update: the next one leaves them out of
    // the slots past the first three, and names them.
    let latest = update_in(&rig, 4);
    assert!(latest > first);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "g": latest, "q": [] }));
    ack_only(&mut rig, 4, 2, Some(latest));
    let (view, threads, same) = parts_in(&rig, 4);
    assert!(!view && !threads, "{}", rig.slot(4));
    assert!(same.contains("\"view\"") && same.contains("\"threads\""), "{same}");
    assert!(rig.slot(4).len() < rig.slot(2).len(), "{} vs {} bytes", rig.slot(4).len(), rig.slot(2).len());
    // Slots 2 and 3 have the same update in full: a Reload UI starts from slot 1 on.
    assert_eq!(update_in(&rig, 2), update_in(&rig, 4));
    assert_eq!(parts_in(&rig, 2), (true, true, String::new()));
    assert_eq!(parts_in(&rig, 3), (true, true, String::new()));
}

#[test]
fn a_part_that_changes_is_sent_until_the_game_is_in_step_and_changing_back_doesnt_skip_it() {
    let mut rig = Rig::new(6_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "e": "mac", "id": "t1" }] }));
    rig.bridge.tick();
    let held = update_in(&rig, 4);
    ack_only(&mut rig, 3, 4, Some(held));
    assert!(!parts_in(&rig, 4).0, "not left out once in step");

    // The thread finishes: the list and the open thread change and go out in full, then
    // again with the next update, as the game hasn't said it took them.
    rig.t3.set("completed", "2026-11-06T10:05:00Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [] }));
    rig.advance(11_000);
    rig.bridge.tick();
    let changed = update_in(&rig, 4);
    assert_eq!(parts_in(&rig, 4), (true, true, "{\"projects\"}".to_string()));
    // A frame still on screen from before it doesn't count.
    ack_only(&mut rig, 4, 4, Some(held));
    assert_eq!(parts_in(&rig, 4), (true, true, "{\"projects\"}".to_string()));

    // Back as it was, which the game held before: still sent, as it may hold the change.
    rig.t3.set("running", "2026-11-06T10:00:00Z");
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [] }));
    rig.advance(11_000);
    rig.bridge.tick();
    assert_ne!(update_in(&rig, 4), changed);
    assert_eq!(parts_in(&rig, 4), (true, true, "{\"projects\"}".to_string()));

    // In step again: left out again.
    let latest = update_in(&rig, 4);
    ack_only(&mut rig, 5, 4, Some(latest));
    assert!(!parts_in(&rig, 4).0);

    // The game didn't hold a part an update left out (g=0): all of them go again, though
    // nothing else changed.
    let before = update_in(&rig, 4);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "g": 0, "q": [] }));
    rig.advance(2_000);
    rig.bridge.tick();
    assert_ne!(update_in(&rig, 4), before, "nothing sent");
    assert_eq!(parts_in(&rig, 4), (true, true, String::new()));
}

#[test]
fn a_new_ui_session_gets_every_part() {
    let mut rig = Rig::new(7_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 4, "q": [{ "s": 1, "t": "ui", "o": true }, { "s": 2, "t": "open", "e": "mac", "id": "t1" }] }));
    rig.bridge.tick();
    let latest = update_in(&rig, 4);
    ack_only(&mut rig, 3, 4, Some(latest));
    assert!(!parts_in(&rig, 4).0);

    // A Reload UI: the new session's frame names the update it loaded from slot 1, the
    // latest one, but it holds nothing of this session's yet.
    let latest = update_in(&rig, 4);
    rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 4, "g": latest, "q": [{ "s": 1, "t": "ui", "o": true }] }));
    rig.advance(2_000);
    rig.bridge.tick();
    assert_eq!(parts_in(&rig, 4), (true, true, String::new()), "{}", rig.slot(4));
}

// ---- long commands in parts ----

/// A frame carrying part `index` of `count` of long command `s`.
fn part_frame(index: usize, count: usize, s: u64, zlib: bool, session: &str, bytes: &[u8]) -> Vec<u8> {
    let mut pt = json!({ "i": index, "n": count, "s": s });
    if zlib {
        pt["z"] = json!(1);
    }
    let header = json!({ "k": "c1", "u": session, "n": 0, "l": 1, "p": 1, "pt": pt });
    crate::codec::encode_signed_part_frame(index as u16, &header.to_string(), bytes, TEST_KEY)
}

fn send_parts(rig: &mut Rig, cells: Vec<u8>) {
    let at = *rig.clock.lock().unwrap();
    rig.bridge.on_capture(CaptureMessage::Strip(cells, at));
}

/// `command` as the JSON the addon cuts up, in parts of `size` bytes.
fn cut(command: &Value, size: usize) -> Vec<Vec<u8>> {
    command.to_string().into_bytes().chunks(size).map(<[u8]>::to_vec).collect()
}

#[test]
fn long_commands_drawn_by_the_addon_arrive_whole_and_once() {
    let fixture: Value = serde_json::from_str(include_str!("../../tests/fixtures/parts.json")).unwrap();
    for long in fixture["long"].as_array().unwrap() {
        let mut rig = Rig::new(40_000_000);
        // Round and round, as the game draws them until the ack, and starting anywhere. The
        // fixture's frames were drawn by an addon without a key: they go in as signed ones.
        for _ in 0..3 {
            for frame in long["frames"].as_array().unwrap().iter().rev() {
                let cells: Vec<u8> = frame["cells"].as_str().unwrap().bytes().map(|b| b - b'0').collect();
                let decoded = crate::codec::decode_cells(&cells).unwrap();
                let header: Value = serde_json::from_str(&decoded.payload).unwrap();
                let at = *rig.clock.lock().unwrap();
                rig.bridge.on_frame(&header, decoded.part, true, at);
            }
        }
        rig.bridge.tick();
        let sends = rig.t3.calls_to("t3_thread_send");
        assert_eq!(sends.len(), 1, "{}", long["name"]);
        assert_eq!(sends[0]["message"], long["command"]["m"], "{}", long["name"]);
        // One update answers the whole message, the same as for a short one.
        let s = long["command"]["s"].as_u64().unwrap();
        assert_eq!(rig.bridge.link.acked["c1"], s);
        let mut short = Rig::new(40_000_000);
        short.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 2, "p": 1, "q": [{ "s": s, "t": "send", "id": "t1", "m": "hi" }] }));
        short.bridge.tick();
        assert_eq!(rig.written.lock().unwrap().slots.len(), short.written.lock().unwrap().slots.len());
        assert_eq!(rig.raised(), short.raised());
    }
}

#[test]
fn a_cut_through_a_letter_is_joined_before_it_is_read() {
    let mut rig = Rig::new(41_000_000);
    let message = "€".repeat(3000);
    let command = json!({ "s": 1, "t": "send", "id": "t1", "m": message });
    let parts = cut(&command, 2591);
    assert!(std::str::from_utf8(&parts[0]).is_err(), "the cut should land inside a letter");
    let count = parts.len();
    for (i, part) in parts.iter().enumerate() {
        send_parts(&mut rig, part_frame(i + 1, count, 1, false, "ui1", part));
    }
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send")[0]["message"], json!(message));
}

#[test]
fn parts_read_after_a_companion_restart_still_make_the_message() {
    let mut rig = Rig::new(42_000_000);
    let command = json!({ "s": 1, "t": "send", "id": "t1", "m": "x".repeat(6000) });
    let parts = cut(&command, 2591);
    let count = parts.len();
    send_parts(&mut rig, part_frame(1, count, 1, false, "ui1", &parts[0]));
    // A restarted companion has only what it saved, and that has no parts in it.
    rig.bridge.long_command = None;
    rig.bridge.queued.clear();
    for (i, part) in parts.iter().enumerate() {
        send_parts(&mut rig, part_frame(i + 1, count, 1, false, "ui1", part));
    }
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 1);
}

#[test]
fn a_reload_mid_send_starts_over_and_t3_can_tell_it_is_the_same_message() {
    let mut rig = Rig::new(43_000_000);
    let command = json!({ "s": 5, "t": "send", "id": "t1", "m": "y".repeat(6000) });
    let parts = cut(&command, 2591);
    let count = parts.len();
    // All but the last part, then a /reload: the new session's parts can't mix with the old.
    for (i, part) in parts[..count - 1].iter().enumerate() {
        send_parts(&mut rig, part_frame(i + 1, count, 5, false, "ui1", part));
    }
    send_parts(&mut rig, part_frame(count, count, 5, false, "ui2", &parts[count - 1]));
    rig.bridge.tick();
    assert!(rig.t3.calls_to("t3_thread_send").is_empty(), "joined parts across UI sessions");
    for (i, part) in parts.iter().enumerate() {
        send_parts(&mut rig, part_frame(i + 1, count, 5, false, "ui2", part));
    }
    rig.bridge.tick();
    let first = rig.t3.calls_to("t3_thread_send");
    assert_eq!(first.len(), 1);
    assert_eq!(rig.bridge.link.acked["c1"], 5);

    // Run, but the ack never reached the game before another /reload: drawn again, it goes
    // to T3 with the same request id, which T3 ignores.
    for (i, part) in parts.iter().enumerate() {
        send_parts(&mut rig, part_frame(i + 1, count, 5, false, "ui3", part));
    }
    rig.advance(5000);
    rig.bridge.tick();
    let sends = rig.t3.calls_to("t3_thread_send");
    assert_eq!(sends.len(), 2);
    assert_eq!(sends[0]["clientRequestId"], sends[1]["clientRequestId"]);
}

#[test]
fn after_a_crash_rolls_numbers_back_a_long_command_still_runs() {
    let mut rig = Rig::new(44_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 9, "t": "send", "id": "t1", "m": "before" }] }));
    rig.bridge.tick();
    assert_eq!(rig.bridge.link.acked["c1"], 9);
    // The new session's first frame is a part numbered below what was acked.
    let command = json!({ "s": 2, "t": "send", "id": "t1", "m": "z".repeat(6000) });
    let parts = cut(&command, 2591);
    let count = parts.len();
    for (i, part) in parts.iter().enumerate() {
        send_parts(&mut rig, part_frame(i + 1, count, 2, false, "ui2", part));
    }
    rig.advance(5000);
    rig.bridge.tick();
    assert_eq!(rig.t3.calls_to("t3_thread_send").len(), 2);
    assert_eq!(rig.bridge.link.acked["c1"], 2);
}

#[test]
fn the_wait_after_a_reload_names_the_long_command_so_the_first_ack_cannot_drop_it() {
    // The old session got as far as 9; the saved command is numbered 2 after a crash, or 9
    // itself if it failed and that news went with the old session. Either way it must stay.
    for pending in [2u64, 9] {
        let mut rig = Rig::new(50_000_000);
        rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 9, "t": "send", "id": "t1", "m": "before" }] }));
        rig.bridge.tick();
        assert_eq!(rig.bridge.link.acked["c1"], 9);

        // Only the header until the game knows this companion takes parts.
        rig.frame(json!({ "k": "c1", "u": "ui2", "n": 0, "l": 1, "p": 1, "pt": { "s": pending } }));
        assert_eq!(rig.bridge.link.acked["c1"], pending - 1);
        rig.advance(5000);
        rig.bridge.tick();
        let inbox = rig.written.lock().unwrap().slots.values().last().cloned().unwrap();
        assert!(inbox.contains(&format!("u=\"ui2\",ack={},", pending - 1)), "{inbox}");

        // Then the parts run it.
        let command = json!({ "s": pending, "t": "send", "id": "t1", "m": "w".repeat(6000) });
        let parts = cut(&command, 2591);
        let count = parts.len();
        for (i, part) in parts.iter().enumerate() {
            send_parts(&mut rig, part_frame(i + 1, count, pending, false, "ui2", part));
        }
        rig.advance(5000);
        rig.bridge.tick();
        assert_eq!(rig.t3.calls_to("t3_thread_send").last().unwrap()["message"], command["m"]);
        assert_eq!(rig.bridge.link.acked["c1"], pending);
    }
}

#[test]
fn unreadable_parts_come_back_as_a_failure_so_the_game_stops_drawing_them() {
    for (zlib, bytes) in [(true, b"not zlib at all".to_vec()), (false, b"{not json".to_vec())] {
        let mut rig = Rig::new(45_000_000);
        send_parts(&mut rig, part_frame(1, 1, 3, zlib, "ui1", &bytes));
        rig.bridge.tick();
        assert!(rig.t3.calls_to("t3_thread_send").is_empty());
        assert_eq!(rig.bridge.link.acked["c1"], 3);
        let inbox = rig.slot(1);
        assert!(inbox.contains("read that long message"), "{inbox}");
    }
}

#[test]
fn a_small_part_cannot_inflate_past_the_cap() {
    let bomb = miniz_oxide::deflate::compress_to_vec_zlib(&vec![b' '; 2_000_000], 6);
    assert!(bomb.len() < 2591, "the bomb fits in a frame ({} bytes)", bomb.len());
    let mut rig = Rig::new(46_000_000);
    send_parts(&mut rig, part_frame(1, 1, 3, true, "ui1", &bomb));
    rig.bridge.tick();
    assert!(rig.t3.calls_to("t3_thread_send").is_empty());
    assert!(rig.slot(1).contains("read that long message"));
}

#[test]
fn a_part_with_impossible_numbers_is_ignored() {
    let mut rig = Rig::new(47_000_000);
    for cells in [part_frame(1, 17, 1, false, "ui1", b"x"), part_frame(0, 2, 1, false, "ui1", b"x"), part_frame(3, 2, 1, false, "ui1", b"x")] {
        send_parts(&mut rig, cells);
    }
    assert!(rig.bridge.long_command.is_none());
    rig.bridge.tick();
    assert_eq!(rig.bridge.link.acked.get("c1").copied().unwrap_or(0), 0);
}

#[test]
fn a_part_for_a_command_already_handled_is_ignored() {
    let mut rig = Rig::new(48_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 4, "t": "send", "id": "t1", "m": "done" }] }));
    rig.bridge.tick();
    send_parts(&mut rig, part_frame(1, 2, 4, false, "ui1", b"x"));
    assert!(rig.bridge.long_command.is_none());
}

#[test]
fn every_update_says_long_commands_are_welcome() {
    let mut rig = Rig::new(49_000_000);
    rig.frame(json!({ "k": "c1", "u": "ui1", "n": 0, "l": 1, "q": [{ "s": 1, "t": "hello", "o": false }] }));
    rig.bridge.tick();
    assert!(rig.slot(1).contains("lm=1"), "{}", rig.slot(1));
}

mod live;

/// The menu bar app names its own item for lost signal files; `t3wow run` on a Mac (no
/// menu, as in tests) the command.
#[cfg(target_os = "macos")]
#[test]
fn a_mac_names_the_menu_bar_item_or_the_command_for_lost_signal_files() {
    assert!(SIGNALS_LOST.0.ends_with("or choose Repair addon files from its menu bar icon)"), "{}", SIGNALS_LOST.0);
    assert!(!SIGNALS_LOST.0.contains("tray") && SIGNALS_LOST.1.contains("run t3wow install"));
    assert_eq!(signals_lost(), SIGNALS_LOST.1);
}
