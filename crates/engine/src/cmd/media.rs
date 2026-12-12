//! Media tabs' commands ([`crate::media`]): a picture, a PDF, a sound or a video opened in a tab;
//! zoomed, turned; a PDF's pages turned, searched, and read as text (for agents).

use std::path::Path;

use serde_json::{Value, json};

use crate::media::{self, MediaKind, MediaView, Zoom};
use crate::params::NoParams;
use crate::{Binding, CmdError, CmdResult, CommandSpec, Selection, Session};

/// Most pages a search or `media.pdfText` reads.
pub const MAX_PAGES_READ: usize = 2_000;
/// Most matches a search keeps.
pub const MAX_MATCHES: usize = 10_000;
/// Most characters `media.pdfText` answers.
const MAX_TEXT: usize = 2_000_000;

crate::params! {
    pub struct OpenMedia {
        /// A picture, PDF, sound or video file (in the vault when relative). Without it: the
        /// vault's, to choose.
        path: Option<String>,
        /// A PDF's page to show, from 1.
        page: Option<usize>,
        new_tab: Option<bool>,
    }
}

crate::params! {
    pub struct GoToPage {
        /// From 1.
        page: usize,
    }
}

crate::params! {
    pub struct SetZoom {
        /// Pixels per point (1: actual size); without it, as big as fits.
        scale: Option<f64>,
    }
}

crate::params! {
    pub struct ZoomStep {
        /// The scale shown, pixels per point (a window's, while it fits); default: the zoom set, or 1.
        from: Option<f64>,
    }
}

crate::params! {
    pub struct Rotate {
        /// Turn the other way.
        counterclockwise: Option<bool>,
    }
}

crate::params! {
    pub struct Find {
        /// The text sought ("" clears the search).
        text: String,
    }
}

crate::params! {
    pub struct Unlock {
        /// The PDF's password (kept in memory while the tab is open, never saved).
        password: String,
    }
}

crate::params! {
    pub struct ShowOutline {
        /// Show (true) or hide (false) the right sidebar's outline; default: toggle.
        show: Option<bool>,
    }
}

crate::params! {
    pub struct PdfText {
        /// A PDF; default: the active tab's.
        path: Option<String>,
        /// One page, from 1; default: all of them.
        page: Option<usize>,
    }
}

const ZOOM_IN_KEYS: &[Binding] = &[Binding::new("+", "{}"), Binding::new("=", "{}"), Binding::new("Mod+=", "{}")];
const ZOOM_OUT_KEYS: &[Binding] = &[Binding::new("-", "{}"), Binding::new("Mod+-", "{}")];
const ZOOM_KEYS: &[Binding] =
    &[Binding::new("0", "{}"), Binding::new("Mod+0", "{}"), Binding::new("1", r#"{"scale": 1}"#)];
const NEXT_KEYS: &[Binding] =
    &[Binding::new("PageDown", "{}"), Binding::new("Right", "{}"), Binding::new("J", "{}"), Binding::new("N", "{}")];
const PREV_KEYS: &[Binding] =
    &[Binding::new("PageUp", "{}"), Binding::new("Left", "{}"), Binding::new("K", "{}"), Binding::new("P", "{}")];
const FIRST_KEYS: &[Binding] = &[Binding::new("Home", "{}")];
const LAST_KEYS: &[Binding] = &[Binding::new("End", "{}")];
const ROTATE_KEYS: &[Binding] = &[Binding::new("R", "{}"), Binding::new("Shift+R", r#"{"counterclockwise": true}"#)];
const FIND_NEXT_KEYS: &[Binding] = &[Binding::new("F3", "{}"), Binding::new("Mod+G", "{}")];
const FIND_PREV_KEYS: &[Binding] = &[Binding::new("Shift+F3", "{}"), Binding::new("Mod+Shift+G", "{}")];

fn open(s: &Session) -> Option<&'static str> {
    if s.tab.media.is_some() { None } else { Some("no picture or PDF is open") }
}

fn pdf_open(s: &Session) -> Option<&'static str> {
    match s.tab.media.as_ref() {
        Some(m) if m.kind == MediaKind::Pdf && m.pages > 0 => None,
        _ => Some("no PDF is open"),
    }
}

fn locked(s: &Session) -> Option<&'static str> {
    match s.tab.media.as_ref() {
        Some(m)
            if m.kind == MediaKind::Pdf
                && matches!(m.error.as_deref(), Some(media::pdf::PROTECTED | media::pdf::WRONG_PASSWORD)) =>
        {
            None
        }
        _ => Some("no PDF protected by a password is open"),
    }
}

fn zoomable(s: &Session) -> Option<&'static str> {
    match s.tab.media.as_ref() {
        Some(m) if matches!(m.kind, MediaKind::Image | MediaKind::Pdf) => None,
        _ => Some("no picture or PDF is open"),
    }
}

pub fn specs() -> Vec<CommandSpec> {
    let loc = "Media";
    vec![
        CommandSpec::new("media.open", "Open Media", loc, open_media)
            .shows(crate::shows::Shows::Picks("path", crate::shows::List::Files))
            .note("a picture, a PDF, a sound or a video in a tab of its own; file.open does the same")
            .example(r#"{"path": "paper.pdf", "page": 3}"#)
            .keeps_document(),
        CommandSpec::new("media.info", "Media Info", loc, info).when(open).keeps_document(),
        CommandSpec::new("media.zoomIn", "Zoom In", loc, zoom_in)
            .bindings(ZOOM_IN_KEYS)
            .when(zoomable)
            .keeps_document(),
        CommandSpec::new("media.zoomOut", "Zoom Out", loc, zoom_out)
            .bindings(ZOOM_OUT_KEYS)
            .when(zoomable)
            .keeps_document(),
        CommandSpec::new("media.setZoom", "Zoom to Fit", loc, set_zoom)
            .note("without `scale`, as big as fits; `scale` 1 is the actual size")
            .example(r#"{"scale": 1.5}"#)
            .bindings(ZOOM_KEYS)
            .when(zoomable)
            .keeps_document(),
        CommandSpec::new("media.rotate", "Rotate", loc, rotate).bindings(ROTATE_KEYS).when(zoomable).keeps_document(),
        CommandSpec::new("media.goToPage", "Go to Page", loc, go_to_page)
            .example(r#"{"page": 12}"#)
            .when(pdf_open)
            .keeps_document(),
        CommandSpec::new("media.nextPage", "Next Page", loc, next_page)
            .bindings(NEXT_KEYS)
            .when(pdf_open)
            .keeps_document(),
        CommandSpec::new("media.previousPage", "Previous Page", loc, previous_page)
            .bindings(PREV_KEYS)
            .when(pdf_open)
            .keeps_document(),
        CommandSpec::new("media.firstPage", "First Page", loc, first_page)
            .bindings(FIRST_KEYS)
            .when(pdf_open)
            .keeps_document(),
        CommandSpec::new("media.lastPage", "Last Page", loc, last_page)
            .bindings(LAST_KEYS)
            .when(pdf_open)
            .keeps_document(),
        CommandSpec::new("media.find", "Find in PDF", loc, find)
            .note("every place the text is, page by page; the first one shown")
            .example(r#"{"text": "entropy"}"#)
            .when(pdf_open)
            .keeps_document(),
        CommandSpec::new("media.findNext", "Find Next", loc, find_next)
            .bindings(FIND_NEXT_KEYS)
            .when(pdf_open)
            .keeps_document(),
        CommandSpec::new("media.findPrevious", "Find Previous", loc, find_previous)
            .bindings(FIND_PREV_KEYS)
            .when(pdf_open)
            .keeps_document(),
        CommandSpec::new("media.showOutline", "Show Outline and Thumbnails", loc, show_outline)
            .note("the PDF's outline (bookmarks) and page thumbnails in the right sidebar's Outline view (toggled); answers the outline")
            .example(r#"{"show": true}"#)
            .when(pdf_open)
            .keeps_document(),
        CommandSpec::new("media.unlock", "Unlock PDF", loc, unlock)
            .note("opens a PDF protected by a password; the password stays in memory while the tab is open")
            .example(r#"{"password": "sesame"}"#)
            .when(locked)
            .keeps_document(),
        CommandSpec::new("media.copyText", "Copy Page Text", loc, copy_text)
            .note("the text of the page shown (or `page`, from 1), to the clipboard")
            .shows(crate::shows::Shows::Clipboard)
            .when(pdf_open)
            .keeps_document(),
        CommandSpec::new("media.pdfText", "PDF Text", loc, pdf_text)
            .note("a PDF's text, page by page, for agents")
            .example(r#"{"path": "paper.pdf", "page": 1}"#)
            .keeps_document(),
    ]
}

/// Open a media file in a tab (the one showing it already, if any).
pub fn open_path(s: &mut Session, path: &Path, new_tab: bool, page: Option<usize>) -> CmdResult {
    let mut opened = MediaView::open(&s.access, path)?;
    if let Some(p) = page {
        opened.go_to(p.saturating_sub(1));
    }
    if let Some(i) = s.tab_with(&opened.path) {
        crate::cmd::workspace::leave(s)?;
        s.switch_tab(i);
        if let (Some(m), Some(_)) = (s.tab.media.as_mut(), page) {
            m.go_to(opened.page);
        }
        return Ok(json!({"path": opened.path, "tab": i}));
    }
    if new_tab || s.opens_beside() || (s.tab.dirty && s.tab.path.is_none()) {
        if s.tab_count() >= crate::tabs::MAX_TABS {
            return Err(CmdError::Failed(format!("at most {} tabs are open at once", crate::tabs::MAX_TABS)));
        }
        crate::cmd::workspace::leave(s)?;
        s.push_tab();
    } else {
        crate::cmd::workspace::leave(s)?;
        s.tab.doc = pyrite_model::Document::new();
        s.tab.sel = Selection::default();
        s.tab.path = None;
        s.tab.dirty = false;
        s.tab.history.clear();
        s.tab.redo.clear();
        // A new view in this tab, not an edit of its note.
        s.loaded = true;
    }
    s.tab.graph_view = None;
    s.tab.canvas = None;
    s.tab.base = None;
    let answer = describe(&opened);
    s.tab.media = Some(opened);
    let mut answer = answer;
    if let Some(o) = answer.as_object_mut() {
        o.insert("tab".into(), json!(s.active_tab()));
    }
    Ok(answer)
}

fn describe(m: &MediaView) -> Value {
    json!({
        "path": m.path,
        "kind": m.kind,
        "bytes": m.bytes,
        "page": m.page + 1,
        "pages": m.pages,
        "zoom": m.zoom,
        "rotation": u16::from(m.turns) * 90,
        "find": m.find,
        "matches": m.matches.len(),
        "error": m.error,
        "locked": m.password.is_some(),
    })
}

fn view(s: &mut Session) -> Result<&mut MediaView, CmdError> {
    s.tab.media.as_mut().ok_or_else(|| CmdError::Disabled("no picture or PDF is open".into()))
}

fn open_media(s: &mut Session, v: OpenMedia) -> CmdResult {
    let Some(raw) = v.path.as_deref() else {
        return super::file::files_to_choose(s, |p| crate::media::kind_of(std::path::Path::new(p)).is_some());
    };
    let path = crate::cmd::file::resolve_path(s, raw);
    let new_tab = v.new_tab == Some(true) || s.opens_beside();
    crate::cmd::nav::recording(s, |s| open_path(s, &path, new_tab, v.page))
}

fn info(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(describe(view(s)?))
}

fn zoom_by(s: &mut Session, in_: bool, from: Option<f64>) -> CmdResult {
    let m = view(s)?;
    let now = match (from, m.zoom) {
        (Some(f), _) if f.is_finite() && f > 0.0 => f,
        (Some(_), _) => return Err(CmdError::Params("`from` is a number above 0".into())),
        (None, Zoom::Fit) => 1.0,
        (None, Zoom::Scale(z)) => z,
    };
    m.zoom = Zoom::stepped(now, in_);
    m.bump();
    Ok(json!({"zoom": m.zoom}))
}

fn zoom_in(s: &mut Session, v: ZoomStep) -> CmdResult {
    zoom_by(s, true, v.from)
}

fn zoom_out(s: &mut Session, v: ZoomStep) -> CmdResult {
    zoom_by(s, false, v.from)
}

fn set_zoom(s: &mut Session, v: SetZoom) -> CmdResult {
    let zoom = match v.scale {
        None => Zoom::Fit,
        Some(z) if z.is_finite() && z > 0.0 => Zoom::Scale(z.clamp(media::MIN_ZOOM, media::MAX_ZOOM)),
        Some(_) => return Err(CmdError::Params("`scale` is a number above 0".into())),
    };
    let m = view(s)?;
    m.zoom = zoom;
    m.bump();
    Ok(json!({"zoom": m.zoom}))
}

fn rotate(s: &mut Session, v: Rotate) -> CmdResult {
    let m = view(s)?;
    m.turns = if v.counterclockwise == Some(true) { (m.turns + 3) % 4 } else { (m.turns + 1) % 4 };
    m.bump();
    Ok(json!({"rotation": u16::from(m.turns) * 90}))
}

fn pages_answer(m: &MediaView) -> CmdResult {
    Ok(json!({"page": m.page + 1, "pages": m.pages}))
}

fn go_to_page(s: &mut Session, v: GoToPage) -> CmdResult {
    let m = view(s)?;
    if v.page == 0 || v.page > m.pages {
        return Err(CmdError::Params(format!("`page` is from 1 to {}", m.pages)));
    }
    m.go_to(v.page - 1);
    pages_answer(m)
}

fn next_page(s: &mut Session, _: NoParams) -> CmdResult {
    let m = view(s)?;
    m.go_to(m.page + 1);
    pages_answer(m)
}

fn previous_page(s: &mut Session, _: NoParams) -> CmdResult {
    let m = view(s)?;
    m.go_to(m.page.saturating_sub(1));
    pages_answer(m)
}

fn first_page(s: &mut Session, _: NoParams) -> CmdResult {
    let m = view(s)?;
    m.go_to(0);
    pages_answer(m)
}

fn last_page(s: &mut Session, _: NoParams) -> CmdResult {
    let m = view(s)?;
    m.go_to(m.pages.saturating_sub(1));
    pages_answer(m)
}

fn show_outline(s: &mut Session, v: ShowOutline) -> CmdResult {
    let access = s.access.clone();
    // The right sidebar's Outline view, as a note's headings (the owner's request, 2026-11-12).
    let shown = s.workspace.right_sidebar && s.workspace.right_view == crate::RightView::Outline;
    let show = v.show.unwrap_or(!shown);
    let m = view(s)?;
    let pdf = m.read(&access).map_err(CmdError::Failed)?;
    let outline: Vec<Value> = pdf
        .outline()
        .into_iter()
        .map(|e| json!({"title": e.title, "page": e.page.map(|p| p + 1), "depth": e.depth}))
        .collect();
    s.workspace.right_sidebar = show;
    if show {
        s.workspace.right_view = crate::RightView::Outline;
    }
    Ok(json!({"sidebar": show, "outline": outline}))
}

fn unlock(s: &mut Session, v: Unlock) -> CmdResult {
    let access = s.access.clone();
    let m = view(s)?;
    if v.password.is_empty() {
        return Err(CmdError::Params("`password` is empty".into()));
    }
    match media::read_pdf_with(&access, &m.path, &v.password) {
        Ok(pdf) => {
            m.password = Some(media::Password::new(v.password));
            m.pages = pdf.pages();
            m.error = None;
            m.go_to(0);
            Ok(json!({"pages": m.pages}))
        }
        Err(e) => {
            m.error = Some(e.clone());
            m.bump();
            Err(CmdError::Failed(e))
        }
    }
}

fn find(s: &mut Session, v: Find) -> CmdResult {
    let access = s.access.clone();
    let m = view(s)?;
    m.find = v.text.trim().to_string();
    m.matches.clear();
    m.found = 0;
    if !m.find.is_empty() {
        let pdf = m.read(&access).map_err(CmdError::Failed)?;
        for page in 0..pdf.pages().min(MAX_PAGES_READ) {
            let Ok(text) = pdf.text(page) else { continue };
            m.matches.extend(text.find(&m.find).into_iter().map(|r| (page, r)));
            if m.matches.len() >= MAX_MATCHES {
                m.matches.truncate(MAX_MATCHES);
                break;
            }
        }
        // The first match from the page shown on.
        m.found = m.matches.iter().position(|(p, _)| *p >= m.page).unwrap_or(0);
        if let Some((p, _)) = m.matches.get(m.found) {
            m.page = *p;
        }
    }
    m.bump();
    found_answer(m)
}

fn found_answer(m: &MediaView) -> CmdResult {
    let pages: Vec<usize> = {
        let mut p: Vec<usize> = m.matches.iter().map(|(p, _)| p + 1).collect();
        p.dedup();
        p
    };
    Ok(json!({
        "find": m.find,
        "matches": m.matches.len(),
        "current": if m.matches.is_empty() { 0 } else { m.found + 1 },
        "page": m.page + 1,
        "pages": pages,
    }))
}

fn find_step(s: &mut Session, forward: bool) -> CmdResult {
    let m = view(s)?;
    let n = m.matches.len();
    if n == 0 {
        return Err(CmdError::Disabled("nothing found to go through: search first".into()));
    }
    m.found = if forward { (m.found + 1) % n } else { (m.found + n - 1) % n };
    if let Some((p, _)) = m.matches.get(m.found) {
        m.page = *p;
    }
    m.bump();
    found_answer(m)
}

fn find_next(s: &mut Session, _: NoParams) -> CmdResult {
    find_step(s, true)
}

fn find_previous(s: &mut Session, _: NoParams) -> CmdResult {
    find_step(s, false)
}

crate::params! {
    pub struct CopyText {
        /// From 1; default: the page shown.
        page: Option<usize>,
    }
}

fn copy_text(s: &mut Session, v: CopyText) -> CmdResult {
    let access = s.access.clone();
    let m = view(s)?;
    let page = match v.page {
        Some(p) if p == 0 || p > m.pages => return Err(CmdError::Params(format!("`page` is from 1 to {}", m.pages))),
        Some(p) => p - 1,
        None => m.page,
    };
    let pdf = m.read(&access).map_err(CmdError::Failed)?;
    let text = pdf.text(page).map_err(CmdError::Failed)?.text();
    if text.trim().is_empty() {
        return Err(CmdError::Failed("this page has no text to copy (a scanned page is a picture)".into()));
    }
    Ok(json!({"page": page + 1, "text": text}))
}

fn pdf_text(s: &mut Session, v: PdfText) -> CmdResult {
    let path = match v.path.as_deref() {
        Some(p) => crate::cmd::file::resolve_path(s, p),
        None => match s.tab.media.as_ref() {
            Some(m) if m.kind == MediaKind::Pdf => m.path.clone(),
            _ => return Err(CmdError::Params("`path` is required when no PDF is open".into())),
        },
    };
    if media::kind_of(&path) != Some(MediaKind::Pdf) {
        return Err(CmdError::Params(format!("{} isn't a PDF", path.display())));
    }
    let path = s.access.check_read(&path)?;
    // A PDF open in a tab is read with the password that opened it.
    let password = s
        .tab
        .media
        .as_ref()
        .filter(|m| m.path == path)
        .and_then(|m| m.password.as_ref())
        .map_or(String::new(), |p| p.expose().to_string());
    let pdf = media::read_pdf_with(&s.access, &path, &password).map_err(CmdError::Failed)?;
    let range = match v.page {
        Some(p) if p == 0 || p > pdf.pages() => {
            return Err(CmdError::Params(format!("`page` is from 1 to {}", pdf.pages())));
        }
        Some(p) => p - 1..p,
        None => 0..pdf.pages().min(MAX_PAGES_READ),
    };
    let mut pages = Vec::new();
    let mut total = 0;
    let mut cut = false;
    for page in range {
        let text = pdf.text(page).map(|t| t.text()).unwrap_or_default();
        total += text.len();
        if total > MAX_TEXT {
            cut = true;
            break;
        }
        pages.push(json!({"page": page + 1, "text": text}));
    }
    Ok(json!({"path": path, "pages": pdf.pages(), "text": pages, "truncated": cut}))
}
