use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::Duration,
};

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "ai-mail-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Client(Child, Receiver<Value>);
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Client {
    fn new(root: &Path, mode: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ai-mail"))
            .arg(mode)
            .env("DUSKCODE_PLUGIN_DATA", root)
            .env("DUSKCODE_PLUGIN_SETTINGS", r#"{"language":"Русский"}"#)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, rx) = channel();
        thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                if tx
                    .send(serde_json::from_str(&line.unwrap()).unwrap())
                    .is_err()
                {
                    break;
                }
            }
        });
        Self(child, rx)
    }
    fn send(&mut self, msg: Value) {
        writeln!(self.0.stdin.as_mut().unwrap(), "{msg}").unwrap();
    }
    fn read(&self) -> Value {
        self.1.recv_timeout(Duration::from_secs(8)).unwrap()
    }
    fn request(&mut self, msg: Value) -> Value {
        self.send(msg);
        self.read()
    }
    fn agent(dir: &Path) -> Self {
        let mut server = Self::new(dir, "mcp");
        let init=server.request(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}));
        assert_eq!(init["result"]["serverInfo"]["name"], "ai-mail");
        server.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        let list = server.request(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], "send_mail");
        server
    }
    fn deliver(&mut self, args: Value) -> Value {
        self.request(json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"send_mail","arguments":args,"_meta":{"dev.duskcode/project":"/tmp/Atlas"}}}))["result"].clone()
    }
    fn event(&mut self, widget: &str, event: Value) -> Value {
        self.request(json!({"type":"event","part":"inbox","widget":widget,"event":event}))
    }
    fn click(&mut self, widget: &str) -> Value {
        self.event(widget, json!({"kind":"click"}))
    }
}
fn letter() -> Value {
    json!({"subject":"Сводка","source":"Weekly","body":"Готово","kind":"result"})
}
fn items(v: &Value) -> &Value {
    &v["root"]["children"][2]["items"]
}

#[test]
fn live_inbox() {
    let dir = Folder::new();
    let mut panel = Client::new(&dir.0, "panel");
    let open = json!({"type":"open","part":"inbox"});
    assert!(panel.request(open.clone()).to_string().contains("Входящие"));
    let mut agent = Client::agent(&dir.0);
    for (key, value) in [
        ("subject", "  "),
        ("source", "two\nlines"),
        ("kind", "admin"),
        ("to", "external"),
        ("body", &"a".repeat(3801)),
    ] {
        let mut bad = letter();
        bad[key] = json!(value);
        assert_eq!(agent.deliver(bad)["isError"], true);
    }
    assert_eq!(agent.deliver(letter())["isError"], false);
    let view = panel.read();
    assert!(
        items(&view)[0]["detail"]
            .as_str()
            .unwrap()
            .contains("Atlas")
    );
    assert_eq!(items(&view)[0]["title"], "● Сводка");
    let select = json!({"kind":"select","item":"1"});
    assert!(
        panel
            .event("letters", select.clone())
            .to_string()
            .contains("Готово")
    );
    assert_eq!(items(&panel.click("back"))[0]["title"], "Сводка");
    panel.event("letters", select.clone());
    assert_eq!(items(&panel.click("mark"))[0]["title"], "● Сводка");
    panel.event("letters", select.clone());
    assert!(items(&panel.click("move")).is_null());
    drop(panel);
    let mut panel = Client::new(&dir.0, "panel");
    panel.request(open);
    assert_eq!(items(&panel.click("archive"))[0]["title"], "Сводка");
    panel.event("letters", select);
    panel.click("move");
    panel.click("inbox");
    assert!(items(&panel.event("search", json!({"kind":"input","value":"missing"}))).is_null());
    assert_eq!(
        items(&panel.event("search", json!({"kind":"input","value":"ГОТОВО"})))[0]["title"],
        "Сводка"
    );
}

#[test]
fn writers_share_inbox() {
    let dir = Folder::new();
    thread::scope(|scope| {
        for i in 0..4 {
            let path = &dir.0;
            scope.spawn(move || {
                let mut agent = Client::agent(path);
                for j in 0..3 {
                    let mut msg = letter();
                    msg["source"] = json!(format!("chat {i}/{j}"));
                    assert_eq!(agent.deliver(msg)["isError"], false);
                }
            });
        }
    });
    let mut panel = Client::new(&dir.0, "panel");
    let view = panel.request(json!({"type":"open","part":"inbox"}));
    assert_eq!(items(&view).as_array().unwrap().len(), 10);
    assert_eq!(items(&panel.click("older")).as_array().unwrap().len(), 2);
    assert_eq!(items(&panel.click("newer"))[0]["id"], "12");
}
