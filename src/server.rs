use std::{
    io::Read,
    path::PathBuf,
    sync::mpsc::Sender,
    thread::{self, JoinHandle},
};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tiny_http::{Header, Method, Request, Response, Server};

use crate::{
    autostart,
    config::Config,
    engine::{Input, SharedStatus, Status},
    presets::{self, Pattern},
};

const PAGE: &str = include_str!("ui.html");
const BODY_LIMIT: u64 = 512 * 1024;

pub struct Context {
    pub port: u16,
    pub config_path: PathBuf,
    pub inputs: Sender<Input>,
    pub status: SharedStatus,
    pub show: Box<dyn Fn() + Send>,
}

#[derive(Deserialize)]
struct TestBody {
    command: String,
}

#[derive(Serialize)]
struct State {
    config: Config,
    config_error: Option<String>,
    config_path: String,
    defaults: Config,
    patterns: Vec<Pattern>,
    status: Status,
    autostart: bool,
}

#[derive(Serialize)]
struct Live {
    status: Status,
    autostart: bool,
}

#[derive(Deserialize)]
struct AutostartBody {
    enabled: bool,
}

struct Reply {
    code: u16,
    kind: &'static str,
    body: String,
}

fn json_reply(code: u16, value: impl Serialize) -> Reply {
    match serde_json::to_string(&value) {
        Ok(body) => Reply {
            code,
            kind: "application/json; charset=utf-8",
            body,
        },
        Err(err) => Reply {
            code: 500,
            kind: "text/plain; charset=utf-8",
            body: err.to_string(),
        },
    }
}

fn failure(code: u16, text: impl Into<String>) -> Reply {
    json_reply(code, json!({ "error": text.into() }))
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|header| header.field.equiv(name))
        .map(|header| header.value.as_str())
}

fn local(value: &str, prefix: &str, port: u16) -> bool {
    ["127.0.0.1", "localhost"]
        .iter()
        .any(|host| value == format!("{prefix}{host}:{port}"))
}

fn body(request: &mut Request) -> Result<String, String> {
    let mut text = String::new();
    request
        .as_reader()
        .take(BODY_LIMIT)
        .read_to_string(&mut text)
        .map_err(|err| err.to_string())?;
    Ok(text)
}

fn status(context: &Context) -> Status {
    context
        .status
        .lock()
        .map(|status| status.clone())
        .unwrap_or_default()
}

fn state(context: &Context) -> Reply {
    let (config, config_error) = match Config::load(&context.config_path) {
        Ok(config) => (config, None),
        Err(err) => (Config::default(), Some(err.to_string())),
    };
    json_reply(
        200,
        State {
            config,
            config_error,
            config_path: context.config_path.display().to_string(),
            defaults: Config::default(),
            patterns: presets::patterns(),
            status: status(context),
            autostart: autostart::enabled(&context.config_path),
        },
    )
}

fn save(request: &mut Request, context: &Context) -> Reply {
    let config = body(request).and_then(|text| {
        serde_json::from_str::<Config>(&text).map_err(|err| err.to_string())
    });
    let config = match config {
        Ok(config) => config,
        Err(text) => return failure(400, text),
    };
    if let Err(err) = config.save(&context.config_path) {
        return failure(500, err.to_string());
    }
    let _ = context.inputs.send(Input::Reload);
    json_reply(200, json!({ "ok": true }))
}

fn test(request: &mut Request, context: &Context) -> Reply {
    let parsed = body(request).and_then(|text| {
        serde_json::from_str::<TestBody>(&text).map_err(|err| err.to_string())
    });
    let command = match parsed {
        Ok(parsed) => parsed.command,
        Err(text) => return failure(400, text),
    };
    if command.split_whitespace().next() == Some("quit") {
        return failure(400, "not allowed");
    }
    let _ = context.inputs.send(Input::Wake);
    let _ = context.inputs.send(Input::Test(command));
    json_reply(200, json!({ "ok": true }))
}

fn toggle_autostart(request: &mut Request, context: &Context) -> Reply {
    let parsed = body(request).and_then(|text| {
        serde_json::from_str::<AutostartBody>(&text).map_err(|err| err.to_string())
    });
    let enabled = match parsed {
        Ok(parsed) => parsed.enabled,
        Err(text) => return failure(400, text),
    };
    match autostart::set(enabled, &context.config_path) {
        Ok(()) => json_reply(
            200,
            json!({ "autostart": autostart::enabled(&context.config_path) }),
        ),
        Err(err) => failure(500, err.to_string()),
    }
}

fn route(request: &mut Request, context: &Context) -> Reply {
    let host_ok = header(request, "Host").is_some_and(|host| local(host, "", context.port));
    if !host_ok {
        return failure(403, "forbidden host");
    }
    let read_only = matches!(request.method(), Method::Get);
    let origin_ok =
        header(request, "Origin").is_none_or(|origin| local(origin, "http://", context.port));
    if !read_only && !origin_ok {
        return failure(403, "forbidden origin");
    }

    let path = request.url().split('?').next().unwrap_or("").to_owned();
    match (request.method(), path.as_str()) {
        (Method::Get, "/") => Reply {
            code: 200,
            kind: "text/html; charset=utf-8",
            body: PAGE.to_owned(),
        },
        (Method::Get, "/api/state") => {
            let _ = context.inputs.send(Input::Wake);
            state(context)
        }
        (Method::Get, "/api/status") => {
            let _ = context.inputs.send(Input::Wake);
            json_reply(
                200,
                Live {
                    status: status(context),
                    autostart: autostart::enabled(&context.config_path),
                },
            )
        }
        (Method::Put, "/api/config") => save(request, context),
        (Method::Post, "/api/test") => test(request, context),
        (Method::Post, "/api/autostart") => toggle_autostart(request, context),
        (Method::Post, "/api/show") => {
            (context.show)();
            json_reply(200, json!({ "ok": true }))
        }
        _ => failure(404, "not found"),
    }
}

pub fn spawn(server: Server, context: Context) -> JoinHandle<()> {
    thread::spawn(move || {
        for mut request in server.incoming_requests() {
            let reply = route(&mut request, &context);
            let mut response = Response::from_string(reply.body).with_status_code(reply.code);
            for (name, value) in [
                ("Content-Type", reply.kind),
                ("Cache-Control", "no-store"),
                ("X-Content-Type-Options", "nosniff"),
            ] {
                if let Ok(header) = Header::from_bytes(name.as_bytes(), value.as_bytes()) {
                    response.add_header(header);
                }
            }
            let _ = request.respond(response);
        }
    })
}
