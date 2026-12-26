//! Tiny models of each kind (`tests/`), their numbers drawn at random, with the vectors `sentence-transformers` 5.4.1 gives
//! for them (`expected.json`; for the table, the mean written out with PyTorch): what is checked is the sums, not the
//! sense. `real` checks whole models the same way.

mod memory;

use std::path::{Path, PathBuf};

use crate::{Error, Files, Model, Role};

/// A model's files in memory, to be spoilt.
#[derive(Clone, Default)]
struct Kept {
    config: Vec<u8>,
    tokenizer: Vec<u8>,
    weights: Vec<u8>,
    modules: Option<Vec<u8>>,
    pooling: Option<Vec<u8>>,
    prompts: Option<Vec<u8>>,
}

impl Kept {
    fn of(folder: &Path) -> Kept {
        let file = |name: &str| std::fs::read(folder.join(name)).ok();
        Kept {
            config: file("config.json").unwrap(),
            tokenizer: file("tokenizer.json").unwrap(),
            weights: file("model.safetensors").unwrap(),
            modules: file("modules.json"),
            pooling: file("1_Pooling/config.json"),
            prompts: file("config_sentence_transformers.json"),
        }
    }

    fn read(&self) -> Result<Model, Error> {
        Model::read(&Files {
            config: &self.config,
            tokenizer: &self.tokenizer,
            weights: &self.weights,
            modules: self.modules.as_deref(),
            pooling: self.pooling.as_deref(),
            prompts: self.prompts.as_deref(),
        })
    }

    /// With this said otherwise in `config.json`.
    fn with(&self, key: &str, value: serde_json::Value) -> Kept {
        let mut config: serde_json::Value = serde_json::from_slice(&self.config).unwrap();
        config[key] = value;
        Kept { config: config.to_string().into_bytes(), ..self.clone() }
    }
}

const KINDS: [&str; 4] = ["bert", "modernbert", "xlm-roberta", "table"];

fn tiny(kind: &str) -> Kept {
    Kept::of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tests").join(kind))
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// The vectors of `folder/expected.json` against ours: the worst cosine.
fn worst(folder: &Path) -> f32 {
    let model = Kept::of(folder).read().unwrap();
    let expected: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(folder.join("expected.json")).unwrap()).unwrap();
    let near = |e: &serde_json::Value| {
        let theirs: Vec<f32> = serde_json::from_value(e["vector"].clone()).unwrap();
        cosine(&model.embed(e["text"].as_str().unwrap(), Role::Passage).unwrap().unwrap(), &theirs)
    };
    expected.iter().map(near).fold(1.0, f32::min)
}

#[test]
fn the_vectors_are_the_references() {
    for kind in KINDS {
        let worst = worst(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tests").join(kind));
        assert!(worst > 0.99999, "{kind}: {worst}");
    }
}

/// A model run as if it were another gives vectors that look like any others: it must not be run.
#[test]
fn what_it_does_not_know_is_refused() {
    let bert = tiny("bert");
    let why = |k: Kept| k.read().err().map(|e| e.to_string()).unwrap_or_default();
    assert!(why(bert.with("model_type", "gpt2".into())).contains("`gpt2`"));
    assert!(why(bert.with("hidden_act", "tanh".into())).contains("tanh"));
    assert!(why(bert.with("position_embedding_type", "relative_key".into())).contains("places"));
    let step = br#"[{"type": "sentence_transformers.models.Dense"}]"#.to_vec();
    assert!(why(Kept { modules: Some(step.clone()), ..bert.clone() }).contains("Dense"));
    let most = br#"{"pooling_mode_max_tokens": true}"#.to_vec();
    assert!(why(Kept { pooling: Some(most), ..bert.clone() }).contains("gathers"));
    // Told before the weights are there, too.
    assert!(Model::could_read(&bert.config, bert.modules.as_deref()).is_ok());
    assert!(Model::could_read(&bert.with("model_type", "gpt2".into()).config, None).is_err());
    assert!(Model::could_read(&bert.config, Some(&step)).is_err());
    assert!(Model::could_read(&tiny("table").config, None).is_ok());
}

/// A text longer than the model reads is read in windows: the same thing said again and again is still that thing.
#[test]
fn a_long_text_is_read_in_windows() {
    for kind in KINDS {
        let model = tiny(kind).read().unwrap();
        let once = "bread flour water dough oven ".repeat(20);
        let (short, long) = (model.embed(&once, Role::Passage).unwrap(), model.embed(&once.repeat(9), Role::Passage));
        let near = cosine(&short.unwrap(), &long.unwrap().unwrap());
        assert!(near > 0.98, "{kind}: {near}");
    }
}

#[test]
fn a_text_that_says_nothing_has_no_vector() {
    for kind in KINDS {
        let model = tiny(kind).read().unwrap();
        assert_eq!(model.embed(" \n ", Role::Passage).unwrap(), None, "{kind}");
        assert_eq!(model.dimensions(), 16);
    }
}

#[test]
fn a_question_may_be_told_from_a_note() {
    let prompts = br#"{"prompts": {"query": "star ", "passage": "bread "}}"#.to_vec();
    let model = Kept { prompts: Some(prompts), ..tiny("bert") }.read().unwrap();
    let plain = tiny("bert").read().unwrap();
    let same = |m: &Model, text: &str, role, by: &str| {
        cosine(&m.embed(text, role).unwrap().unwrap(), &plain.embed(by, Role::Passage).unwrap().unwrap()) > 0.99999
    };
    assert!(same(&model, "moon", Role::Question, "star moon") && same(&model, "moon", Role::Passage, "bread moon"));
    let told = tiny("bert").read().unwrap().with_prompts("sky ", "lune ");
    assert!(same(&told, "moon", Role::Question, "lune moon") && same(&told, "moon", Role::Passage, "sky moon"));
}

#[test]
fn many_texts_come_back_in_their_order_or_are_stopped() {
    let model = tiny("modernbert").read().unwrap();
    let texts: Vec<String> = (0..50).map(|i| "bread star ".repeat(i % 7) + &"moon ".repeat(i + 1)).collect();
    let all = model.embed_all(&texts, &|| true).unwrap();
    for (text, one) in texts.iter().zip(all) {
        assert_eq!(one.unwrap(), model.embed(text, Role::Passage).unwrap());
    }
    let left = std::sync::atomic::AtomicUsize::new(0);
    let go = || left.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 9;
    assert!(model.embed_all(&texts, &go).is_none());
    assert_eq!(model.embed_all(&[], &|| true).map(|v| v.len()), Some(0));
}

/// Whatever a model's files hold, reading and using them is an error at worst.
#[test]
fn a_spoilt_model_never_panics() {
    let use_it = |k: Kept| {
        if let Ok(model) = k.read() {
            let _ = model.embed("Bread and water in the sky", Role::Passage);
        }
    };
    let huge = [0u64, 1, 3, 1 << 20, 1 << 40, u64::MAX];
    for kind in KINDS {
        let whole = tiny(kind);
        for key in [
            "hidden_size",
            "num_hidden_layers",
            "num_attention_heads",
            "max_position_embeddings",
            "pad_token_id",
            "global_attn_every_n_layers",
            "local_attention",
        ] {
            huge.iter().for_each(|n| use_it(whole.with(key, (*n).into())));
        }
        use_it(whole.with("global_rope_theta", 0.0.into()));
        // Another model's words, weights cut short, and a byte changed here and there.
        use_it(Kept { tokenizer: tiny("xlm-roberta").tokenizer, ..whole.clone() });
        for part in 0..40 {
            let at = whole.weights.len() * part / 40;
            use_it(Kept { weights: whole.weights[..at].to_vec(), ..whole.clone() });
        }
        for at in (0..whole.weights.len().min(6000)).step_by(11) {
            let mut weights = whole.weights.clone();
            weights[at] ^= 0x15;
            use_it(Kept { weights, ..whole.clone() });
        }
        for at in (0..whole.tokenizer.len()).step_by(37) {
            let mut tokenizer = whole.tokenizer.clone();
            tokenizer[at] ^= 0x03;
            use_it(Kept { tokenizer, ..whole.clone() });
        }
    }
}

/// Found by the tests on Windows, whose files had other line ends: the library stops there.
#[test]
fn a_tokenizer_that_contradicts_itself_is_an_error() {
    let whole = tiny("xlm-roberta");
    let mut said: serde_json::Value = serde_json::from_slice(&whole.tokenizer).unwrap();
    let marks = said["post_processor"]["special_tokens"].as_object_mut().expect("a template");
    marks.clear();
    let k = Kept { tokenizer: serde_json::to_vec(&said).unwrap(), ..whole };
    assert!(k.read().is_err_and(|e| e.to_string().contains("tokenizer.json")));
}

/// What this process holds in memory now, and held at most, in MB (Linux).
fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let of = |key: &str| {
        let line = status.lines().find_map(|l| l.strip_prefix(key));
        line.and_then(|l| l.trim_start_matches(':').trim().split(' ').next()?.parse::<u64>().ok()).unwrap_or(0) / 1000
    };
    format!("{} MB in memory, {} at most", of("VmRSS"), of("VmHWM"))
}

/// Whole models, each in a folder of `PYRITE_EMBED_MODELS` with its `expected.json`; and their speed.
#[test]
#[ignore]
fn real() {
    let folder = PathBuf::from(std::env::var("PYRITE_EMBED_MODELS").unwrap());
    for one in std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()) {
        let start = std::time::Instant::now();
        let model = Kept::of(&one).read().unwrap();
        println!("{} read in {:.2?}, {} numbers", one.display(), start.elapsed(), model.dimensions());
        println!("  {}", memory());
        println!("  worst cosine with the reference: {}", worst(&one));
        let texts = vec!["Le pain au levain demande de la farine, de l'eau et du temps. ".repeat(8); 512];
        let start = std::time::Instant::now();
        model.embed_all(&texts, &|| true).unwrap();
        println!("  {:.0} notes a second, several at once", 512.0 / start.elapsed().as_secs_f64());
        println!("  {}", memory());
        let start = std::time::Instant::now();
        texts.iter().take(32).for_each(|t| drop(model.embed(t, Role::Passage)));
        println!("  {:.0} on one after the other", 32.0 / start.elapsed().as_secs_f64());
        drop(model);
        println!("  {} once it is gone", memory());
    }
}
