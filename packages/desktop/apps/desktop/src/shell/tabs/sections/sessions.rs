//! Sections from the Recent sidebar, which lists every session, open as a tab or not: a session
//! goes into a section, a new one or out of its own by its uid (`tabs::session_uid`, its tab's).
//! A section folds there under the list's own collapse state (`section:<id>`). New session in a
//! section's menu opens a draft in it, and the session it becomes takes its place (`replace`).

use opencode_i18n::t;
use rune::Tx;

use super::{Section, naming, naming_step, state, update};
use crate::{App, Route};
use crate::start_location::{self, Here};

/// Session `uid` to the end of section `id`.
pub fn add(s: &mut App, uid: &str, id: &str) {
    let doc = &state(s).doc;
    if doc.get(id).is_none() || doc.section_of(uid).is_some_and(|x| x.id == id) {
        return;
    }
    let uid = uid.to_owned();
    update(s, |d| {
        d.pull(std::slice::from_ref(&uid));
        if let Some(sec) = d.get_mut(id) {
            sec.members.push(uid);
        }
    });
}

/// A new section of session `uid`, after the others, its name field open in its header.
pub fn create(s: &mut App, uid: &str, tx: &mut Tx) {
    let id = crate::windows::store::new_id();
    let name = state(s).doc.unique_name(t!("rune.sections.new"), &id);
    let section = Section { id: id.clone(), name: name.clone(), collapsed: false, members: vec![uid.to_owned()] };
    update(s, |d| {
        d.pull(&section.members);
        d.sections.push(section);
    });
    naming_step(s, naming::Event::Start { section: &id, text: "", before: &name, created: true }, tx);
    tx.scroll_into_view_in(crate::shell::navigation::list::SCROLL_KEY, format!("nav-vhdr-{}", list_id(&id)));
}

/// Session `uid` out of its section.
pub fn remove(s: &mut App, uid: &str) {
    if state(s).doc.section_of(uid).is_some() {
        let gone = [uid.to_owned()];
        update(s, |d| d.pull(&gone));
    }
}

/// Member `from` is now `to`, in its place: a section's draft became a session, or the session
/// that failed to start is a draft again.
pub(crate) fn replace(s: &mut App, from: &str, to: &str) {
    let Some(id) = state(s).doc.section_of(from).map(|x| x.id.clone()) else { return };
    update(s, |d| {
        let Some(sec) = d.get_mut(&id) else { return };
        sec.members.retain(|m| m != to);
        if let Some(m) = sec.members.iter_mut().find(|m| *m == from) {
            to.clone_into(m);
        }
    });
}

/// A new session in section `id`: a draft that starts where New session would from the section's
/// latest session, on its server.
pub fn start(s: &mut App, id: &str, tx: &mut Tx) {
    let Some(members) = state(s).doc.get(id).map(|x| x.members.clone()) else { return };
    tx.instant();
    let latest = {
        let _paused = rune::tracked::Paused::new();
        let input = crate::shell::navigation::source::collect_input(s);
        input
            .sessions
            .iter()
            .filter(|x| !x.archived && !opencode_kit::path::is_scratch(&x.directory) && members.iter().any(|m| **m == *x.uid))
            .max_by_key(|x| x.activity)
            .map(|x| (x.server.clone(), x.id.to_string()))
    };
    let dir = latest.and_then(|(server, session)| {
        crate::servers::runtime::switch(s, &server);
        let here = s.session(&session).map(|x| Here::Page(s.session_draft_dir(x)))?;
        start_location::resolve_for_new_session(s, Some(here), false)
    });
    match dir.filter(|d| !d.is_empty()) {
        Some(dir) => {
            *s.default_dir = dir;
            s.new_draft_tab(tx);
        }
        None => s.new_session(tx),
    }
    let Route::Draft(draft) = (*s.route).clone() else { return };
    add(s, &draft, id);
    if super::on(s) {
        update(s, |d| {
            if let Some(sec) = d.get_mut(id) {
                sec.collapsed = false;
            }
        });
        let mut order: Vec<String> = s.tabs.iter().filter(|t| crate::tabs::pins::holds(s, t)).map(crate::tabs::Tab::uid).collect();
        order.extend(super::listed_uids(s));
        super::arrange_tabs(s, &order, true);
    }
    crate::shell::navigation::list::reveal_draft(s, &draft, tx);
}

/// Folds or unfolds section `id` in the Recent sidebar.
pub fn fold(s: &mut App, id: &str) {
    let key = list_id(id);
    let c = &mut crate::shell::navigation::state_mut(s).collapsed;
    if !c.remove(&key) {
        c.insert(key);
    }
}

/// Section `id`'s own id among the Recent sidebar's sections.
pub fn list_id(id: &str) -> String {
    format!("section:{id}")
}
