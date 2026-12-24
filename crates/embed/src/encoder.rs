//! A model that reads each word among the others: a stack of layers, where each piece looks at every other
//! (*attention*) then goes through a small network of its own.
//!
//! Two families, told apart by `config.json`. BERT's (with RoBERTa's and XLM-RoBERTa's, which only count places
//! otherwise): a place is a vector added to the word's, and a layer's sums are levelled after it. ModernBERT's: a
//! place is a turn given to the pieces' vectors, most layers look only some pieces around, and a layer levels
//! what it is given.
//!
//! One text at a time: texts of several lengths read together must be filled up with nothing, and that
//! nothing hidden from each layer. The cores are given a text each instead (`Model::embed_all`).

use candle_core::safetensors::SliceSafetensors;
use candle_core::{D, DType, Device, Tensor};
use candle_nn::{LayerNorm, Linear, Module, ops, rotary_emb};
use serde::Deserialize;

use crate::Error;
use crate::model::Pooling;

/// Most layers taken: the biggest models of these families have some forty.
const MAX_LAYERS: usize = 128;

/// What `config.json` says.
#[derive(Debug, Deserialize)]
pub struct Shape {
    #[serde(default)]
    model_type: String,
    hidden_size: usize,
    num_hidden_layers: usize,
    num_attention_heads: usize,
    max_position_embeddings: usize,
    #[serde(default)]
    pad_token_id: Option<usize>,
    // (Two names for one thing, and files that hold both: no serde alias.)
    #[serde(default)]
    layer_norm_eps: Option<f64>,
    #[serde(default)]
    norm_eps: Option<f64>,
    #[serde(default)]
    hidden_act: Option<String>,
    #[serde(default)]
    hidden_activation: Option<String>,
    #[serde(default)]
    position_embedding_type: Option<String>,
    // ModernBERT's.
    #[serde(default)]
    global_attn_every_n_layers: Option<usize>,
    #[serde(default)]
    global_rope_theta: Option<f64>,
    #[serde(default)]
    local_rope_theta: Option<f64>,
    #[serde(default)]
    local_attention: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
enum Act {
    Gelu,
    GeluNearly,
    Silu,
    Relu,
}

impl Act {
    fn named(name: Option<&str>) -> Result<Act, Error> {
        match name.unwrap_or("gelu") {
            "gelu" => Ok(Act::Gelu),
            "gelu_new" | "gelu_pytorch_tanh" | "gelu_approximate" => Ok(Act::GeluNearly),
            "silu" | "swish" => Ok(Act::Silu),
            "relu" => Ok(Act::Relu),
            other => {
                Err(Error::Unknown(format!("the model bends its numbers in a way that isn't known here: {other}")))
            }
        }
    }

    fn of(self, x: &Tensor) -> candle_core::Result<Tensor> {
        match self {
            Act::Gelu => x.gelu_erf(),
            Act::GeluNearly => x.gelu(),
            Act::Silu => x.silu(),
            Act::Relu => x.relu(),
        }
    }
}

/// The turns of ModernBERT's places, for the longest text.
struct Turns {
    cos: Tensor,
    sin: Tensor,
}

enum Family {
    Bert {
        /// A vector for each place, from the first a text has.
        places: Tensor,
        norm: LayerNorm,
        layers: Vec<BertLayer>,
    },
    Modern {
        norm: LayerNorm,
        layers: Vec<ModernLayer>,
        last: LayerNorm,
        /// Those of the layers that look everywhere, and of those that look around.
        turns: (Turns, Turns),
        /// How far those look.
        around: usize,
    },
}

struct BertLayer {
    query: Linear,
    key: Linear,
    value: Linear,
    out: Linear,
    out_norm: LayerNorm,
    wide: Linear,
    narrow: Linear,
    narrow_norm: LayerNorm,
}

struct ModernLayer {
    norm: Option<LayerNorm>,
    three: Linear,
    out: Linear,
    mlp_norm: LayerNorm,
    wide: Linear,
    narrow: Linear,
    looks_around: bool,
}

/// The model.
pub struct Encoder {
    /// A vector for each piece, as the file writes it: most of the model's weight, of which a text reads a few rows.
    words: Tensor,
    size: usize,
    heads: usize,
    longest: usize,
    act: Act,
    pooling: Pooling,
    family: Family,
}

/// The file, read by names; some tools put the model's own before them all.
struct Reader<'a> {
    file: &'a SliceSafetensors<'a>,
    names: Vec<String>,
    before: String,
    eps: f64,
}

impl<'a> Reader<'a> {
    /// `words`: the name of the pieces' vectors, which are `size` long: checked before that size is used for anything.
    fn new(file: &'a SliceSafetensors<'a>, words: &str, size: usize, eps: f64) -> Result<Reader<'a>, Error> {
        let names: Vec<String> = file.tensors().into_iter().map(|(n, _)| n).collect();
        let before = names.iter().find_map(|n| n.strip_suffix(words)).map(String::from);
        let why = || format!("it has no `{words}`");
        let before = before.ok_or_else(|| Error::File { file: "model.safetensors", why: why() })?;
        if file.get(&format!("{before}{words}"))?.shape().get(1) != Some(&size) {
            return Err(Error::File { file: "config.json", why: "its sizes aren't those of the model".into() });
        }
        Ok(Reader { file, names, before, eps })
    }

    fn raw(&self, name: &str) -> candle_core::Result<Tensor> {
        self.file.load(&format!("{}{name}", self.before), &Device::Cpu)
    }

    fn get(&self, name: &str) -> candle_core::Result<Tensor> {
        self.raw(name)?.to_dtype(DType::F32)
    }

    fn maybe(&self, name: &str) -> candle_core::Result<Option<Tensor>> {
        let whole = format!("{}{name}", self.before);
        self.names.contains(&whole).then(|| self.get(name)).transpose()
    }

    fn linear(&self, name: &str) -> candle_core::Result<Linear> {
        Ok(Linear::new(self.get(&format!("{name}.weight"))?, self.maybe(&format!("{name}.bias"))?))
    }

    fn norm(&self, name: &str) -> candle_core::Result<LayerNorm> {
        let weight = self.get(&format!("{name}.weight"))?;
        Ok(match self.maybe(&format!("{name}.bias"))? {
            Some(bias) => LayerNorm::new(weight, bias, self.eps),
            None => LayerNorm::new_no_bias(weight, self.eps),
        })
    }
}

impl Shape {
    fn act(&self) -> Result<Act, Error> {
        Act::named(self.hidden_activation.as_deref().or(self.hidden_act.as_deref()))
    }

    /// Whether a model of this shape can be run.
    pub(crate) fn check(&self) -> Result<(), Error> {
        let (size, heads) = (self.hidden_size, self.num_attention_heads);
        let is_even = heads > 0 && size > 0 && size.is_multiple_of(heads) && (size / heads).is_multiple_of(2);
        if !is_even || self.num_hidden_layers > MAX_LAYERS {
            return Err(Error::File { file: "config.json", why: "its sizes don't agree".into() });
        }
        if self.position_embedding_type.as_deref().is_some_and(|t| !["absolute", "sans_pos"].contains(&t)) {
            return Err(Error::Unknown("the model counts places in a way that isn't known here".into()));
        }
        self.act()?;
        match self.model_type.as_str() {
            "bert" | "roberta" | "xlm-roberta" | "camembert" | "modernbert" => Ok(()),
            other => Err(Error::Unknown(format!(
                "a model of the kind `{other}` can't be run here (BERT, RoBERTa, XLM-RoBERTa, ModernBERT and Model2Vec can)"
            ))),
        }
    }
}

impl Encoder {
    /// Read the model of this shape.
    pub(crate) fn read(shape: &Shape, file: &SliceSafetensors, pooling: Pooling) -> Result<Encoder, Error> {
        shape.check()?;
        let (size, heads, act) = (shape.hidden_size, shape.num_attention_heads, shape.act()?);
        let (words, family, longest) = match shape.model_type.as_str() {
            "modernbert" => modern(shape, file)?,
            "bert" => bert(shape, file, 0)?,
            // RoBERTa's places are counted from the one after « nothing »'s.
            _ => bert(shape, file, shape.pad_token_id.unwrap_or(1).saturating_add(1))?,
        };
        Ok(Encoder { words, size, heads, longest, act, pooling, family })
    }

    /// How many numbers a vector has.
    pub fn dimensions(&self) -> usize {
        self.size
    }

    /// The most pieces a text may have.
    pub fn longest(&self) -> usize {
        self.longest
    }

    /// The vector of a text cut in these pieces, of any length.
    pub fn embed(&self, pieces: &[u32]) -> Result<Vec<f32>, Error> {
        let which = Tensor::from_slice(pieces, pieces.len(), &Device::Cpu)?;
        let words = self.words.index_select(&which, 0)?.to_dtype(DType::F32)?;
        let read = match &self.family {
            Family::Bert { places, norm, layers } => {
                let x = norm.forward(&(words + places.narrow(0, 0, pieces.len())?)?)?;
                layers.iter().try_fold(x, |x, layer| self.bert_layer(layer, &x))?
            }
            Family::Modern { norm, layers, last, turns, around } => {
                let near = only_around(pieces.len(), *around)?;
                let layer = |x: Tensor, layer: &ModernLayer| {
                    let (turns, hidden) = if layer.looks_around { (&turns.1, near.as_ref()) } else { (&turns.0, None) };
                    self.modern_layer(layer, &x, turns, hidden)
                };
                last.forward(&layers.iter().try_fold(norm.forward(&words)?, layer)?)?
            }
        };
        let one = match self.pooling {
            Pooling::First => read.get(0)?,
            Pooling::Mean => read.mean(0)?,
        };
        Ok(one.to_vec1()?)
    }

    /// `n` pieces' vectors, dealt out to the heads: (heads, n, size of a head).
    fn dealt(&self, x: &Tensor) -> candle_core::Result<Tensor> {
        x.reshape((x.dim(0)?, self.heads, self.size / self.heads))?.transpose(0, 1)?.contiguous()
    }

    /// What each piece takes from the others; `hidden`: from which it takes nothing.
    fn look(&self, q: &Tensor, k: &Tensor, v: &Tensor, hidden: Option<&Tensor>) -> candle_core::Result<Tensor> {
        let scale = ((self.size / self.heads) as f64).powf(-0.5);
        let mut near = (q.matmul(&k.transpose(D::Minus2, D::Minus1)?.contiguous()?)? * scale)?;
        if let Some(hidden) = hidden {
            near = near.broadcast_add(hidden)?;
        }
        let taken = ops::softmax_last_dim(&near)?.matmul(v)?;
        taken.transpose(0, 1)?.contiguous()?.reshape(((), self.size))
    }

    fn bert_layer(&self, layer: &BertLayer, x: &Tensor) -> candle_core::Result<Tensor> {
        let of = |l: &Linear| self.dealt(&l.forward(x)?);
        let taken = layer.out.forward(&self.look(&of(&layer.query)?, &of(&layer.key)?, &of(&layer.value)?, None)?)?;
        let x = layer.out_norm.forward(&(taken + x)?)?;
        let thought = layer.narrow.forward(&self.act.of(&layer.wide.forward(&x)?)?)?;
        layer.narrow_norm.forward(&(thought + x)?)
    }

    fn modern_layer(
        &self,
        layer: &ModernLayer,
        x: &Tensor,
        turns: &Turns,
        hidden: Option<&Tensor>,
    ) -> candle_core::Result<Tensor> {
        // (The first layer is given what is level already.)
        let level = layer.norm.as_ref().map_or_else(|| Ok(x.clone()), |n| n.forward(x))?;
        let three = layer.three.forward(&level)?;
        let part = |i: usize| self.dealt(&three.narrow(1, i * self.size, self.size)?);
        let turned = |t: &Tensor| rotary_emb::rope(&t.unsqueeze(0)?, &turns.cos, &turns.sin)?.squeeze(0);
        let taken = self.look(&turned(&part(0)?)?, &turned(&part(1)?)?, &part(2)?, hidden)?;
        let x = (layer.out.forward(&taken)? + x)?;
        let wide = layer.wide.forward(&layer.mlp_norm.forward(&x)?)?;
        let half = wide.dim(1)? / 2;
        let gate = self.act.of(&wide.narrow(1, 0, half)?)?;
        x + layer.narrow.forward(&(gate * wide.narrow(1, half, half)?)?)?
    }
}

type Read = (Tensor, Family, usize);

fn bert(shape: &Shape, file: &SliceSafetensors, first: usize) -> Result<Read, Error> {
    let r = Reader::new(
        file,
        "embeddings.word_embeddings.weight",
        shape.hidden_size,
        shape.layer_norm_eps.unwrap_or(1e-12),
    )?;
    let layer = |i: usize| -> candle_core::Result<BertLayer> {
        let at = |name: &str| format!("encoder.layer.{i}.{name}");
        Ok(BertLayer {
            query: r.linear(&at("attention.self.query"))?,
            key: r.linear(&at("attention.self.key"))?,
            value: r.linear(&at("attention.self.value"))?,
            out: r.linear(&at("attention.output.dense"))?,
            out_norm: r.norm(&at("attention.output.LayerNorm"))?,
            wide: r.linear(&at("intermediate.dense"))?,
            narrow: r.linear(&at("output.dense"))?,
            narrow_norm: r.norm(&at("output.LayerNorm"))?,
        })
    };
    let layers = (0..shape.num_hidden_layers).map(layer).collect::<candle_core::Result<Vec<_>>>()?;
    let mut places = r.get("embeddings.position_embeddings.weight")?;
    let longest = places.dim(0)?.min(shape.max_position_embeddings).saturating_sub(first);
    places = places.narrow(0, first, longest)?;
    // Every text is of the first kind (they tell a question from its answer in models of other uses).
    if let Some(kinds) = r.maybe("embeddings.token_type_embeddings.weight")? {
        places = places.broadcast_add(&kinds.get(0)?)?;
    }
    let family = Family::Bert { places, norm: r.norm("embeddings.LayerNorm")?, layers };
    Ok((r.raw("embeddings.word_embeddings.weight")?, family, longest))
}

fn modern(shape: &Shape, file: &SliceSafetensors) -> Result<Read, Error> {
    let r = Reader::new(
        file,
        "embeddings.tok_embeddings.weight",
        shape.hidden_size,
        shape.norm_eps.or(shape.layer_norm_eps).unwrap_or(1e-5),
    )?;
    let every = shape.global_attn_every_n_layers.unwrap_or(3).max(1);
    let layer = |i: usize| -> candle_core::Result<ModernLayer> {
        let at = |name: &str| format!("layers.{i}.{name}");
        let is_level = r.names.contains(&format!("{}{}", r.before, at("attn_norm.weight")));
        Ok(ModernLayer {
            norm: is_level.then(|| r.norm(&at("attn_norm"))).transpose()?,
            three: r.linear(&at("attn.Wqkv"))?,
            out: r.linear(&at("attn.Wo"))?,
            mlp_norm: r.norm(&at("mlp_norm"))?,
            wide: r.linear(&at("mlp.Wi"))?,
            narrow: r.linear(&at("mlp.Wo"))?,
            looks_around: !i.is_multiple_of(every),
        })
    };
    let layers = (0..shape.num_hidden_layers).map(layer).collect::<candle_core::Result<Vec<_>>>()?;
    let longest = shape.max_position_embeddings.min(crate::model::WINDOW);
    let of = |theta: Option<f64>, or: f64| {
        turns(shape.hidden_size / shape.num_attention_heads, theta.unwrap_or(or), longest)
    };
    let family = Family::Modern {
        norm: r.norm("embeddings.norm")?,
        layers,
        last: r.norm("final_norm")?,
        turns: (of(shape.global_rope_theta, 160_000.0)?, of(shape.local_rope_theta, 10_000.0)?),
        around: shape.local_attention.unwrap_or(128) / 2,
    };
    Ok((r.raw("embeddings.tok_embeddings.weight")?, family, longest))
}

fn turns(size: usize, theta: f64, longest: usize) -> candle_core::Result<Turns> {
    let speeds: Vec<f32> = (0..size).step_by(2).map(|i| theta.powf(-(i as f64) / size as f64) as f32).collect();
    let angles: Vec<f32> = (0..longest).flat_map(|at| speeds.iter().map(move |s| at as f32 * s)).collect();
    let angles = Tensor::from_vec(angles, (longest, speeds.len()), &Device::Cpu)?;
    Ok(Turns { cos: angles.cos()?, sin: angles.sin()? })
}

/// What a layer that looks around doesn't see: minus infinity where it sees nothing; `None` for a text short enough
/// to be seen whole.
fn only_around(count: usize, around: usize) -> candle_core::Result<Option<Tensor>> {
    if count <= around + 1 {
        return Ok(None);
    }
    let seen = |i: usize| (0..count).map(move |j| if i.abs_diff(j) > around { f32::NEG_INFINITY } else { 0.0 });
    let all: Vec<f32> = (0..count).flat_map(seen).collect();
    Tensor::from_vec(all, (count, count), &Device::Cpu).map(Some)
}
