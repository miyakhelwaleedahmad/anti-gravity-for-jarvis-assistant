//! The search by meaning in JARVIS itself, held against tests/recordings/meaning.jsonl,
//! which today's Python made (tests/record/meaning.py).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_memory::index::Index as _;
use jarvis_memory::meaning::model::{Meaning, MiniLm, Net, Weights, nearness};
use jarvis_memory::meaning::own::{Facts, Ours, Own};
use jarvis_memory::meaning::pieces::Pieces;
use jarvis_memory::meaning::store::Store;
use jarvis_memory::polarity::are_opposite;
use serde_json::{Value, json};

fn recorded() -> Vec<(Value, Value)> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/meaning.jsonl");
    let text = std::fs::read_to_string(file).unwrap();
    let read = |line: &str| {
        let mut one: Value = serde_json::from_str(line).unwrap();
        (one["in"].take(), one["out"].take())
    };
    text.lines().map(read).collect()
}

fn numbers(list: &Value) -> Vec<f64> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|one| one.as_f64().unwrap())
        .collect()
}

fn ids(list: &Value) -> Vec<u32> {
    let list = list.as_array().unwrap().iter();
    list.map(|one| u32::try_from(one.as_u64().unwrap()).unwrap()).collect()
}

fn is_near(made: &[f32], known: &[f64], most: f64) -> bool {
    made.len() >= known.len() && made.iter().zip(known).all(|(a, b)| (f64::from(*a) - b).abs() <= most)
}

#[test]
fn a_text_in_the_pieces_the_model_knows() {
    let mut known: HashMap<String, u32> = [("[PAD]", 0), ("[UNK]", 100), ("[MASK]", 103)]
        .into_iter()
        .map(|(name, id)| (name.to_owned(), id))
        .collect();
    let all: Vec<(Value, Value)> = recorded()
        .into_iter()
        .filter(|(input, _)| input["text"].is_string())
        .collect();
    for (_, out) in &all {
        let pieces = out["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| one.as_str().unwrap().to_owned());
        known.extend(pieces.zip(ids(&out["ids"])));
    }
    let pieces = Pieces::new(known).unwrap();
    for (input, out) in &all {
        let text = input["text"].as_str().unwrap();
        assert_eq!(pieces.of(text), ids(&out["ids"]), "{text:?}");
    }
    assert_eq!(all.len(), 50);
    assert!(Pieces::new(HashMap::new()).is_err());
    assert!(Pieces::read(r#"{"model": {"type": "BPE", "vocab": {}}}"#).is_err());
}

/// The weights of `tiny()` in tests/record/meaning.py.
fn tiny() -> Weights {
    let mut count = 0_u32;
    let mut weights = Weights::new();
    let mut make = |name: &str, shape: &[usize], more: f32| {
        let size = shape.iter().product::<usize>();
        let numbers = (0..size).map(|_| {
            count += 1;
            ((0.7 * f64::from(count - 1)).sin() * 0.5) as f32 + more
        });
        weights.insert(name.to_owned(), (shape.to_vec(), numbers.collect()));
    };
    make("embeddings.word_embeddings.weight", &[20, 8], 0.0);
    make("embeddings.position_embeddings.weight", &[12, 8], 0.0);
    make("embeddings.token_type_embeddings.weight", &[2, 8], 0.0);
    make("embeddings.LayerNorm.weight", &[8], 1.0);
    make("embeddings.LayerNorm.bias", &[8], 0.0);
    for layer in 0..2 {
        let at = |part: &str| format!("encoder.layer.{layer}.{part}");
        for (part, to, from) in [
            ("attention.self.query", 8, 8),
            ("attention.self.key", 8, 8),
            ("attention.self.value", 8, 8),
            ("attention.output.dense", 8, 8),
            ("intermediate.dense", 16, 8),
            ("output.dense", 8, 16),
        ] {
            make(&at(&format!("{part}.weight")), &[to, from], 0.0);
            make(&at(&format!("{part}.bias")), &[to], 0.0);
        }
        for part in ["attention.output.LayerNorm", "output.LayerNorm"] {
            make(&at(&format!("{part}.weight")), &[8], 1.0);
            make(&at(&format!("{part}.bias")), &[8], 0.0);
        }
    }
    weights
}

#[test]
fn a_small_model_gives_the_same_numbers() {
    let net = Net::new(tiny(), 2).unwrap();
    let mut seen = 0;
    for (input, out) in recorded().iter().filter(|(input, _)| input["tiny"].is_array()) {
        let made = net.embed(&ids(&input["tiny"]));
        assert!(is_near(&made, &numbers(out), 2e-5), "{input}: {made:?} {out}");
        seen += 1;
    }
    assert_eq!(seen, 3);
    // Pieces it does not have, and more than it has places for, break nothing.
    assert_eq!(net.embed(&[]), [0.0; 8]);
    assert_eq!(net.embed(&[99]), [0.0; 8]);
    assert_eq!(net.embed(&[1; 40]), net.embed(&[1; 12]));
    // One that is not whole is none.
    for name in tiny().keys() {
        let mut broken = tiny();
        broken.remove(name);
        let is_last_layer = name.starts_with("encoder.layer.1.output.dense.weight");
        assert!(is_last_layer || Net::new(broken, 2).is_err(), "{name}");
        let mut broken = tiny();
        broken.get_mut(name).unwrap().1.pop();
        assert!(Net::new(broken, 2).is_err(), "{name}");
    }
    assert!(Net::new(tiny(), 3).is_err());
}

/// The real model, when it is on this PC and somebody asks for it:
/// `JARVIS_TEST_MODEL=1 cargo test --release -p jarvis-memory --test meaning -- --nocapture`.
/// It is 90 MB, so it is not in the project, and slow without `--release`.
#[test]
fn the_real_model_gives_the_same_numbers() {
    if std::env::var_os("JARVIS_TEST_MODEL").is_none() {
        eprintln!("not tried: JARVIS_TEST_MODEL is not set");
        return;
    }
    let model = match MiniLm::load(&Settings::default()) {
        Ok(model) => model,
        Err(why) => {
            eprintln!("not tried: {why}");
            return;
        }
    };
    let (mut took, mut count) = (Duration::ZERO, 0);
    for (input, out) in recorded().iter().filter(|(input, _)| input["text"].is_string()) {
        let text = input["text"].as_str().unwrap();
        let begun = Instant::now();
        let made = model.of(text);
        took += begun.elapsed();
        count += 1;
        assert!(
            is_near(&made, &numbers(&out["vector"]), 2e-4),
            "{text:?}: {:?} {out}",
            &made[..8]
        );
        assert!((nearness(&made, &made) - 1.0).abs() < 1e-5);
    }
    eprintln!("{count} texts, {} ms each", took.as_millis() / count);
}

/// Texts that begin the same mean the same, more or less.
struct Letters;

impl Meaning for Letters {
    fn of(&self, text: &str) -> Vec<f32> {
        let mut all = [0.0_f32; 26];
        for c in text.to_lowercase().bytes().filter(u8::is_ascii_lowercase) {
            all[usize::from(c - b'a')] += 1.0;
        }
        let length = all.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
        all.iter().map(|x| x / length).collect()
    }
}

fn place(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("meaning-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

async fn ready(data: &Path) -> (Arc<Own>, Ours) {
    let own = Own::new(data, &Settings::default());
    own.begin_with(|| Ok(Arc::new(Letters))).await;
    (own.clone(), Ours(own))
}

fn texts(data: &Path) -> Value {
    let text = std::fs::read(data.join("vector/texts.json")).unwrap();
    serde_json::from_slice::<Value>(&text).unwrap()["texts"].clone()
}

#[tokio::test]
async fn it_finds_and_forgets_and_is_there_again() {
    let data = place("store");
    let (own, index) = ready(&data).await;
    assert_eq!(own.told(), Ok(0));
    let (stop, keeps) = (Stop::new(), own.clone());
    let ends = stop.clone();
    let keeps = tokio::spawn(async move { keeps.keep(&ends).await });
    for (text, id) in [
        ("The owner lives in Peshawar", "f1"),
        ("The owner likes biryani", "f2"),
        ("The owner likes biryani", "f3"),
        ("The owner likes biryani.", "f4"),
        ("The owner does not like biryani", "f5"),
    ] {
        index.add(text, id).await.unwrap();
    }
    assert!(index.add("  ", "f6").await.is_err());
    let near = index.search("likes biryani, the owner!", 2).await.unwrap();
    assert_eq!((near[0].id.as_deref(), near.len()), (Some("f2"), 2));
    assert!(near[0].score > 0.99 && near[0].score > near[1].score);
    assert_eq!(
        own.told(),
        Ok(3),
        "the same twice is kept once, and its opposite is not the same"
    );
    assert!(index.search(" ", 2).await.unwrap().is_empty());
    assert_eq!(index.remove("The owner lives in Peshawar").await, "deleted");
    assert_eq!(index.remove("nobody said this").await, "deleted");
    stop.stop("the end");
    keeps.await.unwrap();
    assert_eq!(
        texts(&data),
        json!(["The owner likes biryani", "The owner does not like biryani"])
    );

    // At the next start it is all there. What is forgotten before the model is read goes too.
    let own = Own::new(&data, &Settings::default());
    let index = Ours(own.clone());
    assert!(index.search("biryani", 1).await.is_err() && index.add("x", "f7").await.is_err());
    assert!(own.told().is_err());
    assert_eq!(index.remove("The owner likes biryani").await, "deleted");
    let stop = Stop::new();
    stop.stop("at once");
    own.keep(&stop).await;
    assert_eq!(texts(&data), json!(["The owner does not like biryani"]));
    // Without a model nothing is found, and nothing is lost.
    own.begin_with(|| Err("it is not here".into())).await;
    assert_eq!(own.told(), Err("it is not here".into()));
    let (own, _) = ready(&data).await;
    assert_eq!(own.told(), Ok(1));
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn it_follows_the_facts() {
    let data = place("follow");
    let (own, index) = ready(&data).await;
    for (text, id) in [
        ("The owner is a vegetarian", "old"),
        ("The owner has a cat", "gone"),
        ("The owner has a green bicycle", "other"),
        ("The owner is not a dentist", "doc:7"),
    ] {
        index.add(text, id).await.unwrap();
    }
    let facts = Facts {
        current: vec![
            ("The owner is not a vegetarian".into(), "f1".into()),
            ("The owner is a dentist".into(), "f2".into()),
        ],
        old: vec!["The owner has a cat".into()],
    };
    assert_eq!(own.follow(facts, are_opposite, &Stop::new()).await, (2, 2));
    let all = index.search("the owner", 9).await.unwrap();
    let mut ids: Vec<&str> = all.iter().filter_map(|one| one.id.as_deref()).collect();
    ids.sort_unstable();
    assert_eq!(
        ids,
        ["doc:7", "f1", "f2", "other"],
        "a part of a document is no fact, and stays"
    );
    let _ = std::fs::remove_dir_all(&data);
}

/// `np.save` of [[0.6, 0.8], [1, 0]].
const NUMPY: &str = "934e554d5059010076007b276465736372273a20273c6634272c2027666f727472616e5f6f72646572273a2046616c73652c20277368617065273a2028322c2032292c207d202020202020202020202020202020202020202020202020202020202020202020202020202020202020202020202020202020202020202020200a9a99193fcdcc4c3f0000803f00000000";

#[test]
fn the_files_are_those_of_python() {
    let data = place("files");
    let folder = data.join("vector");
    std::fs::create_dir_all(&folder).unwrap();
    let bytes: Vec<u8> = (0..NUMPY.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&NUMPY[at..at + 2], 16).unwrap())
        .collect();
    let about = json!({"version": 1, "model": "all-MiniLM-L6-v2", "dim": 2, "count": 2, "texts": ["ہاں", "b"], "fact_ids": ["f1", null], "saved_at": 1.5});
    let write = |about: &Value, bytes: &[u8]| {
        std::fs::write(folder.join("texts.json"), about.to_string()).unwrap();
        std::fs::write(folder.join("embeddings.npy"), bytes).unwrap();
    };
    let open = || {
        let mut store = Store::new(&data, &Settings::default());
        store.open();
        store
    };
    write(&about, &bytes);
    let mut store = open();
    assert_eq!(store.len(), 2);
    let near = store.search(&[1.0, 0.0], 5);
    assert_eq!((near[0].text.as_str(), near[1].id.as_deref()), ("b", Some("f1")));
    // Written again, the numbers are the same file, sign for sign.
    store.save(1_500).unwrap();
    assert_eq!(std::fs::read(folder.join("embeddings.npy")).unwrap(), bytes);
    let read: Value = serde_json::from_slice(&std::fs::read(folder.join("texts.json")).unwrap()).unwrap();
    assert_eq!(read, about);
    // Of another model: they are let go, and made anew.
    store.fit(3);
    assert!(store.is_empty() && store.is_changed);
    store.save(1_500).unwrap();
    assert!(!folder.join("embeddings.npy").exists());

    // Anything that does not fit is not taken.
    let mut fewer = about.clone();
    fewer["texts"].as_array_mut().unwrap().pop();
    let mut ids = about.clone();
    ids["fact_ids"].as_array_mut().unwrap().pop();
    let doubles = String::from_utf8_lossy(&bytes).contains("<f4");
    assert!(doubles);
    let mut other = bytes.clone();
    let at = other.windows(3).position(|three| three == b"<f4").unwrap();
    other[at + 2] = b'8';
    for (about, bytes) in [
        (&fewer, &bytes[..]),
        (&ids, &bytes[..]),
        (&json!("no"), &bytes[..]),
        (&about, &bytes[..bytes.len() - 1]),
        (&about, &bytes[..20]),
        (&about, b"nothing"),
        (&about, &other[..]),
    ] {
        write(about, bytes);
        assert!(open().is_empty());
    }
    let _ = std::fs::remove_dir_all(&data);
}
