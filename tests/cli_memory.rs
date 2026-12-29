//! `memory`: the programs of a test home, and what `memory close` asks to close.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

use std::fs::{self, File};
use std::process::Output;
use std::time::SystemTime;

use cclean::{StateFolder, TICKET_VARIABLE, make_ticket};
use common::{Home, asked, json, text};
use serde_json::{Value, json as value};

const NOTE: &str = r"C:\Apps\note.exe";

/// A test home with these processes.
struct Pc(Home);

impl Pc {
    fn new(processes: &[&str]) -> Self {
        let pc = Self(Home::new());
        pc.stand_in("processes.txt", &processes.join("\n"));
        pc
    }

    fn stand_in(&self, name: &str, text: &str) {
        let folder = self.0.dir.path().join("stand-ins");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(name), text).unwrap();
    }

    /// The commands that were written down instead of started.
    fn started(&self) -> String {
        fs::read_to_string(self.0.dir.path().join("stand-ins/started.txt")).unwrap_or_default()
    }

    fn list(&self) -> Value {
        json(&self.0.run(&["memory", "--json"]), 0)
    }

    fn plan(&self, app: &str) -> String {
        let plan = json(&self.0.run(&["plan", "memory", "close", app, "--json"]), 0);
        plan["plan"].as_str().unwrap().to_owned()
    }

    fn edit_plan(&self, plan: &str, change: impl FnOnce(&mut Value)) {
        let path = self.0.state().join(format!("plans/{plan}.json"));
        let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(&mut saved);
        fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    }

    /// The yes window for a plan, in which the owner types this.
    fn window(&self, plan: &str, typed: &str) -> Output {
        let state = StateFolder::new(self.0.dir.path());
        let ticket = make_ticket(&state, plan, SystemTime::now()).unwrap();
        let input = self.0.dir.path().join("typed.txt");
        fs::write(&input, format!("{typed}\n")).unwrap();
        self.0
            .command(&["ask", plan])
            .env(TICKET_VARIABLE, ticket.plain())
            .stdin(File::open(input).unwrap())
            .output()
            .unwrap()
    }

    /// The run of a plan after a yes in the window.
    fn yes(&self, plan: &str) -> Value {
        self.window(plan, "yes");
        self.run_of(plan)
    }

    fn run_of(&self, plan: &str) -> Value {
        let question = json(&self.0.run(&["history", plan, "--json"]), 0);
        let run = question["run"].as_str().unwrap();
        json(&self.0.run(&["history", run, "--json"]), 0)
    }

    fn refused(&self, app: &str) -> String {
        let output = self.0.run(&["memory", "close", app]);
        assert_eq!(output.status.code(), Some(2), "{app}");
        String::from_utf8(output.stderr).unwrap()
    }
}

fn app<'a>(list: &'a Value, name: &str) -> &'a Value {
    let apps = list["apps"].as_array().unwrap();
    apps.iter().find(|app| app["name"] == name).unwrap()
}

#[test]
fn processes_are_summed_by_program_and_the_biggest_is_first() {
    let pc = Pc::new(&[]);
    let explorer = pc.0.dir.path().join("Windows").join("explorer.exe");
    fs::create_dir_all(explorer.parent().unwrap()).unwrap();
    fs::write(&explorer, "").unwrap();
    let explorer = format!("5|1|{}|40", explorer.display());
    pc.stand_in(
        "processes.txt",
        &[
            "1|0|System|2",
            r"2|1|C:\Apps\note.exe|100",
            r"3|1|C:\Apps\Web.exe|90",
            r"4|3|c:\apps\web.exe|80",
            &explorer,
            "6|1|vmmemWSL|120",
        ]
        .join("\n"),
    );

    let list = pc.list();

    assert_eq!(
        list["apps"],
        value!([
            {"id": r"C:\Apps\Web.exe", "name": "Web", "processes": 2, "bytes": 170,
             "can_close": true, "why_not": null},
            {"id": "WSL", "name": "WSL", "processes": 1, "bytes": 120,
             "can_close": true, "why_not": null},
            {"id": NOTE, "name": "note", "processes": 1, "bytes": 100,
             "can_close": true, "why_not": null},
        ])
    );
    assert_eq!(list["windows_bytes"], 42);
    assert!(list["total_bytes"].as_u64() > list["available_bytes"].as_u64());
}

#[test]
fn the_text_shows_the_fifteen_biggest() {
    let lines: Vec<String> = (1..=17)
        .map(|n| format!(r"{n}|0|C:\Apps\app{n}.exe|{}", n * 1000))
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let said = text(&Pc::new(&lines).0.run(&["memory"]));

    assert!(
        said.contains("app17\n") && said.contains("app3\n"),
        "{said}"
    );
    assert!(!said.contains("app2\n"), "{said}");
    assert!(said.contains("and 2 more programs"), "{said}");
}

#[test]
fn callers_and_model_servers_cannot_be_closed() {
    let pc = Pc::new(&[
        r"1|0|C:\Apps\editor.exe|1",
        r"2|1|C:\Apps\shell.exe|1",
        r"3|2|C:\Apps\cclean.exe|1",
        r"4|1|C:\Apps\beside.exe|1",
        r"5|0|C:\Apps\WindowsTerminal.exe|1",
        r"6|0|C:\Apps\claude.exe|1",
        r"7|0|C:\AI\basalt-073.exe|1",
        r"8|0|C:\AI\python.exe|1",
    ]);
    pc.stand_in(
        "running-models.txt",
        "C:\\AI\\python.exe\nC:\\AI\\model.gguf\n",
    );

    let list = pc.list();

    for (name, why) in [
        ("editor", "caller"),
        ("shell", "caller"),
        ("cclean", "caller"),
        ("WindowsTerminal", "caller"),
        ("claude", "caller"),
        ("basalt-073", "ai_model"),
        ("python", "ai_model"),
    ] {
        assert_eq!(app(&list, name)["why_not"], why, "{name}");
        assert_eq!(app(&list, name)["can_close"], false, "{name}");
    }
    assert_eq!(app(&list, "beside")["can_close"], true);

    assert!(pc.refused("editor").contains("started this command"));
    assert!(pc.refused("python").contains("runs an AI model"));
    assert_eq!(pc.started(), "");
}

#[test]
fn a_name_has_to_fit_one_program() {
    let pc = Pc::new(&[
        r"1|0|C:\Apps\note.exe|1",
        r"2|0|D:\Other\Note.exe|1",
        "3|0|svchost.exe|1",
    ]);

    let said = pc.refused("NOTE");
    assert!(
        said.contains(NOTE) && said.contains(r"D:\Other\Note.exe"),
        "{said}"
    );
    assert!(pc.refused("not").contains("no running program"));
    assert!(pc.refused("svchost").contains("no running program"));
    let check = pc.0.run(&["check", "memory"]);
    assert_eq!(check.status.code(), Some(2));

    let plan = json(
        &pc.0
            .run(&["plan", "memory", "close", r"c:\apps\NOTE.exe", "--json"]),
        0,
    );
    let items = plan["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["target"], "memory");
    assert_eq!(items[0]["path"], NOTE);
    assert_eq!(items[0]["approval"], "ask");
}

#[test]
fn closes_after_a_yes_and_tells_the_freed_memory() {
    let pc = Pc::new(&[
        r"10|0|C:\Apps\note.exe|2048",
        r"11|10|C:\Apps\note.exe|1024",
        r"12|0|C:\Apps\other.exe|1",
    ]);
    pc.stand_in("answer.txt", "yes\n");

    let doc = asked(&pc.0.run(&["memory", "close", "note", "--json"]), 3);
    let run = pc.run_of(doc["asked"]["plan"].as_str().unwrap());

    assert_eq!(run["state"], "done");
    assert_eq!(run["freed_bytes"], 0);
    assert_eq!(run["items"].as_array().unwrap().len(), 1);
    assert_eq!(run["items"][0]["result"], "done");
    assert_eq!(run["items"][0]["freed_memory_bytes"], 3072);
    assert_eq!(pc.started(), "System32\\taskkill.exe /PID 10 /PID 11\n");

    let id = run["run"].as_str().unwrap();
    let said = text(&pc.0.run(&["history", id]));
    assert!(
        said.contains(r"Closed: C:\Apps\note.exe, 3.0 KB of memory"),
        "{said}"
    );
    assert!(!said.contains("Freed"), "{said}");

    let undo = pc.0.run(&["undo", id]);
    assert_eq!(undo.status.code(), Some(2));
    let said = String::from_utf8(undo.stderr).unwrap();
    assert!(
        said.contains("does not start a closed program again"),
        "{said}"
    );
    assert!(!said.contains("eleted files"), "{said}");
}

#[test]
fn a_program_that_stays_is_a_failure() {
    let pc = Pc::new(&[r"10|0|C:\Apps\note.exe|2048|stays"]);

    let run = pc.yes(&pc.plan("note"));

    assert_eq!(run["state"], "failed");
    assert_eq!(run["items"][0]["result"], "failed");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert!(
        error.contains("It may ask you something, or it went to the tray"),
        "{error}"
    );
    assert!(run["items"][0].get("freed_memory_bytes").is_none(), "{run}");
}

#[test]
fn memory_of_the_part_that_closed_is_told() {
    let pc = Pc::new(&[
        r"10|0|C:\Apps\note.exe|2048|stays",
        r"11|10|C:\Apps\note.exe|1024",
    ]);

    let run = pc.yes(&pc.plan("note"));

    assert_eq!(run["state"], "partial");
    assert_eq!(run["items"][0]["result"], "failed");
    assert_eq!(run["items"][0]["freed_memory_bytes"], 1024);
}

#[test]
fn what_changed_after_the_plan_counts() {
    let pc = Pc::new(&[
        r"10|0|C:\Apps\note.exe|1",
        r"11|0|C:\Apps\python.exe|1",
        r"12|0|C:\Apps\late.exe|1",
    ]);
    let (note, python, late) = (pc.plan("note"), pc.plan("python"), pc.plan("late"));

    pc.stand_in("running-models.txt", "C:\\Apps\\python.exe\n");
    let run = pc.yes(&python);
    assert_eq!(run["items"][0]["result"], "failed");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert!(error.contains("AI model"), "{error}");

    pc.stand_in("processes.txt", r"12|0|C:\Apps\late.exe|1");
    let run = pc.yes(&note);
    assert_eq!(run["items"][0]["result"], "skipped");
    assert_eq!(run["state"], "done");

    pc.stand_in("processes.txt", "nonsense");
    assert_eq!(pc.yes(&late)["items"][0]["result"], "failed");
    assert_eq!(pc.started(), "");
}

#[test]
fn an_edited_plan_closes_nothing_that_cclean_never_closes() {
    let pc = Pc::new(&[]);
    let explorer = pc.0.dir.path().join("Windows").join("explorer.exe");
    fs::create_dir_all(explorer.parent().unwrap()).unwrap();
    fs::write(&explorer, "").unwrap();
    let explorer = explorer.to_str().unwrap();
    let explorer_line = format!("13|0|{explorer}|1");
    pc.stand_in(
        "processes.txt",
        &[
            r"10|0|C:\Apps\note.exe|1",
            r"11|0|C:\Apps\claude.exe|1",
            "12|0|svchost.exe|1",
            &explorer_line,
        ]
        .join("\n"),
    );

    for (path, result) in [
        (r"C:\Apps\claude.exe", "failed"),
        ("claude", "skipped"),
        ("svchost.exe", "failed"),
        (explorer, "failed"),
        (r"C:\Apps\gone.exe", "skipped"),
    ] {
        let plan = pc.plan("note");
        pc.edit_plan(&plan, |plan| plan["items"][0]["path"] = value!(path));
        let run = pc.yes(&plan);
        assert_eq!(run["items"][0]["result"], result, "{path}: {run}");
    }

    let plan = pc.plan("note");
    pc.edit_plan(&plan, |plan| {
        plan["items"][0]["approval"] = value!("free");
        plan["items"][0]["reason"] = value!(null);
    });
    asked(&pc.0.run(&["apply", &plan, "--json"]), 3);
    assert_eq!(pc.started(), "");
}

#[test]
fn wsl_is_shut_down_as_a_whole() {
    let pc = Pc::new(&["10|0|vmmemWSL|4096"]);
    let plan = pc.plan("wsl");

    let said = text(&pc.window(&plan, "yes"));

    for words in [
        "may it close this?",
        "Close: WSL",
        "Docker and all Linux programs stop",
        "Total: 1 program.",
    ] {
        assert!(said.contains(words), "{words}: {said}");
    }
    let run = pc.run_of(&plan);
    assert_eq!(run["items"][0]["path"], "WSL");
    assert_eq!(run["items"][0]["freed_memory_bytes"], 4096);
    assert_eq!(pc.started(), "System32\\wsl.exe --shutdown\n");
}

#[test]
fn the_question_tells_about_unsaved_work() {
    let pc = Pc::new(&[r"10|0|C:\Apps\note.exe|1024"]);
    let plan = pc.plan("note");

    let said = text(&pc.window(&plan, "no"));
    let words: Vec<&str> = said.split_whitespace().collect();
    let said = words.join(" ");

    assert!(
        said.contains("With work that is not saved it can ask you first"),
        "{said}"
    );
    assert!(said.contains("Memory: 1.0 KB"), "{said}");
    assert_eq!(pc.started(), "");
}

#[test]
fn a_broken_process_list_is_an_error() {
    let pc = Pc::new(&["10|0|note.exe"]);
    for args in [
        &["memory", "--json"][..],
        &["memory", "close", "note", "--json"],
    ] {
        let doc = json(&pc.0.run(args), 1);
        assert_eq!(doc["error"]["code"], "failed", "{doc}");
    }
}
