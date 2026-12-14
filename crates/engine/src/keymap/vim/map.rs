//! Key mappings, as Vim's `:map` makes them: keys typed in a mode stand for others (`nmap j gj`,
//! `imap jk <Esc>`). `:noremap` and its kin give keys that aren't mapped again. Obsidian's Vim
//! users keep theirs in the vault's `.obsidian.vimrc` (read by a community plugin); Pyrite reads
//! the mapping lines of that file when Vim first takes keys in the vault ([`super::press`]).
//!
//! Keys that begin a longer mapping wait for the next key, as Vim does with `notimeout`.

use super::super::Mode;
use super::super::keys::{self, Key};

/// The most mappings kept.
pub(crate) const MAX_MAPS: usize = 500;
/// The most keys a mapping's left side holds.
const MAX_LHS: usize = 20;
/// How deep mappings may expand into mappings (Vim's `maxmapdepth` is 1000).
pub(crate) const MAX_DEPTH: u8 = 50;
/// The biggest `.obsidian.vimrc` read, in bytes.
pub(crate) const MAX_VIMRC: usize = 64 * 1024;

/// The modes a mapping is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum On {
    Normal,
    Visual,
    Insert,
}

impl On {
    /// The mappings' mode for Vim's `mode`; none in replace mode.
    pub(crate) fn of(mode: Mode) -> Option<On> {
        match mode {
            Mode::Normal => Some(On::Normal),
            Mode::Visual | Mode::VisualLine | Mode::VisualBlock => Some(On::Visual),
            Mode::Insert => Some(On::Insert),
            Mode::Replace => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Map {
    on: On,
    lhs: Vec<Key>,
    rhs: Vec<Key>,
    /// The right side is mapped again (`:map`, not `:noremap`).
    again: bool,
}

/// What the keys held stand for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// They begin a longer mapping: wait for the next key.
    Wait,
    /// The first `used` keys are a mapping's: its right side, mapped again or not.
    Use { used: usize, rhs: Vec<Key>, again: bool },
    /// No mapping: the keys are themselves.
    Plain,
}

/// The mappings, and the keys typed that may begin one.
#[derive(Clone, Debug, Default)]
pub(crate) struct Maps {
    list: Vec<Map>,
    pub(crate) held: Vec<Key>,
    /// `let mapleader`: what `<Leader>` stands for (`\` when unset).
    leader: Option<char>,
    /// How deep the mappings being run are.
    pub(crate) depth: u8,
    /// The vault whose `.obsidian.vimrc` was read.
    pub(crate) read_for: Option<std::path::PathBuf>,
}

impl Maps {
    /// Whether any mapping is for `on`.
    pub(crate) fn any(&self, on: On) -> bool {
        self.list.iter().any(|m| m.on == on)
    }

    /// In insert mode, whether `text` typed is for the mappings: keys are held, or `text` is
    /// one character that begins an insert mapping. Other text is typed as it comes.
    pub(crate) fn takes_typed(&self, text: &str) -> bool {
        let mut chars = text.chars();
        let one = match (chars.next(), chars.next()) {
            (Some(c), None) => Some(Key::Char(c)),
            _ => None,
        };
        !self.held.is_empty()
            || one.is_some_and(|k| self.list.iter().any(|m| m.on == On::Insert && m.lhs.first() == Some(&k)))
    }

    /// What `held` stands for in `on`.
    pub(crate) fn find(&self, on: On, held: &[Key]) -> Found {
        let mine = || self.list.iter().filter(move |m| m.on == on);
        if mine().any(|m| m.lhs.len() > held.len() && m.lhs.starts_with(held)) {
            return Found::Wait;
        }
        // The longest mapping the keys begin with (they waited for a longer one in vain).
        let best = mine().filter(|m| held.starts_with(&m.lhs)).max_by_key(|m| m.lhs.len());
        match best {
            Some(m) => Found::Use { used: m.lhs.len(), rhs: m.rhs.clone(), again: m.again },
            None => Found::Plain,
        }
    }

    /// Run the mapping command `name` (`nmap`, `inoremap`, `unmap`, `mapclear`…) with `args`;
    /// `false` when `name` isn't one.
    pub(crate) fn command(&mut self, name: &str, args: &str) -> Result<bool, String> {
        let Some((modes, rest)) = split_name(name) else { return Ok(false) };
        match rest {
            "map" | "noremap" => self.add(modes, args, rest == "map").map(|()| true),
            "unmap" => self.remove(modes, args).map(|()| true),
            _ => {
                self.list.retain(|m| !modes.contains(&m.on));
                Ok(true)
            }
        }
    }

    /// `let mapleader = ","`.
    pub(crate) fn let_(&mut self, args: &str) -> Result<(), String> {
        let (name, value) = args.split_once('=').ok_or("`let` wants `name = value`")?;
        if name.trim() != "mapleader" {
            return Err(format!("only mapleader can be set, not {}", name.trim()));
        }
        let v = value.trim();
        let inner = v
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| v.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .ok_or("the leader is written between quotes")?;
        let inner = if inner.eq_ignore_ascii_case("<space>") { " " } else { inner };
        let mut chars = inner.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => {
                self.leader = Some(c);
                Ok(())
            }
            _ => Err("the leader is one character".into()),
        }
    }

    fn add(&mut self, modes: &[On], args: &str, again: bool) -> Result<(), String> {
        let args = skip_options(args)?;
        let (lhs, rhs) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
        let rhs = rhs.trim();
        if lhs.is_empty() || rhs.is_empty() {
            // `:map` alone lists them in Vim: the window has no place to show them.
            return Ok(());
        }
        let lhs = self.keys(lhs)?;
        if lhs.len() > MAX_LHS {
            return Err(format!("a mapping's keys are at most {MAX_LHS}"));
        }
        let rhs = self.keys(rhs)?;
        for &on in modes {
            self.list.retain(|m| !(m.on == on && m.lhs == lhs));
            if self.list.len() >= MAX_MAPS {
                return Err(format!("at most {MAX_MAPS} mappings"));
            }
            self.list.push(Map { on, lhs: lhs.clone(), rhs: rhs.clone(), again });
        }
        Ok(())
    }

    fn remove(&mut self, modes: &[On], args: &str) -> Result<(), String> {
        let lhs = self.keys(skip_options(args)?.trim())?;
        let before = self.list.len();
        self.list.retain(|m| !(modes.contains(&m.on) && m.lhs == lhs));
        if self.list.len() == before { Err("no such mapping".into()) } else { Ok(()) }
    }

    /// The keys a side of a mapping writes, `<Leader>` the leader.
    fn keys(&self, notation: &str) -> Result<Vec<Key>, String> {
        let leader = match self.leader.unwrap_or('\\') {
            '<' => "<lt>".to_string(),
            ' ' => "<Space>".to_string(),
            c => c.to_string(),
        };
        let mut text = String::with_capacity(notation.len());
        let mut rest = notation;
        while let Some(i) = rest.find('<') {
            let (before, tail) = rest.split_at(i);
            text.push_str(before);
            if let Some(after) =
                tail.get(..8).filter(|t| t.eq_ignore_ascii_case("<leader>")).and_then(|_| tail.get(8..))
            {
                text.push_str(&leader);
                rest = after;
            } else {
                text.push('<');
                rest = tail.get(1..).unwrap_or_default();
            }
        }
        text.push_str(rest);
        keys::parse(&text).map_err(|e| e.to_string())
    }
}

/// A mapping command's modes and kind (`map`, `noremap`, `unmap`, `mapclear`), by its full
/// name: `nnoremap` is normal mode's `noremap`; `map` alone is normal and visual modes'.
fn split_name(name: &str) -> Option<(&'static [On], &str)> {
    let (modes, rest): (&'static [On], &str) = match name.split_at_checked(1) {
        Some(("n", r)) => (&[On::Normal], r),
        Some(("v" | "x", r)) => (&[On::Visual], r),
        Some(("i", r)) => (&[On::Insert], r),
        _ => (&[On::Normal, On::Visual], name),
    };
    let rest = if ["map", "noremap", "unmap", "mapclear"].contains(&rest) {
        rest
    } else if ["map", "noremap", "unmap", "mapclear"].contains(&name) {
        // `map` itself, not `m` + `ap`.
        return Some((&[On::Normal, On::Visual], name));
    } else {
        return None;
    };
    Some((modes, rest))
}

/// The arguments after `<silent>`, `<buffer>`, `<nowait>`, `<unique>` (which change nothing
/// here); `<expr>` is refused: Pyrite runs no Vim script.
fn skip_options(mut args: &str) -> Result<&str, String> {
    loop {
        args = args.trim_start();
        let Some(end) = args.find('>').filter(|_| args.starts_with('<')) else { return Ok(args) };
        match args.get(1..end).unwrap_or_default().to_ascii_lowercase().as_str() {
            "silent" | "buffer" | "nowait" | "unique" | "special" => args = args.get(end + 1..).unwrap_or_default(),
            "expr" | "script" => return Err("<expr> mappings need Vim script, which Pyrite doesn't run".into()),
            _ => return Ok(args),
        }
    }
}

/// The lines of a `.vimrc` that Pyrite runs: mappings and `let mapleader`, not comments (`"`)
/// nor other commands (Vim script), each line's leading `:` dropped.
pub(crate) fn vimrc_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(|l| l.trim().trim_start_matches(':').trim_start()).filter(|l| {
        let name: String = l.chars().take_while(char::is_ascii_alphabetic).collect();
        name == "let" || split_name(&name).is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(n: &str) -> Vec<Key> {
        keys::parse(n).unwrap()
    }

    #[test]
    fn mappings_wait_use_and_are_removed() {
        let mut m = Maps::default();
        assert!(m.command("nmap", "j gj").unwrap());
        assert!(m.command("nnoremap", "<silent> <leader>w :w<CR>").unwrap());
        assert!(m.command("map", "Y y$").unwrap());
        assert!(!m.command("substitute", "").unwrap());
        assert_eq!(m.find(On::Normal, &k("j")), Found::Use { used: 1, rhs: k("gj"), again: true });
        assert_eq!(m.find(On::Visual, &k("j")), Found::Plain, "nmap is for normal mode");
        assert_eq!(m.find(On::Visual, &k("Y")), Found::Use { used: 1, rhs: k("y$"), again: true });
        assert_eq!(m.find(On::Normal, &k("\\")), Found::Wait);
        assert_eq!(m.find(On::Normal, &k("\\w")), Found::Use { used: 2, rhs: k(":w<CR>"), again: false });
        assert_eq!(m.find(On::Normal, &k("\\x")), Found::Plain);
        m.let_("mapleader = \",\"").unwrap();
        m.command("imap", "jk <Esc>").unwrap();
        m.command("imap", "j <Down>").unwrap();
        assert_eq!(m.find(On::Insert, &k("j")), Found::Wait, "jk is longer");
        assert_eq!(m.find(On::Insert, &k("jx")), Found::Use { used: 1, rhs: k("<Down>"), again: true });
        m.command("nmap", "<Leader>q :q<CR>").unwrap();
        assert!(matches!(m.find(On::Normal, &k(",q")), Found::Use { used: 2, .. }));
        m.command("nunmap", "j").unwrap();
        assert_eq!(m.find(On::Normal, &k("j")), Found::Plain);
        assert!(m.command("nunmap", "j").is_err());
        assert!(m.command("nmap", "<expr> j x").is_err());
        assert!(m.let_("mapleader = \"ab\"").is_err() && m.let_("x = 1").is_err());
        m.command("imapclear", "").unwrap();
        assert!(!m.any(On::Insert) && m.any(On::Normal));
    }

    #[test]
    fn a_vimrc_gives_its_mappings_only() {
        let rc = "\" comment\nset clipboard=unnamed\n:nmap j gj\nexmap back obcommand app:go-back\n  let mapleader=\" \"\nnnoremap <Space>h ^\nsilent! call x()";
        let lines: Vec<&str> = vimrc_lines(rc).collect();
        assert_eq!(lines, vec!["nmap j gj", "let mapleader=\" \"", "nnoremap <Space>h ^"]);
    }
}
