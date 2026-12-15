//! A `.base` file Pyrite rewrites (a view's setting changed) keeps everything else it held:
//! written back untouched, it reads as the same YAML (keys' order aside).
#![no_main]
use libfuzzer_sys::fuzz_target;
use pyrite_engine::bases::base::Base;
use pyrite_formats::yaml::{self, Yaml};

/// Maps' keys sorted, so that order alone isn't a difference.
fn sorted(y: Yaml) -> Yaml {
    match y {
        Yaml::Map(m) => {
            let mut m: Vec<(String, Yaml)> = m.into_iter().map(|(k, v)| (k, sorted(v))).collect();
            m.sort_by(|a, b| a.0.cmp(&b.0));
            Yaml::Map(m)
        }
        Yaml::List(l) => Yaml::List(l.into_iter().map(sorted).collect()),
        other => other,
    }
}

/// A filter as Pyrite writes it: `and`, `or` and `not` hold lists (`and: x` is `and: [x]`).
fn filter(y: Yaml) -> Yaml {
    match y {
        Yaml::Map(m) => Yaml::Map(
            m.into_iter()
                .map(|(k, v)| {
                    let v = if matches!(k.as_str(), "and" | "or" | "not") {
                        match v {
                            Yaml::Null => Yaml::List(Vec::new()),
                            Yaml::List(l) => Yaml::List(l.into_iter().map(filter).collect()),
                            other => Yaml::List(vec![filter(other)]),
                        }
                    } else {
                        v
                    };
                    (k, v)
                })
                .collect(),
        ),
        other => other,
    }
}

/// Filters in the base and in its views, as Pyrite writes them.
fn filters(m: Vec<(String, Yaml)>) -> Vec<(String, Yaml)> {
    m.into_iter()
        .map(|(k, v)| match k.as_str() {
            "filters" => (k, filter(v)),
            "views" => {
                let views = v.as_list().iter().map(|view| Yaml::Map(filters(view.as_map().to_vec()))).collect();
                (k, if matches!(v, Yaml::List(_)) { Yaml::List(views) } else { v })
            }
            _ => (k, v),
        })
        .collect()
}

fuzz_target!(|text: &str| {
    let Ok(base) = Base::parse(text) else { return };
    let Ok(before) = yaml::parse(text) else { return };
    let written = base.to_text();
    let after = yaml::parse(&written).expect("Pyrite reads what it writes");
    let Yaml::Map(before) = before else { return };
    let Yaml::Map(after) = after else { panic!("written as:\n{written}") };
    // A base without views gets a table: no loss.
    let viewless = !before.iter().any(|(k, v)| k == "views" && !v.as_list().is_empty());
    let keep = |m: Vec<(String, Yaml)>| -> Yaml {
        // A known key with nothing in it (`filters:`) is no key.
        let empty = |k: &str, v: &Yaml| {
            matches!(k, "filters" | "formulas" | "properties" | "summaries")
                && v.as_text().is_none()
                && v.as_map().is_empty()
                && v.as_list().is_empty()
        };
        Yaml::Map(filters(m.into_iter().filter(|(k, v)| !(viewless && k == "views") && !empty(k, v)).collect()))
    };
    assert_eq!(sorted(keep(after)), sorted(keep(before)), "written as:\n{written}");
});
