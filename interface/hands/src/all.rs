//! All of JARVIS's hands in one place: every tool with what it needs, in the
//! registry, and what the guard is told of the things they have looked at.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_core::request::around::World;
use jarvis_guard::Guard;
use jarvis_guard::projects::Scripts;
use jarvis_guard::risk::{PageElement, Seen, WindowElement};
use jarvis_memory::diary::Diary;
use jarvis_memory::index::Index;
use jarvis_memory::keeper::Keeper;
use jarvis_memory::likings::Likings;
use jarvis_memory::notes::Notes;
use jarvis_models::selection::Selection;
use jarvis_models::usage::Usage;
use jarvis_models::wire::Wire;
use jarvis_tools::about::catalogue;
use jarvis_tools::registry::Watch;
use jarvis_tools::{Registry, Tool};

use crate::browser::Browser;
use crate::browser::choice::Choice;
use crate::browser::everyday::Everyday;
use crate::browser::search::{self, SearchTool, SettingsTool};
use crate::browser::tools::{BrowserTool, What};
use crate::command::RunCommand;
use crate::data::Data;
use crate::dev::Dev;
use crate::diagnose::DiagnoseApp;
use crate::documents::{Documents, FindIn, TakeIn};
use crate::eyes::online::Online;
use crate::eyes::{Camera, Eyes, FaceTool, LookTool, PhotoTool, Say};
use crate::files::FilesTool;
use crate::git::{self, Git, GitOverview, GitPush};
use crate::github::{GithubRepo, GithubSearch};
use crate::glance::Glance;
use crate::history::History;
use crate::looks::{ActiveWindow, IsAppOpen, OpenApps, Pc, SystemInfo, SystemOverview, WindowsOverview};
use crate::notes::{Errors, MemoryBrain};
use crate::obscura::Obscura;
use crate::obscura::process::{Limits, Process, Program};
use crate::obscura::tools::{GROUPS, ObscuraTool};
use crate::own::{
    Abilities, Cancel, DeepSearch, ListAbilities, ModelSettings, Parts, Permission, State, StateTool, SwitchOff,
    SwitchOn,
};
use crate::ports::DevStatus;
use crate::remember::{ForgetMemory, SaveRelation, SearchMemory};
use crate::servers::{self, Servers};
use crate::steer::Desktop;
use crate::steer::app::ControlApp;
use crate::steer::elements::{UiAction, UiElements, WindowRefs};
use crate::steer::file::ControlFile;
use crate::steer::input::{ControlKeyboard, ControlMouse};
use crate::steer::open::OpenApp;
use crate::steer::picture::{Clipboard, Screenshot};
use crate::steer::process::ControlProcess;
use crate::steer::system::ControlSystem;
use crate::steer::window::ControlWindow;
use crate::texts::{ExplainCode, ReadFile, WriteFile};
use crate::weather::Weather;
use crate::web::{NewsSearch, Trending, Web, WebSearch};

/// What the tools need from the rest of JARVIS.
pub struct Around {
    pub guard: Arc<Guard>,
    /// JARVIS's data folder.
    pub data: PathBuf,
    /// The settings as the owner set them. The owner's choice of models is put in here.
    pub settings: Settings,
    /// Whether this PC runs Windows.
    pub windows: bool,
    pub wire: Arc<dyn Wire>,
    pub usage: Arc<Usage>,
    pub index: Arc<dyn Index>,
    pub keeper: Arc<Keeper>,
    pub diary: Arc<Diary>,
    pub notes: Arc<Notes>,
    pub likings: Arc<Likings>,
    pub world: Arc<dyn World>,
    /// The errors JARVIS wrote down. `None` until that part is there.
    pub errors: Option<Arc<dyn Errors>>,
    pub pc: Arc<dyn Pc>,
    pub desktop: Arc<dyn Desktop>,
    pub camera: Arc<dyn Camera>,
    /// Said aloud while a tool goes on.
    pub say: Say,
    /// Which of JARVIS's parts are there.
    pub parts: Arc<dyn Parts>,
    /// Stops what runs now, and says whether anything did.
    pub cancel: Arc<dyn Fn() -> bool + Send + Sync>,
    pub watch: Option<Arc<dyn Watch>>,
    /// Tools that other parts of JARVIS bring: the agents, the goals and what JARVIS knows of itself.
    pub more: Vec<(&'static str, Arc<dyn Tool>)>,
}

/// What stays after the registry is made: for the owner's own commands, and for the end.
pub struct Hands {
    pub registry: Registry,
    pub browser: Arc<Browser>,
    pub servers: Arc<Servers>,
    pub obscura: Arc<Process>,
    pub selection: Arc<Selection>,
    pub eyes: Arc<Eyes>,
    pub choice: Arc<Choice>,
    pub glance: Arc<Glance>,
}

/// What only the hands know, for the guard.
struct Known {
    browser: Arc<Browser>,
    windows: Arc<WindowRefs>,
    servers: Arc<Servers>,
}

impl Seen for Known {
    fn page_element(&self, reference: &str) -> Option<PageElement> {
        self.browser.refs.for_the_guard(reference)
    }
    fn window_element(&self, reference: &str) -> Option<WindowElement> {
        self.windows.for_the_guard(reference)
    }
    fn served(&self, port: u16) -> bool {
        self.servers.is_served(port)
    }
    fn is_own_server(&self, program: u64) -> bool {
        self.servers.is_own(program)
    }
    fn push_target(&self, repo: &str) -> String {
        git::push_target(repo)
    }
    fn scripts(&self, project: &str) -> Scripts {
        servers::scripts(project)
    }
    fn script_ran(&self, project: &str, script: &str) -> bool {
        self.servers.has_run(project, script)
    }
}

/// They come from other parts (`Around::more`). Whatever is not there is not offered to a model.
pub const FROM_OTHERS: [&str; 11] = [
    "delegate_task",
    "agent_status",
    "cancel_agent_task",
    "goal_create",
    "goal_status",
    "goal_control",
    "self_check",
    "speak_first",
    "improvements",
    "self_repair",
    "propose_code_repair",
];

/// How long Obscura has to read a search. The page is on the owner's screen already.
const TO_READ: Duration = Duration::from_secs(10);

const BROWSER: [(&str, What); 15] = [
    ("browser_state", What::State),
    ("browser_read_page", What::ReadPage),
    ("browser_page_structure", What::Structure),
    ("get_browser_tabs", What::Tabs),
    ("is_tab_open", What::IsOpen),
    ("browser_navigate", What::Navigate),
    ("browser_tab", What::Tab),
    ("browser_click", What::Click),
    ("browser_type", What::Type),
    ("browser_select", What::Select),
    ("browser_scroll", What::Scroll),
    ("browser_screenshot", What::Screenshot),
    ("browser_download", What::Download),
    ("browser_upload", What::Upload),
    ("control_browser", What::Control),
];

type Named = (&'static str, Arc<dyn Tool>);

impl Hands {
    /// # Errors
    /// The list of tools and the tools here do not fit together: a mistake in the program.
    #[allow(clippy::too_many_lines, reason = "one line for each tool")]
    pub fn new(around: Around) -> Result<Self, String> {
        let Around { guard, data, wire, .. } = around;
        let selection = Arc::new(Selection::new(around.settings, &data));
        let settings = selection.chosen();
        let home = PathBuf::from(&guard.folders.home);
        let (pc, desktop) = (around.pc, around.desktop);

        let choice = Arc::new(Choice::new(&data));
        let browser = Arc::new(Browser::new(&settings, &data, &home, choice.clone()));
        let everyday = Arc::new(Everyday::new(&settings));
        let process = Process::new(Program::of(&settings), Limits::default());
        let obscura = Arc::new(Obscura::new(process.clone()));
        let servers = Arc::new(Servers::new(&settings));
        let refs = Arc::new(WindowRefs::default());
        let online = Online::new(wire.clone(), around.usage, &settings);
        let eyes = Arc::new(Eyes::new(around.camera, desktop.clone(), online, around.say, &settings));
        let documents = Arc::new(Documents::new(around.index, &data));
        let abilities = Abilities::default();
        let web = || Web {
            wire: wire.clone(),
            settings: settings.clone(),
        };

        let known = Arc::new(Known {
            browser: browser.clone(),
            windows: refs.clone(),
            servers: servers.clone(),
        });
        let glance = Arc::new(Glance {
            pc: pc.clone(),
            browser: browser.clone(),
            guard: guard.clone(),
            settings: settings.clone(),
        });
        let mut registry = Registry::new(guard, known, &data, &settings, around.windows);
        if let Some(watch) = around.watch {
            registry = registry.watched(watch);
        }

        let search = |what| -> Arc<dyn Tool> {
            Arc::new(SearchTool {
                browser: browser.clone(),
                obscura: obscura.clone(),
                everyday: everyday.clone(),
                what,
                to_read: TO_READ,
            })
        };
        let state = |what| -> Arc<dyn Tool> {
            Arc::new(StateTool {
                what,
                pc: pc.clone(),
                browser: browser.clone(),
                parts: around.parts.clone(),
            })
        };
        let web_search: Arc<dyn Tool> = Arc::new(WebSearch(web()));
        let mut all: Vec<Named> = vec![
            // Files, texts and numbers.
            ("files", Arc::new(FilesTool::new(&data))),
            ("read_file", Arc::new(ReadFile)),
            ("write_file", Arc::new(WriteFile)),
            ("explain_code", Arc::new(ExplainCode)),
            ("data_tools", Arc::new(Data)),
            ("ingest_documents", Arc::new(TakeIn(documents.clone()))),
            ("search_documents", Arc::new(FindIn(documents))),
            // Projects.
            ("git", Arc::new(Git)),
            ("git_push", Arc::new(GitPush)),
            (
                "git_overview",
                Arc::new(GitOverview {
                    settings: settings.clone(),
                }),
            ),
            ("run_command", Arc::new(RunCommand)),
            ("dev", Arc::new(Dev::new(servers.clone(), &settings))),
            ("dev_status", Arc::new(DevStatus(settings.clone()))),
            (
                "diagnose_app",
                Arc::new(DiagnoseApp {
                    servers: servers.clone(),
                    tabs: browser.clone(),
                }),
            ),
            // The web, without a window.
            ("deep_search", Arc::new(DeepSearch(web_search.clone()))),
            ("web_search", web_search),
            ("news_search", Arc::new(NewsSearch(web()))),
            ("youtube_trending", Arc::new(Trending(web()))),
            ("get_weather", Arc::new(Weather(web()))),
            ("github_search", Arc::new(GithubSearch(web()))),
            ("github_repo", Arc::new(GithubRepo(web()))),
            // What JARVIS knows.
            ("search_memory", Arc::new(SearchMemory(around.keeper.clone()))),
            ("save_relation", Arc::new(SaveRelation::new(around.keeper.clone()))),
            ("forget_memory", Arc::new(ForgetMemory(around.keeper))),
            (
                "memory_brain",
                Arc::new(MemoryBrain {
                    notes: around.notes,
                    likings: around.likings,
                    errors: around.errors,
                }),
            ),
            (
                "action_history",
                Arc::new(History {
                    books: registry.books(),
                    diary: around.diary,
                    world: around.world,
                }),
            ),
            // The PC as it is.
            ("system_overview", Arc::new(SystemOverview(pc.clone()))),
            ("get_system_info", Arc::new(SystemInfo(pc.clone()))),
            ("windows_overview", Arc::new(WindowsOverview(pc.clone()))),
            ("get_open_apps", Arc::new(OpenApps(pc.clone()))),
            ("get_active_window", Arc::new(ActiveWindow(pc.clone()))),
            ("is_app_open", Arc::new(IsAppOpen(pc.clone()))),
            ("get_system_state", state(State::System)),
            ("get_pc_state", state(State::Pc)),
            ("get_jarvis_service_status", state(State::Parts)),
            // The PC under JARVIS's hands.
            (
                "open_app",
                Arc::new(OpenApp {
                    desktop: desktop.clone(),
                    browser: browser.clone(),
                    everyday: everyday.clone(),
                }),
            ),
            (
                "control_app",
                Arc::new(ControlApp {
                    desktop: desktop.clone(),
                    browser: browser.clone(),
                }),
            ),
            ("control_window", Arc::new(ControlWindow(desktop.clone()))),
            ("control_keyboard", Arc::new(ControlKeyboard(desktop.clone()))),
            ("control_mouse", Arc::new(ControlMouse(desktop.clone()))),
            ("control_process", Arc::new(ControlProcess(desktop.clone()))),
            (
                "control_system",
                Arc::new(ControlSystem {
                    desktop: desktop.clone(),
                    pc: pc.clone(),
                }),
            ),
            ("control_file", Arc::new(ControlFile)),
            (
                "ui_elements",
                Arc::new(UiElements {
                    desktop: desktop.clone(),
                    refs: refs.clone(),
                }),
            ),
            (
                "ui_action",
                Arc::new(UiAction {
                    desktop: desktop.clone(),
                    refs,
                }),
            ),
            (
                "screenshot",
                Arc::new(Screenshot {
                    desktop: desktop.clone(),
                    folder: data.join("screenshots"),
                }),
            ),
            ("clipboard", Arc::new(Clipboard(desktop.clone()))),
            // Browsers.
            ("site_search", search(search::What::Site)),
            ("youtube_search", search(search::What::YouTube)),
            ("youtube_play", search(search::What::Play)),
            (
                "browser_settings",
                Arc::new(SettingsTool {
                    browser: browser.clone(),
                    obscura: obscura.clone(),
                }),
            ),
            // The camera.
            ("look_through_camera", Arc::new(LookTool(eyes.clone()))),
            ("take_photo", Arc::new(PhotoTool(eyes.clone()))),
            ("owner_face", Arc::new(FaceTool(eyes.clone()))),
            // JARVIS itself.
            ("list_capabilities", Arc::new(ListAbilities(abilities.clone()))),
            ("model_settings", Arc::new(ModelSettings(selection.clone()))),
            ("enable_full_control_session", Arc::new(SwitchOn)),
            ("disable_full_control_session", Arc::new(SwitchOff)),
            ("get_permission_status", Arc::new(Permission)),
            ("cancel_current_action", Arc::new(Cancel(around.cancel))),
        ];
        all.extend(around.more);
        all.extend(BROWSER.map(|(name, what)| -> Named {
            let browser = browser.clone();
            (name, Arc::new(BrowserTool { browser, what }))
        }));
        all.extend(GROUPS.iter().map(|group| -> Named {
            let (obscura, choice) = (obscura.clone(), choice.clone());
            (
                group.name,
                Arc::new(ObscuraTool {
                    obscura,
                    choice,
                    group,
                    pictures: data.join("screenshots"),
                }),
            )
        }));

        // In the order of the list, which is the one a model sees.
        for about in catalogue().map_err(|e| e.to_string())? {
            let place = all.iter().position(|(name, _)| *name == about.name);
            match place {
                Some(place) => registry.add(about, all.swap_remove(place).1)?,
                None if FROM_OTHERS.contains(&about.name.as_str()) => {}
                None => return Err(format!("the tool {} is on the list, and nobody does it", about.name)),
            }
        }
        if let Some((name, _)) = all.first() {
            return Err(format!("the tool {name} is not on the list"));
        }
        abilities.are(&registry.groups(), around.windows);
        Ok(Self {
            registry,
            browser,
            servers,
            obscura: process,
            selection,
            eyes,
            choice,
            glance,
        })
    }
}

#[cfg(test)]
mod tests {
    use jarvis_pc::elements::{Element, Inside};

    use super::*;
    use crate::browser::refs::Info;

    #[test]
    fn the_guard_is_told_what_the_hands_know() {
        let work = std::env::temp_dir().join(format!("jarvis-known-{}", std::process::id()));
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("package.json"), r#"{"scripts":{"test":"vitest"}}"#).unwrap();
        let settings = Settings::default();
        let choice = Arc::new(Choice::new(&work));
        let known = Known {
            browser: Arc::new(Browser::new(&settings, &work, &work, choice)),
            windows: Arc::default(),
            servers: Arc::new(Servers::new(&settings)),
        };
        let info = Info {
            label: "Pay now".into(),
            ..Info::default()
        };
        let names = known.browser.refs.remember("t", "http://shop", vec![info]);
        assert_eq!(known.page_element(&names[0]).unwrap().label, "Pay now");
        let inside = Inside {
            elements: vec![Element {
                name: "OK".into(),
                ..Element::default()
            }],
            ..Inside::default()
        };
        let names = known.windows.remember(&inside);
        assert_eq!(known.window_element(&names[0]).unwrap().name, "OK");
        assert!(known.page_element("e9").is_none() && known.window_element("u9").is_none());

        let project = work.to_str().unwrap();
        assert_eq!(known.scripts(project)["test"], "vitest");
        assert!(!known.script_ran(project, "test"));
        known.servers.runs_now(project, "test");
        assert!(known.script_ran(project, "test") && !known.script_ran(project, "deploy"));
        assert!(!known.served(3000) && !known.is_own_server(42));
        assert!(!known.push_target(project).is_empty());
        std::fs::remove_dir_all(work).unwrap();
    }
}
