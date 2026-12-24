//! Changes proposed and not made: what the assistant would do while nobody is there to say yes
//! ([`crate::Mode::Propose`]). In the turn, each is noted ([`Outcome::Proposed`]) and the model goes on;
//! then the person accepts or refuses them one by one, a restart later if they like, without a model.
//!
//! Nothing runs but by [`Assistant::accept`], which the application calls for the person: in this
//! mode the turn itself runs only what reads (`what_is_proposed_isnt_done`).

use serde_json::Value;

use crate::{Assistant, Call, Decision, Done, Outcome, Record};

/// Changes proposed in one turn, at most: a person reads each.
pub const MAX_PROPOSALS: usize = 12;

impl<S> Assistant<S> {
    /// The changes proposed that wait for the person, oldest first.
    pub fn proposals(&self) -> impl Iterator<Item = &Call> {
        proposals(self.records())
    }

    /// What the change proposed by the call `id` would do now, or why it can't be done any more.
    pub fn preview(&self, id: &str, state: &S) -> Result<Value, String> {
        let call = self.proposal(id)?;
        self.preview_of(&call.tool, &call.parameters, state)
    }

    /// The person accepts the change proposed by the call `id`: it is made, and noted. When it can't
    /// be, it says why, and the proposal waits still.
    pub fn accept(&mut self, id: &str, state: &mut S) -> Result<(), String> {
        let call = self.proposal(id)?.clone();
        self.preview_of(&call.tool, &call.parameters, state)?;
        let Done { text, back } = self.run_tool(&call.tool, &call.parameters, state)?;
        self.note(Record::Decided { id: call.id, decision: Decision::Accepted { text, back } });
        Ok(())
    }

    /// The person refuses it, and may say why.
    pub fn refuse(&mut self, id: &str, why: Option<String>) -> Result<(), String> {
        let id = self.proposal(id)?.id.clone();
        self.note(Record::Decided { id, decision: Decision::Refused(why.filter(|w| !w.trim().is_empty())) });
        Ok(())
    }

    fn proposal(&self, id: &str) -> Result<&Call, String> {
        self.proposals().find(|c| c.id == id).ok_or_else(|| format!("nothing is proposed under `{id}`"))
    }

    /// What the model is told of a change it wants to make while nobody is there: it is noted for
    /// the person, unless it can't be made, was proposed already, or is one too many.
    pub(crate) fn propose(&self, call: &Call, state: &S) -> Outcome {
        let shown = match self.preview_of(&call.tool, &call.parameters, state) {
            Ok(shown) => shown,
            Err(why) => return Outcome::Failed(why),
        };
        // The same change, whatever its reason, or another about the same thing: when one is made,
        // the other can't be. Without a preview, the same parameters.
        let same = |other: &Call| {
            let does = self.preview_of(&other.tool, &other.parameters, state).unwrap_or_default();
            match shown.get("target") {
                Some(target) => does.get("target") == Some(target),
                None if shown.is_null() => other.tool == call.tool && other.parameters == call.parameters,
                None => other.tool == call.tool && does == shown,
            }
        };
        let waiting = self.proposals().count();
        if self.proposals().any(same) {
            return Outcome::Failed("You proposed a change to this already: nothing was added. Propose a change about something else, or stop calling tools and answer.".into());
        }
        if waiting >= MAX_PROPOSALS {
            return Outcome::Failed(format!(
                "That is enough: {waiting} proposals wait for the person. Stop calling tools and answer."
            ));
        }
        Outcome::Proposed
    }
}

/// The calls of these records that were proposed and that the person hasn't decided on.
pub fn proposals(records: &[Record]) -> impl Iterator<Item = &Call> {
    let proposed = |id: &str| {
        records.iter().any(|r| matches!(r, Record::Returned(r) if r.id == id && r.outcome == Outcome::Proposed))
    };
    let decided = |id: &str| records.iter().any(|r| matches!(r, Record::Decided { id: of, .. } if of == id));
    records.iter().filter_map(move |r| match r {
        Record::Called(call) if proposed(&call.id) && !decided(&call.id) => Some(call),
        _ => None,
    })
}
