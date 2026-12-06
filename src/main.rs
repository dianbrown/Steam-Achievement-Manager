#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod backdrop;
mod backend;
mod covers;
mod data;
mod fetch;
mod input;
mod library;
mod look;
mod prefs;
mod screen;
mod theme;
mod view;

use backdrop::{Backdrop, Field, Panes, Restyle};
use backend::{Change, Entry, Value};
use covers::{Cover, Covers, Hero};
use data::Data;
use gpui::{prelude::*, *};
use input::{Submitted, TextInput};
use library::Game;
use look::Look;
use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
    path::PathBuf,
    thread::{self, JoinHandle},
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Achievements,
    Statistics,
}

struct Editor {
    game: Game,
    account: Option<u64>,
    entries: Vec<Entry>,
    drafts: BTreeMap<usize, Value>,
    tab: Tab,
}

impl Editor {
    fn reconcile(&mut self, snapshot: backend::Snapshot) {
        let mut drafts = BTreeMap::new();
        if self.account == Some(snapshot.account) {
            for (index, entry) in snapshot.entries.iter().enumerate() {
                if let Some(value) = self.drafts.iter().find_map(|(&old, value)| {
                    let prior = &self.entries[old];
                    (entry.key == prior.key && entry.value == prior.value && !entry.protected)
                        .then_some(value)
                }) {
                    drafts.insert(index, value.clone());
                }
            }
        }
        self.account = Some(snapshot.account);
        self.entries = snapshot.entries;
        self.drafts = drafts;
    }

    fn stage(&mut self, index: usize, value: Value) {
        let entry = &self.entries[index];
        if entry.protected {
            return;
        }
        if entry.value == value {
            self.drafts.remove(&index);
        } else {
            self.drafts.insert(index, value);
        }
    }
    fn stage_achievements(&mut self, shown: &[usize], target: Option<bool>) {
        for &index in shown {
            if let Value::Achievement(current) = self.value(index) {
                self.stage(index, Value::Achievement(target.unwrap_or(!current)));
            }
        }
    }

    fn value(&self, index: usize) -> &Value {
        self.drafts
            .get(&index)
            .unwrap_or(&self.entries[index].value)
    }
}

#[derive(Clone, Copy)]
enum Dialog {
    Stat(usize),
    Leave,
    Close(Option<usize>),
}

enum Artwork {
    Loading,
    Shown(Hero),
    Absent,
}

impl Artwork {
    fn release(&mut self, window: Option<&mut Window>, cx: &mut App) {
        if let Self::Shown(hero) = std::mem::replace(self, Self::Absent) {
            let mut window = window;
            for image in hero.images() {
                cx.drop_image(image, window.as_deref_mut());
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Activity {
    Discover,
    Load,
    Save,
}

impl Activity {
    fn label(self) -> &'static str {
        match self {
            Self::Discover => "Reading Steam library…",
            Self::Load => "Reading player statistics…",
            Self::Save => "Saving changes…",
        }
    }
}

struct Settings {
    back: Option<FocusHandle>,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

struct Discovery {
    games: Result<Vec<Game>, String>,
    root: Option<PathBuf>,
    covers: Vec<(u32, Cover)>,
}

impl Discovery {
    fn run(data: &Data, first_screen: usize) -> Self {
        let (games, root) = data.games();
        let covers = match (&games, &root) {
            (Ok(games), Some(root)) => {
                let apps: Vec<u32> = games.iter().take(first_screen).map(|g| g.id).collect();
                covers::preload(root, &apps)
            }
            _ => vec![],
        };
        Self {
            games,
            root,
            covers,
        }
    }
}

struct Manager {
    data: Data,
    games: Vec<Game>,
    editor: Option<Editor>,
    search: Entity<TextInput>,
    stat: Entity<TextInput>,
    dialog: Option<Dialog>,
    settings: Option<Settings>,
    settings_focus: FocusHandle,
    validation: Option<String>,
    busy: Option<Activity>,
    message: String,
    load_failed: bool,
    visible: Vec<usize>,
    search_term: String,
    panes: Panes,
    covers: Covers,
    artwork: Artwork,
    list_focus: FocusHandle,
    dialog_focus: FocusHandle,
    cursor: usize,
    columns: usize,
    shown_rows: Range<usize>,
    grid_scroll: UniformListScrollHandle,
    list_scroll: UniformListScrollHandle,
}

impl EventEmitter<Restyle> for Manager {}

impl Manager {
    fn new(
        data: Data,
        startup: JoinHandle<Discovery>,
        panes: Panes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            let mut field = TextInput::new("Search", "Search by name or App ID", cx);
            field.leading = Some("\u{e721}");
            field.surface = theme::Surface::Bar;
            field
        });
        let stat = cx.new(|cx| TextInput::new("Statistic value", "Value", cx));
        window.focus(&search.focus_handle(cx), cx);
        cx.observe(&search, |this, field, cx| {
            let term = field.read(cx).text().trim().to_lowercase();
            if term != this.search_term {
                this.search_term = term;
                this.filter(cx);
            }
        })
        .detach();
        cx.subscribe_in(&search, window, |this, _, _: &Submitted, window, cx| {
            this.open_search(cx);
            if this.editor.is_some() {
                window.focus(&this.list_focus, cx);
            }
        })
        .detach();
        cx.subscribe_in(&stat, window, |this, _, _: &Submitted, window, cx| {
            this.apply_stat(window, cx)
        })
        .detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| {
                if this.busy == Some(Activity::Save) {
                    return false;
                }
                if matches!(this.dialog, Some(Dialog::Close(_))) {
                    return false;
                }
                if this.dirty() || matches!(this.dialog, Some(Dialog::Stat(_))) {
                    let editing = match this.dialog {
                        Some(Dialog::Stat(i)) => Some(i),
                        _ => None,
                    };
                    this.dialog = Some(Dialog::Close(editing));
                    this.settings = None;
                    window.focus(&this.dialog_focus, cx);
                    cx.notify();
                    false
                } else {
                    true
                }
            })
            .unwrap_or(true)
        });
        let mut manager = Self {
            data,
            games: vec![],
            editor: None,
            search,
            stat,
            dialog: None,
            settings: None,
            settings_focus: cx.focus_handle(),
            validation: None,
            busy: None,
            message: String::new(),
            load_failed: false,
            visible: vec![],
            search_term: String::new(),
            panes,
            covers: Covers::default(),
            artwork: Artwork::Absent,
            list_focus: cx.focus_handle().tab_stop(true),
            dialog_focus: cx.focus_handle(),
            cursor: 0,
            columns: 1,
            shown_rows: 0..0,
            grid_scroll: UniformListScrollHandle::new(),
            list_scroll: UniformListScrollHandle::new(),
        };
        manager.discover(move || startup.join().expect("startup discovery"), cx);
        manager
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() || self.settings.is_some() {
            return;
        }
        let scroll = ScrollHandle::new();
        scroll.scroll_to_item(theme::look().index());
        self.settings = Some(Settings {
            back: window.focused(cx),
            error: None,
            scroll,
        });
        window.focus(&self.settings_focus, cx);
        cx.notify();
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = self.settings.take() else {
            return;
        };
        window.focus(settings.back.as_ref().unwrap_or(&self.list_focus), cx);
        cx.notify();
    }

    fn choose_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if look != theme::look() {
            theme::adopt(look);
            cx.emit(Restyle(look));
            self.search.update(cx, |_, cx| cx.notify());
            self.stat.update(cx, |_, cx| cx.notify());
            let saved = cx
                .background_spawn(async move { prefs::remember(prefs::folder().as_deref(), look) });
            cx.spawn(async move |this, cx| {
                let result = saved.await;
                this.update(cx, |this, cx| {
                    if let Some(settings) = &mut this.settings
                        && theme::look() == look
                    {
                        settings.error = result.err().map(SharedString::from);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    fn dirty(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| !e.drafts.is_empty())
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search_term.clear();
        let placeholder = if self.editor.is_some() {
            "Filter by name or API key"
        } else {
            "Search by name or App ID"
        };
        self.search
            .update(cx, |f, _| f.placeholder = placeholder.into());
        self.search.update(cx, |f, cx| f.set_text("", cx));
        self.filter(cx);
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let q = &self.search_term;
        self.visible = match self.editor.as_ref() {
            None => self
                .games
                .iter()
                .enumerate()
                .filter(|(_, g)| {
                    q.is_empty()
                        || g.name.to_lowercase().contains(q)
                        || g.id.to_string().contains(q)
                })
                .map(|(i, _)| i)
                .collect(),
            Some(e) => e
                .entries
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    matches!(r.value, Value::Achievement(_)) == (e.tab == Tab::Achievements)
                        && (q.is_empty()
                            || [&r.name, &r.key, &r.description]
                                .iter()
                                .any(|s| s.to_lowercase().contains(q)))
                })
                .map(|(i, _)| i)
                .collect(),
        };
        self.cursor = 0;
        self.grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn select(&mut self, cursor: usize, cx: &mut Context<Self>) {
        let Some(last) = self.visible.len().checked_sub(1) else {
            return;
        };
        self.cursor = cursor.min(last);
        if self.editor.is_some() {
            self.list_scroll
                .scroll_to_item(self.cursor, ScrollStrategy::Nearest);
        } else {
            self.grid_scroll
                .scroll_to_item(self.cursor / self.columns.max(1), ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn pump_covers(&mut self, cx: &mut Context<Self>) {
        let wanted: HashSet<u32> = if self.editor.is_none() {
            let columns = self.columns.max(1);
            let end = (self.shown_rows.end * columns).min(self.visible.len());
            let start = (self.shown_rows.start * columns).min(end);
            self.visible[start..end]
                .iter()
                .map(|&index| self.games[index].id)
                .collect()
        } else {
            HashSet::new()
        };
        for (id, source) in self.covers.start(|id| wanted.contains(&id)) {
            let root = self.covers.root();
            let offline = self.data.is_fixture() && source == covers::Source::Remote;
            let task = cx.background_spawn(async move {
                if offline {
                    covers::Outcome::Offline
                } else {
                    covers::load(root.as_deref(), id, source)
                }
            });
            cx.spawn(async move |this, cx| {
                let outcome = task.await;
                this.update(cx, |this, cx| {
                    for image in this.covers.finish(id, source, outcome) {
                        cx.drop_image(image, None);
                    }
                    this.pump_covers(cx);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let data = self.data.clone();
        self.discover(move || Discovery::run(&data, 0), cx);
    }

    fn discover(
        &mut self,
        run: impl FnOnce() -> Discovery + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(Activity::Discover);
        self.message.clear();
        let task = cx.background_spawn(async move { run() });
        cx.spawn(async move |this, cx| {
            let Discovery {
                games: result,
                root,
                covers,
            } = task.await;
            this.update(cx, |this, cx| {
                this.busy = None;
                for image in this.covers.reset(root, covers) {
                    cx.drop_image(image, None);
                }
                match result {
                    Ok(games) => this.games = games,
                    Err(msg) => this.message = msg,
                }
                this.filter(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn open_search(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_some() || self.busy.is_some() {
            return;
        }
        if let Ok(id) = self.search.read(cx).text().trim().parse::<u32>()
            && id > 0
        {
            let game = self
                .games
                .iter()
                .find(|g| g.id == id)
                .cloned()
                .unwrap_or(Game {
                    id,
                    name: format!("App {id}"),
                });
            self.open(game, cx);
        } else if self.visible.len() == 1 {
            self.open(self.games[self.visible[0]].clone(), cx);
        }
    }

    fn open(&mut self, game: Game, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let id = game.id;
        if self
            .editor
            .as_ref()
            .is_none_or(|editor| editor.game.id != id)
        {
            self.load_artwork(id, cx);
        }
        self.editor = Some(Editor {
            game,
            account: None,
            entries: vec![],
            drafts: BTreeMap::new(),
            tab: Tab::Achievements,
        });
        self.clear_search(cx);
        self.message.clear();
        self.load_failed = false;
        self.busy = Some(Activity::Load);
        let data = self.data.clone();
        let task = cx.background_spawn(async move { data.load(id) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.busy = None;
                match result {
                    Ok(rows) => {
                        if let Some(e) = &mut this.editor {
                            e.account = Some(rows.account);
                            e.entries = rows.entries;
                        }
                    }
                    Err(msg) => {
                        this.load_failed = true;
                        this.message = msg;
                    }
                }
                this.filter(cx);
            })
            .ok();
        })
        .detach();
    }

    fn load_artwork(&mut self, id: u32, cx: &mut Context<Self>) {
        self.artwork.release(None, cx);
        self.artwork = Artwork::Loading;
        let root = self.covers.root();
        let hero =
            cx.background_spawn(async move { root.and_then(|root| covers::hero(&root, id)) });
        cx.spawn(async move |this, cx| {
            let hero = hero.await;
            this.update(cx, |this, cx| {
                if this
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.game.id == id)
                    && matches!(this.artwork, Artwork::Loading)
                {
                    this.artwork = hero.map_or(Artwork::Absent, Artwork::Shown);
                    cx.notify();
                } else if let Some(hero) = hero {
                    for image in hero.images() {
                        cx.drop_image(image, None);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opened = self.editor.take().map(|editor| editor.game.id);
        self.artwork.release(Some(window), cx);
        self.dialog = None;
        self.message.clear();
        self.load_failed = false;
        self.clear_search(cx);
        if let Some(position) = opened.and_then(|id| {
            self.visible
                .iter()
                .position(|&index| self.games[index].id == id)
        }) {
            self.select(position, cx);
        }
        window.focus(&self.list_focus, cx);
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if self.dirty() {
            self.dialog = Some(Dialog::Leave);
            window.focus(&self.dialog_focus, cx);
            cx.notify();
        } else {
            self.library(window, cx);
        }
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = match self.dialog {
            Some(Dialog::Close(Some(index))) => Some(Dialog::Stat(index)),
            _ => None,
        };
        if matches!(self.dialog, Some(Dialog::Stat(_))) {
            window.focus(&self.stat.focus_handle(cx), cx);
        } else {
            window.focus(&self.list_focus, cx);
        }
        cx.notify();
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() || self.dialog.is_some() {
            return;
        }
        let Some(e) = &mut self.editor else {
            self.open(self.games[index].clone(), cx);
            window.focus(&self.list_focus, cx);
            return;
        };
        if e.entries[index].protected {
            return;
        }
        match e.value(index) {
            Value::Achievement(on) => e.stage(index, Value::Achievement(!on)),
            value => {
                self.dialog = Some(Dialog::Stat(index));
                self.validation = None;
                let old = value.display();
                self.stat.update(cx, |field, cx| {
                    field.set_text(old, cx);
                    window.focus(&field.focus_handle(cx), cx);
                });
            }
        }
        self.message.clear();
        cx.notify();
    }

    fn apply_stat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(e), Some(Dialog::Stat(i))) = (&mut self.editor, self.dialog) else {
            return;
        };
        match e.entries[i].value.parse_stat(self.stat.read(cx).text()) {
            Ok(value) => {
                e.stage(i, value);
                self.dialog = None;
                self.validation = None;
                window.focus(&self.list_focus, cx);
            }
            Err(msg) => self.validation = Some(msg.into()),
        }
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if !self.dirty() || self.busy.is_some() || self.dialog.is_some() {
            return;
        }
        let e = self.editor.as_ref().unwrap();
        let changes = e
            .drafts
            .iter()
            .map(|(&i, v)| Change {
                key: e.entries[i].key.clone(),
                original: e.entries[i].value.clone(),
                value: v.clone(),
            })
            .collect();
        let Some(account) = e.account else { return };
        let id = e.game.id;
        self.busy = Some(Activity::Save);
        self.message.clear();
        let data = self.data.clone();
        let task = cx.background_spawn(async move {
            data.save(id, account, changes)
                .map_err(|message| (message, data.load(id)))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.busy = None;
                if let Err((msg, reload)) = result {
                    this.message = msg;
                    match reload {
                        Ok(rows) => {
                            if let Some(editor) = &mut this.editor {
                                editor.reconcile(rows);
                            }
                            this.message
                                .push_str(" Player data refreshed. Review pending edits.");
                        }
                        Err(error) => this.message.push_str(&format!(" Refresh failed. {error}")),
                    }
                    this.filter(cx);
                } else if let Some(e) = &mut this.editor {
                    for (i, v) in std::mem::take(&mut e.drafts) {
                        e.entries[i].value = v;
                    }
                    this.message = "Changes saved to Steam.".into();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

fn main() {
    if let Some(app) = sam_steam::game_from_args(std::env::args_os()) {
        backend::worker(app);
        return;
    }
    let window_size = size(px(1040.), px(730.));
    let first_screen = view::tiles_on_screen(window_size);
    let data = Data::chosen();
    let title = if data.is_fixture() {
        "Steam Achievement Manager (preview fixture)"
    } else {
        "Steam Achievement Manager"
    };
    let startup = {
        let data = data.clone();
        thread::spawn(move || Discovery::run(&data, first_screen))
    };
    let look = Look::requested(std::env::args_os())
        .or_else(|| prefs::appearance(prefs::folder().as_deref()))
        .unwrap_or(Look::Apricot);
    theme::adopt(look);
    let field = thread::spawn(move || Field::new(look));
    gpui_platform::application().run(move |cx| {
        input::bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, window_size, cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(640.), px(460.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(title.into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                let panes = Panes::default();
                let manager = cx.new(|cx| Manager::new(data, startup, panes.clone(), window, cx));
                let field = field.join().expect("backdrop field");
                cx.new(|cx| Backdrop::new(field, panes, manager, window, cx))
            },
        )
        .expect("Open SAM window");
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::{BTreeMap, Editor, Entry, Game, Tab, Value, backend};
    use backend::Snapshot;

    fn row(key: &str, count: i32) -> Entry {
        Entry {
            key: key.into(),
            name: key.into(),
            description: String::new(),
            protected: false,
            value: Value::Integer(count),
        }
    }

    #[test]
    fn refresh_after_partial_save_keeps_only_valid_drafts_for_this_account() {
        let mut editor = Editor {
            game: Game {
                id: 10,
                name: "Fixture".into(),
            },
            account: Some(1),
            entries: vec![row("unsaved", 1), row("saved", 1), row("conflict", 1)],
            drafts: BTreeMap::new(),
            tab: Tab::Statistics,
        };
        for index in 0..3 {
            editor.stage(index, Value::Integer(2));
        }
        editor.reconcile(Snapshot {
            account: 1,
            entries: vec![row("saved", 2), row("conflict", 3), row("unsaved", 1)],
        });
        assert_eq!(editor.drafts, BTreeMap::from([(2, Value::Integer(2))]));
        editor.reconcile(Snapshot {
            account: 2,
            entries: vec![row("unsaved", 1)],
        });
        assert!(editor.drafts.is_empty());
    }

    #[test]
    fn bulk_actions_stage_only_visible_editable_achievements() {
        let row = |key: &str, value, protected| Entry {
            key: key.into(),
            name: key.into(),
            description: String::new(),
            protected,
            value,
        };
        let mut e = Editor {
            game: Game {
                id: 1,
                name: "Game".into(),
            },
            account: Some(1),
            entries: vec![
                row("visible", Value::Achievement(false), false),
                row("protected", Value::Achievement(false), true),
                row("hidden", Value::Achievement(false), false),
                row("score", Value::Integer(2), false),
            ],
            drafts: BTreeMap::new(),
            tab: Tab::Achievements,
        };
        e.stage_achievements(&[0, 1, 3], Some(true));
        assert_eq!(e.drafts, BTreeMap::from([(0, Value::Achievement(true))]));
        assert_eq!(e.entries[0].value, Value::Achievement(false));
        e.stage_achievements(&[0, 1], None);
        assert!(e.drafts.is_empty());
    }
}
