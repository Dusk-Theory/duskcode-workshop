use anyhow::Result;
use chrono::{DateTime, Local};
use rusqlite::{Connection, functions::FunctionFlags, params};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};

const PAGE: i64 = 10;
#[derive(Default)]
struct Panel {
    archived: bool,
    unread: bool,
    query: String,
    offset: i64,
    selected: Option<i64>,
}

fn button(id: &str, label: &str, primary: bool) -> Value {
    json!({"kind":"button","id":id,"label":label,"primary":primary})
}
fn row(children: Vec<Value>) -> Value {
    json!({"kind":"row","children":children})
}
fn text(s: &str, size: &str, tone: &str) -> Value {
    json!({"kind":"text","text":s,"size":size,"tone":tone})
}
fn stamp(secs: i64) -> String {
    DateTime::from_timestamp(secs, 0)
        .map(|d| d.with_timezone(&Local).format("%d.%m.%Y %H:%M").to_string())
        .unwrap_or_default()
}

impl Panel {
    fn event(&mut self, db: &Connection, msg: &Value) -> Result<()> {
        let e = &msg["event"];
        let widget = msg["widget"].as_str().unwrap_or_default();
        match (widget, e["kind"].as_str(), self.selected) {
            ("letters", Some("select"), None) => {
                if let Some(id) = e["item"].as_str().and_then(|i| i.parse::<i64>().ok())
                    && db.execute(
                        "UPDATE letters SET unread=0 WHERE id=? AND archived=?",
                        params![id, self.archived],
                    )? == 1
                {
                    self.selected = Some(id);
                }
            }
            ("search", Some("input"), None) => {
                self.query = e["value"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .take(200)
                    .collect();
                self.offset = 0;
            }
            ("inbox" | "archive" | "unread", Some("click"), None) => {
                self.archived = widget == "archive";
                self.unread = widget == "unread";
                self.offset = 0;
            }
            ("older", Some("click"), None) => self.offset += PAGE,
            ("newer", Some("click"), None) => self.offset = (self.offset - PAGE).max(0),
            ("back", Some("click"), Some(_)) => self.selected = None,
            ("move" | "mark", Some("click"), Some(id)) => {
                if widget == "mark" {
                    db.execute("UPDATE letters SET unread=1 WHERE id=?", [id])?;
                } else {
                    db.execute(
                        "UPDATE letters SET archived=? WHERE id=?",
                        params![!self.archived, id],
                    )?;
                }
                self.selected = None;
            }
            _ => {}
        }
        Ok(())
    }

    fn view(&mut self, db: &Connection, lang: &Value) -> Result<Value> {
        let t = |k: &str| lang[k].as_str().unwrap_or_default();
        let mut children = vec![];
        if let Some(id) = self.selected {
            let mut query = db.prepare(
                "SELECT subject,source,project,created,kind,body FROM letters WHERE id=?",
            )?;
            let mut rows = query.query([id])?;
            let r = rows.next()?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
            let s = |i: usize| r.get::<_, String>(i);
            let kind = s(4)?;
            let project = s(2)?;
            children.push(row(vec![
                button("back", t("back"), false),
                button("mark", t("mark"), false),
                button(
                    "move",
                    t(if self.archived { "restore" } else { "archive" }),
                    false,
                ),
            ]));
            children.push(text(
                t(&kind),
                "small",
                match kind.as_str() {
                    "blocked" => "danger",
                    "result" => "good",
                    _ => "normal",
                },
            ));
            children.push(text(&s(0)?, "title", "normal"));
            children.push(text(
                &format!("{} · {}", s(1)?, stamp(r.get(3)?)),
                "small",
                "muted",
            ));
            if !project.is_empty() {
                children.push(text(&project, "small", "muted"));
            }
            children.push(json!({"kind":"divider"}));
            children.push(text(&s(5)?, "body", "normal"));
        } else {
            let count: i64 = db.query_row(
                "SELECT count(*) FROM letters WHERE archived=0 AND unread=1",
                [],
                |r| r.get(0),
            )?;
            children.push(row(vec![
                button("inbox", t("inbox"), !self.archived && !self.unread),
                button("unread", &format!("{} {count}", t("unread")), self.unread),
                button("archive", t("archive"), self.archived),
            ]));
            children.push(
                json!({"kind":"input","id":"search","placeholder":t("search"),"value":self.query}),
            );
            let mut q=db.prepare("SELECT id,subject,source,project,created,kind,unread FROM letters
                WHERE archived=?1 AND (?2=0 OR unread=1) AND
                (?3='' OR instr(fold(subject||char(10)||source||char(10)||project||char(10)||body),?3)>0)
                ORDER BY id DESC LIMIT ?4 OFFSET ?5")?;
            let mut items = vec![];
            let mut rows = q.query(params![
                self.archived,
                self.unread,
                self.query.to_lowercase(),
                PAGE + 1,
                self.offset
            ])?;
            while let Some(r) = rows.next()? {
                let s = |i: usize| r.get::<_, String>(i);
                let title = format!("{}{}", if r.get::<_, bool>(6)? { "● " } else { "" }, s(1)?);
                let detail = [t(&s(5)?).to_owned(), s(2)?, s(3)?, stamp(r.get(4)?)]
                    .into_iter()
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                items.push(
                    json!({"id":r.get::<_,i64>(0)?.to_string(),"title":title,"detail":detail}),
                );
            }
            if items.is_empty() && self.offset > 0 {
                self.offset = 0;
                return self.view(db, lang);
            }
            let more = items.len() > PAGE as usize;
            items.truncate(PAGE as usize);
            if items.is_empty() {
                children.push(text(
                    t(if self.archived || self.unread || !self.query.is_empty() {
                        "none"
                    } else {
                        "empty"
                    }),
                    "body",
                    "muted",
                ));
            } else {
                children.push(json!({"kind":"list","id":"letters","items":items}));
            }
            let mut nav = vec![];
            if self.offset > 0 {
                nav.push(button("newer", t("newer"), false));
            }
            if more {
                nav.push(button("older", t("older"), false));
            }
            if !nav.is_empty() {
                children.push(row(nav));
            }
        }
        Ok(json!({"type":"view","part":"inbox","root":{"kind":"column","children":children}}))
    }
}

pub async fn run(db: Connection) -> Result<()> {
    db.create_scalar_function(
        "fold",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| Ok(ctx.get::<String>(0)?.to_lowercase()),
    )?;
    let settings: Value =
        serde_json::from_str(&std::env::var("DUSKCODE_PLUGIN_SETTINGS").unwrap_or_default())
            .unwrap_or_default();
    let lang: Value = serde_json::from_str(if settings["language"] == "Русский" {
        include_str!("ru.json")
    } else {
        include_str!("en.json")
    })?;
    let mut panel = Panel::default();
    let mut input = BufReader::new(tokio::io::stdin()).lines();
    let mut timer = tokio::time::interval(Duration::from_secs(2));
    let version = || db.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0));
    let mut seen = None;
    loop {
        tokio::select! {
            line=input.next_line()=>{
                let Some(line)=line? else{break};
                let msg:Value=serde_json::from_str(&line)?;
                if msg["part"]!="inbox"{continue}
                match msg["type"].as_str(){
                    Some("open")=>seen=Some(version()?),
                    Some("close")=>{seen=None;continue}
                    Some("event") if seen.is_some()=>if panel.event(&db,&msg).is_err(){
                        println!("{}",json!({"type":"notice","text":lang["error"]}));
                        continue
                    },
                    _=>continue
                }
            }
            _=timer.tick(),if seen.is_some() && panel.selected.is_none()=>{
                let next=Some(version()?);
                if seen==next{continue}
                seen=next;
            }
        }
        let view=panel.view(&db,&lang).unwrap_or_else(|_|json!({"type":"view","part":"inbox","root":text(lang["error"].as_str().unwrap(),"body","danger")}));
        println!("{view}");
    }
    Ok(())
}
