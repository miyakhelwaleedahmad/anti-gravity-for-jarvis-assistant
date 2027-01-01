//! JARVIS is put together, begins, and ends in order (`startJarvis` and
//! `shutdown` in `jarvis.ts`).

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use axum::routing::get;
use cpu_time::ProcessTime;
use jarvis_agents::hand::{Ask as AskAgents, HandOver, StopWork};
use jarvis_agents::task::StoppedBy;
use jarvis_agents::{Crew, Models};
use jarvis_base::ending::Step;
use jarvis_base::events::{Event, Events};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::time::now_ms;
use jarvis_core::plan::PlanState;
use jarvis_core::request::states::State as RequestState;
use jarvis_core::request::{Parts, Requests};
use jarvis_door::keys::{layers, owners};
use jarvis_door::layer::Layer;
use jarvis_door::live::Live;
use jarvis_door::{Done, Door, House as Behind, Locks};
use jarvis_goals::check::Judges;
use jarvis_goals::hand::{Ask as AskGoals, Control, Create};
use jarvis_goals::work::Specialists;
use jarvis_goals::{Book, Runner};
use jarvis_guard::files::{Folders, ThisDisk};
use jarvis_guard::gate::Phoned;
use jarvis_guard::question::{Caller, Question, Source};
use jarvis_guard::session::News;
use jarvis_guard::{Guard, Who};
use jarvis_hands::all::{Around, Hands};
use jarvis_hands::eyes::ThisCamera;
use jarvis_hands::looks::ThisPc;
use jarvis_hands::run::Program;
use jarvis_hands::steer::ThisDesktop;
use jarvis_health::Time;
use jarvis_health::first::FirstWords;
use jarvis_health::hand::{Checks, Improve, SelfCheck, SelfRepair, SpeakFirst};
use jarvis_health::heal::{Later, Runs, Waits};
use jarvis_health::improve::Improvements;
use jarvis_health::ledger::{Did, Ledger, Part as Line};
use jarvis_health::mirror::Notes as Mirror;
use jarvis_health::now::World;
use jarvis_health::own::Own;
use jarvis_health::problems::{Failure, Problems, Severity};
use jarvis_memory::diary::Diary;
use jarvis_memory::index::Service;
use jarvis_memory::keeper::Keeper;
use jarvis_memory::likings::Likings;
use jarvis_memory::meaning::own::{Facts, OursOrElse, Own as Meanings};
use jarvis_memory::notes::Notes;
use jarvis_memory::polarity::are_opposite;
use jarvis_memory::store::Store;
use jarvis_models::jev::Jev;
use jarvis_models::router::Router;
use jarvis_models::selection::Selection;
use jarvis_models::wire::{Internet, Wire};
use jarvis_repair::hand::Propose;
use jarvis_repair::mend::{Mender, why_not};
use jarvis_voice::ear::{self, Ear};
use jarvis_voice::line::Line as Voices;
use jarvis_voice::mouth::Mouth;
use jarvis_voice::online::Online;
use jarvis_voice::own;
use jarvis_voice::programs::{self, Programs, Reports};
use jarvis_voice::stopword;
use jiff::tz::TimeZone;
use serde_json::{Map, Value};
use tokio::net::TcpListener;

use super::aloud::Aloud;
use super::console::print;
use super::errors::Past;
use super::rounds::{self, Files, Strain, Watch};
use super::tells::Of;
use super::views::Load;
use super::{Held, House, Rest};

const ONLINE: &str = "JARVIS version 2 is online, sir.";
const MEASURES: Duration = Duration::from_secs(10);
const LOADS: usize = 60;
const AFTER_THE_VOICE: Duration = Duration::from_secs(20);
const LOOKS_AT_FILES: Duration = Duration::from_secs(3);
/// The owner is told when full control mode is about to end.
const LOOKS_AT_SESSION: Duration = Duration::from_secs(10);
const FADES: Duration = Duration::from_secs(60 * 60);

/// What git says of the last commits that name a problem.
pub(super) async fn log_of(jarvis: &Path, stop: &Stop) -> String {
    let args = [
        "--no-pager",
        "log",
        "-n",
        "500",
        "--format=%H%x1f%B%x1e",
        "--extended-regexp",
        "--grep=iss-[0-9a-f]{6,}",
        "HEAD",
    ];
    let git = Program {
        name: "git",
        args: &args,
        folder: Some(jarvis),
        with: &[],
        limit: Duration::from_secs(20),
    };
    let ran = git.run(stop).await.ok().filter(jarvis_hands::run::Ran::is_good);
    ran.map(|ran| ran.out).unwrap_or_default()
}

/// The house, everything in it, and nothing begun yet.
pub struct Built {
    pub house: Arc<House>,
    ear: Ear,
    hears: Arc<dyn jarvis_voice::line::Hears>,
    port: TcpListener,
    events: Events,
}

/// # Errors
/// Why JARVIS cannot begin, for the owner.
#[allow(clippy::too_many_lines, reason = "one line after the other, in their order")]
pub async fn build(jarvis: &Path, data: &Path, own: Settings, stop: &Stop) -> Result<Built, String> {
    let begun = std::time::Instant::now();
    let line = Arc::new(Voices::new(&own)?);
    // First of all: a second JARVIS must not touch anything.
    let port = TcpListener::bind(line.at)
        .await
        .map_err(|e| format!("another JARVIS is running already ({} is taken: {e})", line.at))?;
    let now: Time = Arc::new(|| i64::try_from(now_ms()).unwrap_or_default());
    let zone = TimeZone::system();
    let settings = Selection::new(own.clone(), data).chosen();
    let root = data.parent().unwrap_or(jarvis);
    let broken = |what: &str| {
        let what = what.to_owned();
        move |e: std::io::Error| format!("{what} cannot be read: {e}")
    };
    // Such a file stays as it is, and the owner is told where its copies are.
    let damaged = |what: &str| {
        let broken = broken(what);
        move |e| {
            let why = broken(e);
            format!(
                "{why}. The file is not touched. \"jarvis-brain copies\" shows its copies, and \"jarvis-brain back <name>\" \
                 brings one back"
            )
        }
    };
    let wire: Arc<dyn Wire> = Arc::new(Internet::new().map_err(|fault| fault.to_string())?);
    let router = Arc::new(Router::new(settings.clone(), &wire, data));
    let ledger = Arc::new(Ledger::default());
    {
        let (ledger, first) = (Arc::downgrade(&ledger), router.status.provider().to_owned());
        router.status.follow(move |provider, fault| {
            let Some(ledger) = ledger.upgrade() else { return };
            if fault.is_some_and(|fault| fault.why == jarvis_models::fault::Why::Aborted) {
                return;
            }
            let backup = provider != first;
            let cause = match fault {
                None if backup => format!("the backup model ({provider}) answered"),
                None => "chat answered".into(),
                Some(fault) => {
                    let why = serde_json::to_value(fault.why).unwrap_or_default();
                    let text = jarvis_base::text::first(&fault.to_string(), 160).to_owned();
                    format!("{}: {text}", why.as_str().unwrap_or_default())
                }
            };
            ledger.note(Did {
                pipeline: Line::BrainToLlm,
                ok: fault.is_none(),
                cause,
                correlation_id: None,
                at: i64::try_from(now_ms()).unwrap_or_default(),
                backup,
            });
        });
    }
    let online = Online::new(&settings, wire.clone(), router.usage.clone());
    let mouth = Mouth::new(line.clone(), Some(online), ledger.clone(), &settings, print);
    let notes = Arc::new(Notes::new(&settings, data, now.clone()));
    let find = {
        let notes = notes.clone();
        Box::new(move |question: &str| {
            let found = notes.search(question, 5).into_iter();
            found.map(|one| (one.path, one.title, one.score)).collect()
        })
    };
    let mirror = Arc::new(Mirror::new(&settings, data, find));
    let problems = Problems::open(data.join("repairs"), jarvis, mirror.clone(), now.clone());
    let house = Arc::new(House {
        settings: settings.clone(),
        jarvis: jarvis.to_owned(),
        data: data.to_owned(),
        now: now.clone(),
        zone: zone.clone(),
        begun,
        line: line.clone(),
        mouth: mouth.clone(),
        aloud: Aloud::new(&settings),
        router: router.clone(),
        ledger: ledger.clone(),
        problems: problems.clone(),
        stop: stop.clone(),
        rest: OnceLock::new(),
    });
    let of = || Of(house.clone());

    let text = |path: &Path| path.to_string_lossy().into_owned();
    let home = settings
        .text("USERPROFILE")
        .or_else(|| settings.text("HOME"))
        .unwrap_or(".");
    let folders = Folders {
        style: jarvis_base::paths::HERE,
        jarvis: text(jarvis),
        temp: text(&std::env::temp_dir()),
        home: home.to_owned(),
    };
    let guard = Arc::new(Guard::new(folders, Arc::new(ThisDisk), Arc::new(of()), data, &settings));

    let meaning = Meanings::new(data, &settings);
    let index = Arc::new(OursOrElse::new(meaning.clone(), Service::new(data, &settings)));
    let store = Store::open(root, index.clone(), now.clone(), &settings).map_err(damaged("the memory"))?;
    let diary = Arc::new(Diary::new(data, now.clone()));
    let likings = Arc::new(Likings::new(notes.clone(), now.clone()));
    let world = super::knows::world(&house);
    let keeper = Arc::new(Keeper::new(
        Arc::new(store),
        diary.clone(),
        notes.clone(),
        likings.clone(),
        world.clone(),
    ));

    let runs = Runs::open(
        problems.clone(),
        ledger.clone(),
        Arc::new(of()),
        &settings,
        Waits::default(),
    );
    let own_health = Own::new(runs, mirror, &settings);
    let checks = Arc::new(Checks {
        own: own_health.clone(),
        ledger: ledger.clone(),
        me: Arc::new(of()),
    });
    let mind = data.join("mind");
    let improve = Arc::new(Improvements::open(&mind, problems.clone(), |issue| {
        why_not(Some(issue)).is_none()
    }));
    let first = Arc::new(FirstWords::open(&mind, now.clone(), zone));

    let models: Arc<dyn Models> = router.clone();
    let crew = Crew::new(settings.clone(), models.clone(), data, now.clone());
    let book = Book::open(root, now.clone(), &settings).map_err(damaged("the goals"))?;
    let workers = Arc::new(Specialists {
        crew: crew.clone(),
        guard: guard.clone(),
    });
    let judges = Judges {
        models: models.clone(),
        jev: Jev::of(&settings, wire.clone(), router.usage.clone()),
    };
    let runner = Runner::new(
        book.clone(),
        workers,
        models,
        Some(Arc::new(judges)),
        Arc::new(of()),
        &settings,
        stop,
    );

    let hand_over = HandOver {
        crew: crew.clone(),
        home: Arc::new(of()),
    };
    let owner = of();
    let propose = Arc::new(Propose {
        mender: Arc::new(Mender::new(jarvis, data, &settings, problems.clone(), router.clone())),
        guard: guard.clone(),
        problems: problems.clone(),
        improve: improve.clone(),
        tell: Box::new(move |text| {
            print(text);
            owner.0.aloud.say(text);
        }),
        ends: stop.clone(),
        work: Mutex::default(),
    });
    let more: Vec<(&'static str, Arc<dyn jarvis_tools::Tool>)> = vec![
        ("delegate_task", Arc::new(hand_over)),
        ("agent_status", Arc::new(AskAgents(crew.clone()))),
        ("cancel_agent_task", Arc::new(StopWork(crew.clone()))),
        ("goal_create", Arc::new(Create(book.clone()))),
        ("goal_status", Arc::new(AskGoals(book.clone()))),
        ("goal_control", Arc::new(Control(runner.clone()))),
        ("self_check", Arc::new(SelfCheck(checks.clone()))),
        ("speak_first", Arc::new(SpeakFirst(first.clone()))),
        ("improvements", Arc::new(Improve(improve.clone()))),
        ("self_repair", Arc::new(SelfRepair(checks.clone()))),
        ("propose_code_repair", propose.clone()),
    ];
    let (say, stops) = (Arc::downgrade(&mouth), (Arc::downgrade(&crew), own_health.clone()));
    let hands = Hands::new(Around {
        guard: guard.clone(),
        data: data.to_owned(),
        settings: own,
        windows: cfg!(windows),
        wire,
        usage: router.usage.clone(),
        index,
        keeper: keeper.clone(),
        diary,
        notes,
        likings,
        world: world.clone(),
        errors: Some(Arc::new(Past(problems))),
        pc: Arc::new(ThisPc),
        desktop: Arc::new(ThisDesktop),
        camera: Arc::new(ThisCamera::new(jarvis)),
        say: Arc::new(move |text| {
            if let Some(mouth) = say.upgrade() {
                mouth.speak(text, false);
            }
        }),
        parts: Arc::new(of()),
        cancel: Arc::new(move || {
            let (crew, health) = &stops;
            let stopped = crew.upgrade().map_or(0, |crew| {
                let open: Vec<String> = crew.look_at_all(|runs| {
                    let open = runs.iter().filter(|run| run.ended.is_none());
                    open.map(|run| run.id.clone()).collect()
                });
                let why = "the owner cancelled it";
                open.iter().filter(|run| crew.stop(run, why, StoppedBy::User)).count()
            });
            let heals = health.runs.active().is_some();
            if heals {
                health.runs.stop();
            }
            stopped > 0 || heals
        }),
        watch: Some(Arc::new(of())),
        more,
    })?;
    let (held, registry) = Held::of(hands);
    crew.equip(registry.clone());

    let events = Events::default();
    let parts = Parts {
        thinks: router,
        tools: registry.clone(),
        memory: keeper.clone(),
        world,
        voice: Arc::new(super::tells::Speaks {
            mouth: mouth.clone(),
            house: of(),
        }),
        goals: book.clone(),
        me: Arc::new(of()),
    };
    let requests = Arc::new(Requests::new(parts, events.clone(), &settings));
    let parts = ear::Parts {
        line,
        mouth,
        requests: requests.clone(),
        guard: guard.clone(),
        ledger,
        orders: Arc::new(of()),
    };
    let (ear, way, hears) = Ear::new(parts, &settings);
    let waits = house.clone();
    let rest = Rest {
        guard,
        own: own_health,
        checks,
        keeper,
        crew,
        book,
        runner,
        improve,
        propose,
        meaning,
        first,
        world: World::new(
            now.clone(),
            Arc::new(of()),
            Arc::new(move || waits.rest()?.guard.gate.waiting()),
        ),
        registry,
        hands: held,
        requests,
        way,
        layer: Arc::new(Layer::new(Arc::new(of()), now.clone())),
        live: Arc::new(Live::new(Arc::new(of()), now)),
        phones: OnceLock::new(),
        programs: OnceLock::new(),
        loads: Mutex::new(VecDeque::new()),
        disks: Mutex::default(),
    };
    if house.rest.set(rest).is_err() {
        return Err("JARVIS was put together twice".into());
    }
    Ok(Built {
        house,
        ear,
        hears,
        port,
        events,
    })
}

impl Built {
    /// JARVIS begins. What is given back ends it, in this order.
    pub async fn begin(self) -> Vec<Step> {
        let Self {
            house,
            ear,
            hears,
            port,
            events,
        } = self;
        let stop = house.stop.clone();
        let Some(rest) = house.rest() else { return Vec::new() };
        // These outlive `stop`: what the others still say at the end is kept too.
        let last = Stop::new();
        let keeps = [
            tokio::spawn({
                let (keeper, last) = (rest.keeper.clone(), last.clone());
                async move {
                    tokio::join!(keeper.store.keep(&last), keeper.keep_notes(&last));
                }
            }),
            tokio::spawn({
                let (book, last) = (rest.book.clone(), last.clone());
                async move { book.keep(&last).await }
            }),
            tokio::spawn({
                let (problems, ledger, last) = (house.problems.clone(), house.ledger.clone(), last.clone());
                async move { problems.keep(&ledger, &last).await }
            }),
            tokio::spawn({
                let (meaning, last) = (rest.meaning.clone(), last.clone());
                async move { meaning.keep(&last).await }
            }),
        ];

        rest.guard.gate.has_console(true);
        tokio::spawn(house.line.clone().listen(port, hears, stop.clone()));
        tokio::spawn(ear.listen(stop.clone()));
        spawn(
            &house,
            &stop,
            |house, stop| async move { house.mouth.keep(&stop).await },
        );
        spawn(&house, &stop, |house, _| async move { house.say_what_waits().await });
        spawn(&house, &stop, |house, stop| async move {
            if let Some(rest) = house.rest() {
                rest.own.clone().keep(&stop).await;
            }
        });
        spawn(&house, &stop, |house, stop| async move {
            follow(&house, events, &stop).await
        });
        spawn(
            &house,
            &stop,
            |house, stop| async move { look_after(&house, &stop).await },
        );
        spawn(
            &house,
            &stop,
            |house, stop| async move { health_page(&house, &stop).await },
        );
        spawn(
            &house,
            &stop,
            |house, stop| async move { keep_copies(&house, &stop).await },
        );
        spawn(&house, &stop, |house, stop| async move {
            learn_meanings(&house, &stop).await
        });

        for root in rest.crew.mark_cut_off() {
            tracing::info!("the agents' work {root} was cut off by the end of JARVIS; it does not begin again");
        }
        let restarted = rest.runner.begin().await;
        if restarted.again + restarted.for_the_owner + restarted.done > 0 {
            tracing::info!(
                "goals that were cut off: {} go on, {} wait for you, {} were done already",
                restarted.again,
                restarted.for_the_owner,
                restarted.done
            );
        }
        let goals = tokio::spawn(rest.runner.clone().run());
        let (door, phone) = tokio::join!(open_the_door(&house, &stop), super::phone::open(&house, &stop));
        let doors = door.into_iter().chain(phone).collect();

        let of: Arc<dyn Reports> = Arc::new(Of(house.clone()));
        let which = programs::all(&house.settings);
        let (voices, voice_tasks) = Programs::start(which, &house.jarvis, &house.settings, &of, &stop);
        let _ = rest.programs.set(voices);
        if own::is_wanted(&house.settings) {
            tracing::info!("JARVIS speaks itself, with Windows' voice (JARVIS_TTS_WINDOWS)");
            spawn(&house, &stop, |house, stop| async move {
                own::speak(house.line.at, &house.settings, Arc::new(own::Windows), stop).await;
            });
        }
        if stopword::is_wanted(&house.settings) {
            listen_for_stop(&house, &stop);
        }
        spawn(&house, &stop, |house, stop| async move {
            watch_the_files(&house, &stop).await
        });
        house.mouth.speak(ONLINE, false);
        house.read_the_console();
        steps(&house, goals, doors, voice_tasks, keeps, last)
    }
}

fn spawn<F: Future<Output = ()> + Send + 'static>(
    house: &Arc<House>,
    stop: &Stop,
    work: impl FnOnce(Arc<House>, Stop) -> F,
) {
    tokio::spawn(work(house.clone(), stop.clone()));
}

/// "Jarvis, stop" while JARVIS speaks, with Windows' own recogniser.
fn listen_for_stop(house: &Arc<House>, stop: &Stop) {
    let (speaks, stopped) = (house.clone(), house.clone());
    let done = stopword::listen(
        Box::new(stopword::here),
        Arc::new(move || speaks.mouth.is_heard()),
        Arc::new(move || {
            if let Some(rest) = stopped.rest() {
                rest.way.ask("stop", Source::Voice);
            }
        }),
        stop.clone(),
    );
    if let Err(e) = done {
        tracing::warn!("\"Jarvis, stop\" is not heard while JARVIS speaks: {e}");
    }
}

/// The end, one part after the other: first what works, then what keeps.
fn steps(
    house: &Arc<House>,
    goals: tokio::task::JoinHandle<()>,
    doors: Vec<tokio::task::JoinHandle<()>>,
    voices: Vec<tokio::task::JoinHandle<()>>,
    keeps: [tokio::task::JoinHandle<()>; 4],
    last: Stop,
) -> Vec<Step> {
    let of = |name, work: fn(&Rest)| {
        let house = house.clone();
        Step::new(name, async move {
            if let Some(rest) = house.rest() {
                work(rest);
            }
            Ok(())
        })
    };
    let wait = |name, tasks: Vec<tokio::task::JoinHandle<()>>| {
        Step::new(name, async move {
            for task in tasks {
                let _ = task.await;
            }
            Ok(())
        })
    };
    let obscura = house.clone();
    let repair = house.clone();
    let finish = house.clone();
    let broke = house.clone();
    vec![
        of("the request", |rest| {
            if rest.requests.states.now() != RequestState::Idle {
                rest.requests.interrupt("JARVIS is ending");
            }
        }),
        wait("the goals", vec![goals]),
        of("the agents", |rest| {
            rest.crew.stop_all();
        }),
        Step::new("Obscura", async move {
            if let Some(rest) = obscura.rest() {
                rest.hands.obscura.stop().await;
            }
            Ok(())
        }),
        Step::new("the repair of the code", async move {
            if let Some(rest) = repair.rest() {
                rest.propose.finish().await;
            }
            Ok(())
        }),
        wait("the voice programs", voices),
        wait("the doors for the window and the phone", doors),
        Step::new("the tools", async move {
            if let Some(rest) = finish.rest() {
                rest.registry.finish().await;
                rest.book.pause_requests();
            }
            Ok(())
        }),
        Step::new("the memory, the goals and the problems", async move {
            // What ended JARVIS is one of its problems, and the first to repair.
            if let Some(why) = jarvis_base::broken::last() {
                broke.problems.note(&Failure {
                    part: "jarvis".into(),
                    message: why,
                    severity: Some(Severity::High),
                    ..Failure::default()
                });
            }
            last.stop("the end");
            for task in keeps {
                let _ = task.await;
            }
            Ok(())
        }),
    ]
}

/// The window and the self-aware layer hear of every change.
async fn follow(house: &House, events: Events, stop: &Stop) {
    let Some(rest) = house.rest() else { return };
    let mut states = events.listen();
    let mut did = house.ledger.listen();
    let mut goals = rest.runner.listen();
    let mut solved = house.problems.listen();
    let live = Arc::downgrade(&rest.live);
    house.mouth.follow(move |_| {
        if let Some(live) = live.upgrade() {
            live.changed();
        }
    });
    let mut told: Option<String> = None;
    loop {
        tokio::select! {
            () = stop.stopped() => return,
            state = states.next() => {
                if !matches!(state, Some(Event::State(_))) {
                    continue;
                }
                rest.own.talks(house.is_quiet());
                if let Some((plan, _)) = rest.requests.plans().pop() {
                    let (id, state) = {
                        let plan = plan.lock().unwrap_or_else(PoisonError::into_inner);
                        (plan.id.clone(), plan.state)
                    };
                    let is_over = !matches!(state, PlanState::Building | PlanState::Running);
                    if is_over && told.as_ref() != Some(&id) {
                        let word = serde_json::to_value(state).unwrap_or_default();
                        rest.live.ended(word.as_str().unwrap_or_default());
                        told = Some(id);
                        continue;
                    }
                }
                rest.live.changed();
            }
            Ok(_) = did.recv() => rest.layer.changed(),
            Ok(_) = goals.recv() => rest.layer.changed(),
            Ok(_) = solved.recv() => rest.layer.changed(),
            else => return,
        }
    }
}

/// What is looked at now and then.
async fn look_after(house: &House, stop: &Stop) {
    let Some(rest) = house.rest() else { return };
    let mut measure = tokio::time::interval(MEASURES);
    let mut session = tokio::time::interval(LOOKS_AT_SESSION);
    let mut fade = tokio::time::interval_at(tokio::time::Instant::now() + FADES, FADES);
    let mut before = None;
    let mut watch = Watch::default();
    let mut worked = (ProcessTime::try_now().ok(), tokio::time::Instant::now());
    let obscura = rest.hands.obscura.clone();
    let ahead = async move { obscura.read_ahead().await };
    tokio::pin!(ahead);
    let mut is_ahead = false;
    loop {
        tokio::select! {
            () = stop.stopped() => return,
            () = &mut ahead, if !is_ahead => is_ahead = true,
            planned = measure.tick() => {
                let late = planned.elapsed().as_secs_f64() * 1_000.0;
                let pc = rest.hands.glance.pc.clone();
                let measured = tokio::task::spawn_blocking(move || {
                    let now = pc.counted().ok()?;
                    let cpu = before.map_or(0.0, |before| now.since(before));
                    let machine = pc.machine(cpu).ok()?;
                    Some((now, cpu, machine.memory, machine.disks))
                });
                let Ok(Some((now, cpu, memory, disks))) = measured.await else { continue };
                let is_first = before.replace(now).is_none();
                if is_first {
                    continue;
                }
                let since = std::mem::replace(&mut worked, (ProcessTime::try_now().ok(), tokio::time::Instant::now()));
                let own = worked.0.zip(since.0).map(|(now, then)| now.duration_since(then));
                let memory_mb = memory_stats::memory_stats().map_or(0.0, |own| (own.physical_mem as f64 / 1_048_576.0).round());
                let strain = Strain {
                    late_ms: late,
                    cpu: own.unwrap_or_default().as_secs_f64() / since.1.elapsed().as_secs_f64().max(0.001) * 100.0,
                    memory_mb,
                };
                for (how, from, text) in watch.look(strain) {
                    house.alert(how, from, &text, true);
                }
                *rest.disks.lock().unwrap_or_else(PoisonError::into_inner) = disks;
                let mb = |gb: f64| (gb * 1_024.0).round();
                let mut loads = rest.loads.lock().unwrap_or_else(PoisonError::into_inner);
                if loads.len() == LOADS {
                    loads.pop_front();
                }
                loads.push_back(Load {
                    at: (house.now)(),
                    cpu,
                    memory_mb,
                    late_ms: late.round(),
                    free_mb: mb(memory.free_gb),
                    total_mb: mb(memory.total_gb),
                });
            }
            _ = session.tick() => match rest.guard.session.look() {
                Some(News::EndsSoon { minutes }) => {
                    let s = if minutes == 1 { "" } else { "s" };
                    house.aloud.say(&format!(
                        "Sir, full control mode ends in {minutes} minute{s}. Say \"renew full control\" for more time."
                    ));
                }
                Some(News::Ended) => house.aloud.say("Full control mode has ended, sir."),
                None => {}
            },
            _ = fade.tick() => {
                let (faded, gone) = rest.keeper.store.fade();
                tracing::debug!("the memory: {faded} facts faded, {gone} went to the archive");
            }
        }
    }
}

/// Reads the model of the search by meaning, and tells it the facts.
async fn learn_meanings(house: &House, stop: &Stop) {
    let Some(rest) = house.rest() else { return };
    // After the voice programs: they read from the same slow disk, and are waited for.
    if stop.unless(tokio::time::sleep(AFTER_THE_VOICE)).await.is_err() {
        return;
    }
    rest.meaning.begin(&house.settings).await;
    if rest.meaning.is_off() {
        return;
    }
    let (mut current, old) = rest.keeper.store.all();
    current.sort_by(|a, b| {
        b.importance
            .total_cmp(&a.importance)
            .then(b.timestamp.cmp(&a.timestamp))
    });
    let most = house.settings.whole("JARVIS_VECTOR_REBUILD_LIMIT", 0, 0, 100_000) as usize;
    if most > 0 {
        current.truncate(most);
    }
    let facts = Facts {
        current: current.into_iter().map(|fact| (fact.fact, fact.id)).collect(),
        old: old.into_iter().map(|fact| fact.fact).collect(),
    };
    let count = facts.current.len();
    let (came, went) = rest.meaning.follow(facts, are_opposite, stop).await;
    tracing::info!("the search by meaning knows the {count} facts: {came} are new, {went} are gone");
}

/// A copy of the memory and the goals, now and then.
async fn keep_copies(house: &House, stop: &Stop) {
    let Some(every) = rounds::every(&house.settings) else {
        tracing::info!("no copies are kept (JARVIS_BACKUP_INTERVAL_HOURS=0)");
        return;
    };
    while stop.unless(tokio::time::sleep(every)).await.is_ok() {
        let root = house.data.parent().unwrap_or(&house.jarvis).to_owned();
        let copied = tokio::task::spawn_blocking(move || rounds::copy(&root, now_ms())).await;
        match copied {
            Ok(Ok((name, 0))) => tracing::info!("a copy of the memory and the goals was kept: {name}"),
            Ok(Ok((name, bad))) => {
                let text = format!("{bad} files are missing in the copy {name}");
                house.alert("warning", "backup", &text, false);
            }
            Ok(Err(e)) => house.alert("warning", "backup", &format!("no copy could be kept: {e}"), false),
            Err(e) => tracing::error!("keeping a copy broke: {e}"),
        }
    }
}

/// A voice program whose file was changed is started anew, when nobody speaks.
async fn watch_the_files(house: &Arc<House>, stop: &Stop) {
    let Some(programs) = house.rest().and_then(|rest| rest.programs.get()) else {
        return;
    };
    // The one for the screen is not watched, as before.
    let which = programs::all(&house.settings)
        .into_iter()
        .filter(|one| one.file.starts_with("voice/"));
    let which: Vec<programs::Which> = which.collect();
    let mut files = Files::default();
    let mut waits: Vec<&'static str> = Vec::new();
    loop {
        let (all, jarvis) = (which.clone(), house.jarvis.clone());
        let written = move || {
            let of = |file: &str| {
                std::fs::metadata(jarvis.join(file))
                    .and_then(|about| about.modified())
                    .ok()
            };
            all.iter().map(|one| (one.name, of(one.file))).collect::<Vec<_>>()
        };
        if let Ok(written) = tokio::task::spawn_blocking(written).await {
            for name in files.look(&written) {
                if !waits.contains(&name) {
                    waits.push(name);
                }
            }
        }
        if house.is_quiet() {
            for name in std::mem::take(&mut waits) {
                if !rounds::may_restart(name, programs.how(name).as_ref()) {
                    tracing::info!("the file of {name} was changed; it is used at the next start");
                    continue;
                }
                tracing::info!("the file of {name} was changed: it is started anew");
                if let Err(why) = programs.restart(name).await {
                    tracing::warn!("{why}");
                }
            }
        }
        if stop.unless(tokio::time::sleep(LOOKS_AT_FILES)).await.is_err() {
            return;
        }
    }
}

/// How each part is, in one word, for `http://127.0.0.1:9001/health`.
async fn health_page(house: &Arc<House>, stop: &Stop) {
    let port = house.settings.whole("HEALTH_PORT", 9_001, 0, 65_535) as u16;
    let listener = match TcpListener::bind((house.line.at.ip(), port)).await {
        Ok(listener) => listener,
        Err(e) => {
            tracing::warn!("the health page is not there: port {port}: {e}");
            return;
        }
    };
    let me = Arc::downgrade(house);
    let page = move || {
        let me = me.upgrade();
        async move {
            let all = me.map(|me| me.ledger.all(Some(&me.connected()), (me.now)()));
            let state = |one: &jarvis_health::ledger::Status| {
                let state = serde_json::to_value(one.state).unwrap_or_default();
                (one.pipeline.name().to_owned(), state)
            };
            let all: Map<String, Value> = all.iter().flatten().map(state).collect();
            let head = [("content-type", "application/json"), ("cache-control", "no-store")];
            (head, Value::Object(all).to_string())
        }
    };
    let rooms = axum::Router::new().route("/health", get(page));
    let _ = stop.unless(axum::serve(listener, rooms).into_future()).await;
}

async fn open_the_door(house: &Arc<House>, stop: &Stop) -> Option<tokio::task::JoinHandle<()>> {
    let (rest, settings) = (house.rest()?, &house.settings);
    if settings.text("JARVIS_CONTROL_CENTER") != Some("1") {
        return None;
    }
    let locks = owners(settings, &house.data).and_then(|owner| {
        let layer = layers(&house.data)?;
        Ok(Locks { owner, layer })
    });
    let locks = match locks {
        Ok(locks) => locks,
        Err(e) => {
            tracing::warn!("no door for the window: its key cannot be kept: {e}");
            return None;
        }
    };
    let port = settings.whole("JARVIS_CONTROL_CENTER_PORT", 7_790, 1, 65_535) as u16;
    let behind = Arc::new(Of(house.clone()));
    let opened = Door::open(
        port,
        behind,
        rest.live.clone(),
        rest.layer.clone(),
        locks,
        house.now.clone(),
        stop,
    );
    match opened.await {
        Ok((door, serving)) => {
            own_programs(house, door.port());
            Some(serving)
        }
        Err(e) => {
            tracing::warn!("no door for the window: port {port}: {e}");
            None
        }
    }
}

/// The window and the self-aware layer: programs of their own, that end by
/// themselves when JARVIS is gone (`system/ownProgram.ts`).
fn own_programs(house: &House, port: u16) {
    if !cfg!(windows) {
        return;
    }
    let settings = &house.settings;
    let eyes: &[&str] = if settings.not_off("JARVIS_EYES") {
        &["--eyes"]
    } else {
        &[]
    };
    let all: [(&str, &str, &str, &[&str]); 2] = [
        (
            "the window",
            "jarvis-interface.exe",
            "JARVIS_INTERFACE",
            &["--with-jarvis"],
        ),
        ("the self-aware layer", "jarvis-mind.exe", "JARVIS_MIND", eyes),
    ];
    for (what, file, switch, args) in all {
        if !settings.not_off(switch) {
            continue;
        }
        let built = house.jarvis.join("interface").join("dist");
        let places = [built.join(file), built.join("release").join(file)];
        let Some(program) = places.into_iter().find(|place| place.is_file()) else {
            tracing::info!("{what} is not there: interface\\dist\\{file} (see interface/README.md)");
            continue;
        };
        let mut command = std::process::Command::new(program);
        command
            .args(args)
            .current_dir(&house.jarvis)
            .env_clear()
            .envs(jarvis_base::child::environment())
            .env("JARVIS_CONTROL_CENTER_PORT", port.to_string())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Some(root) = settings.text("JARVIS_DATA_ROOT") {
            command.env("JARVIS_DATA_ROOT", root);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            command.creation_flags(0x0000_0208); // on its own, and not in this console
        }
        match command.spawn() {
            Ok(_) => tracing::info!("{what} opens; {switch}=off in .env keeps it closed"),
            Err(e) => tracing::warn!("{what} did not open: {e}. JARVIS goes on without it."),
        }
    }
}

/// JARVIS behind the door.
impl Behind for Of {
    fn run<'a>(&'a self, tool: &'a str, args: Map<String, Value>) -> Later<'a, Done> {
        Box::pin(async move {
            let Some(rest) = self.0.rest() else {
                return Done {
                    error: Some("JARVIS is still starting".into()),
                    ..Done::default()
                };
            };
            let who = Who {
                request: Some(format!("{tool} (the owner, in the window)")),
                source: Some(Source::Cli),
                ..Who::default()
            };
            let done = rest.registry.execute(tool, &args, &who, &self.0.stop).await;
            Done {
                success: done.success,
                output: done.output,
                error: done.error,
            }
        })
    }

    fn model(&self) -> Value {
        self.0.model_view()
    }

    fn view<'a>(&'a self, name: &'a str) -> Later<'a, Option<Result<Value, String>>> {
        Box::pin(self.0.view(name))
    }

    fn is_asked(&self) -> bool {
        self.0.rest().is_some_and(|rest| rest.guard.gate.waiting().is_some())
    }

    fn hear(&self, text: String) {
        if let Some(reply) = self.0.phone_order(&text, true) {
            print(&format!("[JARVIS] {}", reply.text));
            self.0.mouth.speak(&reply.spoken, false);
        } else if let Some(rest) = self.0.rest() {
            rest.way.ask(&text, Source::Cli);
        }
    }

    fn hear_from(&self, text: String, caller: Caller) {
        if super::phone::is_order(&text) {
            self.0
                .tell_phone(&caller, "That counts at the PC only, sir. You can forget a phone and switch the power off on the screen of the PC.");
        } else if let Some(rest) = self.0.rest() {
            rest.way.ask_from(&text, caller);
        }
    }

    fn asked_of(&self, caller: &Caller) -> Option<(Question, u64)> {
        self.0.rest()?.guard.gate.asked_of(caller)
    }

    fn phoned(&self, reply: &Phoned<'_>) -> Result<(), &'static str> {
        let rest = self.0.rest().ok_or("JARVIS is still starting.")?;
        rest.guard.gate.phoned(reply)
    }

    fn phone_power(&self, on: bool) {
        self.0.may_phones_answer(on);
    }

    fn shut_down(&self) {
        self.0.stop.stop("the owner ended it in the window");
    }
}
