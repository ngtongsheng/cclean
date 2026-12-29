//! Which model the launchers of a deleted model get.

use std::path::PathBuf;
use std::time::SystemTime;

use cclean::{AI_MODELS, Item, ProtectedPaths};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Layout};
use ratatui::text::Line;
use ratatui::widgets::{List, ListState};

use super::look::{self, Look};
use super::review::Chosen;
use super::tick_list::cut_middle;
use crate::cli::report;
use crate::cli::selection::check_models;
use crate::cli::wrap::one_line;

const SIGN: &str = "> ";

/// What follows the ticks.
pub enum Next {
    Ask(KeptModel),
    /// `left_out` says which ticked models stay after all, or is empty.
    Review {
        chosen: Chosen,
        left_out: String,
    },
}

/// What a key in the choice leads to.
pub enum Reply {
    Stay,
    Back,
    Picked(Chosen),
}

/// The choice between the models that stay.
pub struct KeptModel {
    items: Vec<Item>,
    made: SystemTime,
    stay: Vec<PathBuf>,
    list: ListState,
}

/// Asks only when a ticked model has launchers and more than one model stays. `models` are all
/// models that were found.
pub fn next(mut chosen: Chosen, models: &[Item], protected: &ProtectedPaths) -> Next {
    if !chosen.items.iter().any(is_named) {
        return Next::Review {
            chosen,
            left_out: String::new(),
        };
    }
    let stay = staying(&chosen.items, models, protected);
    match stay.as_slice() {
        [] => {
            let left_out = chosen
                .items
                .iter()
                .filter(|item| is_named(item))
                .map(why_it_stays)
                .collect();
            chosen.items.retain(|item| !is_named(item));
            Next::Review { chosen, left_out }
        }
        [only] => {
            chosen.repoint_to = Some(only.clone());
            Next::Review {
                chosen,
                left_out: String::new(),
            }
        }
        _ => Next::Ask(KeptModel {
            items: chosen.items,
            made: chosen.made,
            stay,
            list: ListState::default().with_selected(Some(0)),
        }),
    }
}

/// Whether a launcher names this model.
fn is_named(item: &Item) -> bool {
    item.model
        .as_ref()
        .is_some_and(|model| !model.launchers.is_empty())
}

/// The models that are neither ticked nor in a folder that is.
fn staying(ticked: &[Item], models: &[Item], protected: &ProtectedPaths) -> Vec<PathBuf> {
    let (deleted, others): (Vec<&Item>, Vec<&Item>) =
        ticked.iter().partition(|item| item.target == AI_MODELS);
    let deleted: Vec<PathBuf> = deleted.iter().map(|item| item.path.clone()).collect();
    let removed = ProtectedPaths::new(others.iter().map(|item| item.path.clone()).collect());
    models
        .iter()
        .filter(|model| !removed.protects(&model.path))
        .filter_map(|model| {
            let checked = check_models(models, protected, &deleted, Some(&model.path));
            checked.ok().and_then(|(_, spelled)| spelled)
        })
        .collect()
}

fn why_it_stays(item: &Item) -> String {
    let path = one_line(&item.path.to_string_lossy());
    let launchers = item.model.iter().flat_map(|model| &model.launchers);
    launchers
        .map(|launcher| {
            let launcher = one_line(&launcher.to_string_lossy());
            format!(
                "Not deleted: {path}\nNo model stays, so the launcher {launcher} would point to \
                 nothing.\n"
            )
        })
        .collect()
}

impl KeptModel {
    pub fn key(&mut self, code: KeyCode) -> Reply {
        let last = self.stay.len().saturating_sub(1);
        let marked = self.list.selected().unwrap_or(0);
        let to = match code {
            KeyCode::Esc | KeyCode::Left => return Reply::Back,
            KeyCode::Enter => return self.pick(marked),
            KeyCode::Up => marked.saturating_sub(1),
            KeyCode::Down => last.min(marked + 1),
            KeyCode::PageUp | KeyCode::Home => 0,
            KeyCode::PageDown | KeyCode::End => last,
            _ => marked,
        };
        self.list.select(Some(to));
        Reply::Stay
    }

    fn pick(&self, marked: usize) -> Reply {
        let Some(model) = self.stay.get(marked) else {
            return Reply::Stay;
        };
        Reply::Picked(Chosen {
            items: self.items.clone(),
            made: self.made,
            repoint_to: Some(model.clone()),
            undo_of: None,
            not_put_back: Vec::new(),
        })
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        let amount = report::amount(&self.items);
        let keys = "Up/Down move   Enter pick   Esc back";
        let body = look::frame(frame, look, "Kept model", &amount, keys);
        let [head, rows] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(body);
        frame.render_widget(Line::raw("Launchers that named it get:"), head);
        let room = usize::from(rows.width).saturating_sub(SIGN.len());
        let names = self
            .stay
            .iter()
            .map(|path| cut_middle(&one_line(&path.to_string_lossy()), room));
        let list = List::new(names)
            .highlight_symbol(SIGN)
            .highlight_style(look.marked());
        frame.render_stateful_widget(list, rows, &mut self.list);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use crate::tui::app::App;
    use crate::tui::jobs::Updates;
    use crate::tui::look::Look;
    use crate::tui::menu;
    use crate::tui::test_home::{TestHome, flowed, screen};

    const SPACE: KeyCode = KeyCode::Char(' ');

    /// A home with models, biggest first as they are listed, and one launcher.
    struct Home {
        dir: TestHome,
        models: Vec<PathBuf>,
        launcher: PathBuf,
        text: String,
    }

    fn home(names: &[&str], named: Option<&str>) -> Home {
        let dir = TestHome::new();
        let models = names
            .iter()
            .enumerate()
            .map(|(at, name)| dir.profile(&format!("ai/{name}"), 1000 - at))
            .collect();
        let launcher = dir.profile("ai/start.bat", 0);
        let text = named.map_or_else(
            || "echo hello\r\n".to_owned(),
            |name| format!("llama-server -m {name}\r\n"),
        );
        fs::write(&launcher, &text).unwrap();
        Home {
            dir,
            models,
            launcher,
            text,
        }
    }

    fn work(app: &mut App) {
        let (updates, sent) = Updates::channel();
        for work in app.take_work() {
            let last = work(&updates);
            for answer in sent.try_iter() {
                app.receive(answer.unwrap());
            }
            app.receive(last);
        }
    }

    /// The screen as one text. No screen may name a flag of the command line.
    fn draw(app: &mut App) -> String {
        let text = screen(200, 60, |frame| app.draw(frame)).join("\n");
        assert!(!text.contains("--repoint-to"), "{text}");
        assert!(!text.contains("--item"), "{text}");
        text
    }

    fn press(app: &mut App, codes: &[KeyCode]) {
        for code in codes {
            app.key(KeyEvent::new(*code, KeyModifiers::NONE));
            draw(app);
        }
    }

    /// Ticks the first `count` models and asks for the review.
    fn tick(home: &Home, count: usize) -> App {
        let session = Arc::new(home.dir.session());
        let mut app = App::new(menu::ROWS, Look::new(false), session);
        press(&mut app, &[KeyCode::Enter]);
        work(&mut app);
        press(&mut app, &[KeyCode::Right]);
        for _ in 0..count {
            press(&mut app, &[SPACE, KeyCode::Down]);
        }
        press(&mut app, &[KeyCode::Enter]);
        work(&mut app);
        app
    }

    /// Says yes to the review on the screen and does the change.
    fn yes(app: &mut App) {
        draw(app);
        assert!(app.starts_to_listen());
        press(app, &[KeyCode::Char('y')]);
        let change = app.take_change().unwrap();
        let (updates, _sent) = Updates::channel();
        app.receive(change(&updates));
        draw(app);
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    fn backup(home: &Home) -> PathBuf {
        home.launcher.with_extension("bat.bak")
    }

    fn assert_untouched(home: &Home) {
        assert!(home.models.iter().all(|model| model.exists()));
        assert_eq!(read(&home.launcher), home.text);
        assert!(!backup(home).exists());
    }

    #[test]
    fn two_kept_models_give_the_choice_and_the_launcher_names_it() {
        let home = home(&["a.gguf", "b.gguf", "c.gguf"], Some("a.gguf"));
        let mut app = tick(&home, 1);
        let text = draw(&mut app);
        assert!(text.contains("Launchers that named it get:"), "{text}");
        assert!(text.contains("b.gguf") && text.contains("c.gguf"), "{text}");

        press(&mut app, &[KeyCode::Down, KeyCode::Enter]);
        work(&mut app);
        let text = flowed(&draw(&mut app));
        assert!(text.contains("Repoint: "), "{text}");
        assert!(text.contains("start.bat"), "{text}");
        assert!(text.contains("c.gguf"), "{text}");
        yes(&mut app);

        assert!(!home.models[0].exists());
        let new = read(&home.launcher);
        assert!(new.contains("c.gguf") && !new.contains("a.gguf"), "{new}");
        assert_eq!(read(&backup(&home)), home.text);
    }

    #[test]
    fn esc_in_the_choice_changes_nothing_and_keeps_the_ticks() {
        let home = home(&["a.gguf", "b.gguf", "c.gguf"], Some("a.gguf"));
        let mut app = tick(&home, 1);

        press(&mut app, &[KeyCode::Esc]);

        let text = draw(&mut app);
        assert!(text.contains("[x]"), "{text}");
        assert!(app.take_change().is_none());
        assert_untouched(&home);
    }

    #[test]
    fn one_kept_model_is_taken_without_a_question() {
        let home = home(&["a.gguf", "b.gguf"], Some("a.gguf"));
        let mut app = tick(&home, 1);
        assert!(draw(&mut app).starts_with("Review"));

        yes(&mut app);

        assert!(read(&home.launcher).contains("b.gguf"));
        assert_eq!(read(&backup(&home)), home.text);
    }

    #[test]
    fn a_model_without_a_launcher_gives_no_question() {
        let home = home(&["a.gguf", "b.gguf", "c.gguf"], None);
        let mut app = tick(&home, 1);
        assert!(draw(&mut app).starts_with("Review"));

        yes(&mut app);

        assert!(!home.models[0].exists());
        assert_eq!(read(&home.launcher), home.text);
        assert!(!backup(&home).exists());
    }

    #[test]
    fn with_no_model_left_the_named_one_is_not_deleted() {
        let home = home(&["a.gguf"], Some("a.gguf"));
        let mut app = tick(&home, 1);
        let text = flowed(&draw(&mut app));
        assert!(text.contains("would point to nothing"), "{text}");
        assert!(text.contains("Not deleted: "), "{text}");

        assert!(!app.starts_to_listen());
        press(&mut app, &[KeyCode::Char('y')]);

        assert!(app.take_change().is_none());
        assert_untouched(&home);
    }

    #[test]
    fn with_no_model_left_the_others_are_still_deleted() {
        let home = home(&["a.gguf", "b.gguf"], Some("a.gguf"));
        let mut app = tick(&home, 2);
        let text = flowed(&draw(&mut app));
        assert!(text.contains("would point to nothing"), "{text}");

        yes(&mut app);

        assert!(home.models[0].exists());
        assert!(!home.models[1].exists());
        assert_eq!(read(&home.launcher), home.text);
    }
}
