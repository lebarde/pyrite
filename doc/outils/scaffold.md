# Outil `scaffold` : générer un projet à partir des templates

`scaffold` lit tous les fichiers Markdown de [`../templates/`](../templates/), y repère les blocs
de fichiers balisés et écrit le projet complet dans un dossier cible, en remplaçant les
variables (`{{app}}`, `{{App}}`…). C'est un programme Rust **sans aucune dépendance** (std
seulement), qui applique lui-même la méthode : il ne panique jamais, traite ses entrées comme
hostiles (chemins absolus et `..` refusés), et n'écrit rien tant que tout n'a pas été validé.

## Compiler l'outil (une seule fois)

Le code est dans le bloc ci-dessous. Copiez-le dans un fichier `scaffold.rs`, puis :

```sh
rustc --edition 2021 -O scaffold.rs -o scaffold
```

Ou, sans copier à la main (la ligne `awk` extrait le bloc Rust de la section « Le code ») :

```sh
awk '/^## Le code/{s=1} s&&/^````rust/{f=1;next} f&&/^````$/{exit} f' outils/scaffold.md > /tmp/scaffold.rs
rustc --edition 2021 -O /tmp/scaffold.rs -o /tmp/scaffold
```

## Utilisation

```sh
/tmp/scaffold <dossier-templates> <dossier-sortie> --app <nom> [--name <Nom affiché>] \
    [--target "<Logiciel de référence>"] [--with-optional] [--force] [--dry-run]

# Exemple : un tableur "SheetCraft" qui vise la parité avec un tableur de référence
/tmp/scaffold methode/templates ~/dev/sheetcraft --app sheetcraft --name SheetCraft \
    --target "Reference Spreadsheet 16"
cd ~/dev/sheetcraft && git init && cargo xtask ci
```

| Option | Rôle |
|---|---|
| `--app` | Préfixe des crates et des binaires : minuscules et chiffres, commence par une lettre, 2 à 31 caractères (`sheetcraft`). Sert aussi d'identifiant Rust (`sheetcraft_engine`). |
| `--name` | Nom affiché (`SheetCraft`). Par défaut : `--app` avec une majuscule. |
| `--target` | Le logiciel dont on vise la parité (`Reference Spreadsheet 16`). Par défaut : `the target application`. |
| `--with-optional` | Inclut aussi les templates sous un dossier `optional/` (l'interface egui, plus lourde à compiler). |
| `--force` | Autorise l'écrasement de fichiers existants. Sans lui, un seul fichier existant arrête tout, avant toute écriture. |
| `--dry-run` | Affiche la liste des fichiers sans rien écrire. |

## Variables remplacées

| Variable | Exemple | Usage |
|---|---|---|
| `{{app}}` | `sheetcraft` | noms de crates, binaires, dossiers de configuration |
| `{{App}}` | `SheetCraft` | textes affichés, titres des documents |
| `{{APP}}` | `SHEETCRAFT` | variables d'environnement (`SHEETCRAFT_PROFILE_DIR`) |
| `{{target}}` | `Reference Spreadsheet 16` | le logiciel de référence dans les docs de parité |
| `{{date}}` | `2026-10-17` | lignes de statut des docs (date UTC du jour) |

Les variables sont remplacées dans le contenu **et** dans les chemins
(`apps/{{app}}-cli/src/main.rs` devient `apps/sheetcraft-cli/src/main.rs`). Les autres `{{…}}`
(par exemple `${{ matrix.os }}` dans GitHub Actions ou `{{` dans un `format!`) ne sont pas
touchés. Pour que le code généré reste valide, `--name` et `--target` ne peuvent contenir ni
guillemets, ni barres obliques inverses, ni accolades, ni retours à la ligne.

Les templates sont formatés pour un nom de 7 lettres (la largeur de `{{app}}`) : lancez
`cargo fmt --all` juste après la génération, rustfmt réajuste les lignes à votre nom.

## Format d'un template

Dans n'importe quel fichier `.md` de `templates/`, un fichier à générer s'écrit ainsi :

`````markdown
<!-- file: crates/engine/src/lib.rs -->
````rust
//! contenu du fichier…
````
`````

- La ligne `<!-- file: chemin -->` donne le chemin relatif au projet.
- La ligne suivante non vide ouvre une clôture d'au moins trois accents graves ; on utilise
  **quatre** accents graves pour pouvoir mettre des blocs ```` ``` ```` à l'intérieur (les
  templates de docs Markdown en contiennent).
- Le bloc se ferme sur une ligne qui contient exactement la même clôture.
- Un même chemin ne peut apparaître qu'une fois dans l'ensemble des templates.

## Le code

````rust
//! scaffold: generate a project from the Forge method's Markdown templates.
//!
//! Every `<!-- file: relative/path -->` marker followed by a fenced block becomes a file.
//! std only; never panics; validates everything before writing anything.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = "usage: scaffold <templates-dir> <out-dir> --app <name> [--name <Display>] \
[--target <reference app>] [--with-optional] [--force] [--dry-run]";

/// Upper bound on one template file and on the whole set (hostile input: cap allocations).
const MAX_TEMPLATE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FILES: usize = 10_000;

struct Opts {
    templates: PathBuf,
    out: PathBuf,
    vars: Vec<(&'static str, String)>,
    with_optional: bool,
    force: bool,
    dry_run: bool,
}

struct Generated {
    path: PathBuf,
    content: String,
    origin: String,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args).and_then(|o| run(&o)) {
        Ok(n) => {
            println!("scaffold: {n} file(s) done");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("scaffold: error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    let mut positional = Vec::new();
    let mut app = None;
    let mut name = None;
    let mut target = None;
    let (mut with_optional, mut force, mut dry_run) = (false, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--app" => app = Some(it.next().ok_or("--app needs a value")?.clone()),
            "--name" => name = Some(it.next().ok_or("--name needs a value")?.clone()),
            "--target" => target = Some(it.next().ok_or("--target needs a value")?.clone()),
            "--with-optional" => with_optional = true,
            "--force" => force = true,
            "--dry-run" => dry_run = true,
            "-h" | "--help" => return Err(USAGE.to_string()),
            s if s.starts_with("--") => return Err(format!("unknown option `{s}`\n{USAGE}")),
            s => positional.push(s.to_string()),
        }
    }
    let [templates, out] = positional.as_slice() else {
        return Err(format!("expected <templates-dir> <out-dir>\n{USAGE}"));
    };
    let app = app.ok_or_else(|| format!("--app is required\n{USAGE}"))?;
    validate_app(&app)?;
    let display = name.unwrap_or_else(|| capitalize(&app));
    if display.contains(['\n', '\r', '"', '\\', '{', '}']) {
        return Err("--name must not contain quotes, backslashes, braces or line breaks".into());
    }
    let target = target.unwrap_or_else(|| "the target application".to_string());
    if target.contains(['\n', '\r', '"', '\\', '{', '}']) {
        return Err("--target must not contain quotes, backslashes, braces or line breaks".into());
    }
    let vars = vec![
        ("{{app}}", app.clone()),
        ("{{App}}", display),
        ("{{APP}}", app.to_ascii_uppercase()),
        ("{{target}}", target),
        ("{{date}}", today_utc()),
    ];
    Ok(Opts { templates: PathBuf::from(templates), out: PathBuf::from(out), vars, with_optional, force, dry_run })
}

fn validate_app(app: &str) -> Result<(), String> {
    let ok_len = (2..=31).contains(&app.len());
    let ok_first = app.chars().next().is_some_and(|c| c.is_ascii_lowercase());
    let ok_rest = app.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if ok_len && ok_first && ok_rest {
        Ok(())
    } else {
        Err(format!("--app `{app}`: use 2-31 lowercase letters and digits, starting with a letter"))
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn run(o: &Opts) -> Result<usize, String> {
    let mut sources = Vec::new();
    collect_md(&o.templates, o.with_optional, &mut sources, 0)?;
    sources.sort();
    if sources.is_empty() {
        return Err(format!("no .md template under {}", o.templates.display()));
    }
    let mut files: BTreeMap<PathBuf, Generated> = BTreeMap::new();
    for src in &sources {
        let meta = fs::metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
        if meta.len() > MAX_TEMPLATE_BYTES {
            return Err(format!("{}: larger than {MAX_TEMPLATE_BYTES} bytes", src.display()));
        }
        let text = fs::read_to_string(src).map_err(|e| format!("{}: {e}", src.display()))?;
        for (rel, body) in extract(&text).map_err(|e| format!("{}: {e}", src.display()))? {
            // Paths carry variables too (`apps/{{app}}-cli/…`).
            let rel = safe_relative(&substitute(&rel, &o.vars)).map_err(|e| format!("{}: {e}", src.display()))?;
            let origin = src.display().to_string();
            if let Some(prev) = files.get(&rel) {
                return Err(format!("{} is defined twice: in {} and {origin}", rel.display(), prev.origin));
            }
            if files.len() >= MAX_FILES {
                return Err(format!("more than {MAX_FILES} files"));
            }
            files.insert(rel.clone(), Generated { path: rel, content: substitute(&body, &o.vars), origin });
        }
    }
    // Validate everything before writing anything.
    if !o.force {
        let existing: Vec<String> =
            files.values().filter(|g| o.out.join(&g.path).exists()).map(|g| g.path.display().to_string()).collect();
        if !existing.is_empty() {
            return Err(format!("{} file(s) already exist (use --force):\n  {}", existing.len(), existing.join("\n  ")));
        }
    }
    for g in files.values() {
        let dest = o.out.join(&g.path);
        if o.dry_run {
            println!("would write {}", dest.display());
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(&dest, &g.content).map_err(|e| format!("{}: {e}", dest.display()))?;
        println!("wrote {}", dest.display());
    }
    Ok(files.len())
}

/// Every `.md` file below `dir`; `optional/` folders only with `--with-optional`.
fn collect_md(dir: &Path, with_optional: bool, out: &mut Vec<PathBuf>, depth: usize) -> Result<(), String> {
    if depth > 16 {
        return Err(format!("{}: folders nested too deep", dir.display()));
    }
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| format!("{}: {e}", path.display()))?;
        if kind.is_dir() {
            if path.file_name().is_some_and(|n| n == "optional") && !with_optional {
                continue;
            }
            collect_md(&path, with_optional, out, depth + 1)?;
        } else if kind.is_file() && path.extension().is_some_and(|e| e == "md") {
            out.push(path);
        }
    }
    Ok(())
}

/// `(relative path, content)` for every marked block of a template.
fn extract(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let mut lines = text.lines().enumerate().peekable();
    while let Some((n, line)) = lines.next() {
        let Some(path) = marker(line) else { continue };
        // The next non-empty line opens the fence.
        let fence = loop {
            match lines.next() {
                Some((_, l)) if l.trim().is_empty() => continue,
                Some((m, l)) => {
                    let ticks = l.chars().take_while(|c| *c == '`').count();
                    if ticks < 3 {
                        return Err(format!("line {}: `{path}` must be followed by a ``` fence", m + 1));
                    }
                    break "`".repeat(ticks);
                }
                None => return Err(format!("line {}: `{path}` has no fenced block", n + 1)),
            }
        };
        let mut body = String::new();
        let mut closed = false;
        for (_, l) in lines.by_ref() {
            if l.trim_end() == fence {
                closed = true;
                break;
            }
            body.push_str(l);
            body.push('\n');
        }
        if !closed {
            return Err(format!("line {}: the block of `{path}` is never closed with {fence}", n + 1));
        }
        out.push((path, body));
    }
    Ok(out)
}

fn marker(line: &str) -> Option<String> {
    let inner = line.trim().strip_prefix("<!-- file:")?.strip_suffix("-->")?.trim();
    if inner.is_empty() { None } else { Some(inner.to_string()) }
}

/// Hostile paths: no absolute paths, no `..`, no prefixes (`C:`), nothing empty.
fn safe_relative(p: &str) -> Result<PathBuf, String> {
    let path = Path::new(p);
    if p.contains('\\') {
        return Err(format!("`{p}`: use / in template paths"));
    }
    let mut clean = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Normal(s) => clean.push(s),
            Component::CurDir => {}
            _ => return Err(format!("`{p}`: only relative paths without `..` are allowed")),
        }
    }
    if clean.as_os_str().is_empty() { Err(format!("`{p}`: empty path")) } else { Ok(clean) }
}

fn substitute(body: &str, vars: &[(&'static str, String)]) -> String {
    vars.iter().fold(body.to_string(), |acc, (k, v)| acc.replace(k, v))
}

/// Today's UTC date as YYYY-MM-DD (civil-from-days, H. Hinnant), without any dependency.
fn today_utc() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let z = i64::try_from(secs / 86_400).unwrap_or(0) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_blocks_with_nested_fences() {
        let t = "intro\n<!-- file: docs/a.md -->\n````markdown\n# A\n```sh\nls\n```\n````\n";
        let got = extract(t).unwrap_or_default();
        assert_eq!(got, vec![("docs/a.md".to_string(), "# A\n```sh\nls\n```\n".to_string())]);
    }

    #[test]
    fn refuses_hostile_paths() {
        assert!(safe_relative("../etc/passwd").is_err());
        assert!(safe_relative("/etc/passwd").is_err());
        assert!(safe_relative("a/../../b").is_err());
        assert!(safe_relative("crates/x/src/lib.rs").is_ok());
    }

    #[test]
    fn unclosed_block_is_an_error() {
        assert!(extract("<!-- file: a.rs -->\n````rust\nfn main() {}\n").is_err());
    }

    #[test]
    fn app_names() {
        assert!(validate_app("sheetcraft").is_ok());
        assert!(validate_app("Sheet").is_err());
        assert!(validate_app("sheet-craft").is_err());
        assert!(validate_app("1sheet").is_err());
    }
}
````

Les tests de l'outil se lancent avec `rustc --edition 2021 --test /tmp/scaffold.rs -o /tmp/scaffold-tests && /tmp/scaffold-tests`.
