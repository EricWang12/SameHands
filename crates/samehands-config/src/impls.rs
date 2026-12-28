//! Which implementation of an action counts in a place on a system (config-spec §5.5). The place comes
//! first, then the system it was written for, then the user's word before the catalog's.

use crate::model::{ActionPart, ImplDef, ImplForm, PerOs, Scope, ScopedImpl, seq_on};
use samehands_core::Os;

/// Everything written about how one action runs, from all files.
#[derive(Clone, Debug, Default)]
pub(crate) struct Impls {
    scoped: Vec<ScopedImpl>,
    user: PerOs<ImplDef>,
    catalog: PerOs<ImplDef>,
}

/// A system, and what is known about it.
pub(crate) struct Host<'a> {
    pub os: Os,
    /// Whether a held session of this name exists there.
    pub has_session: &'a dyn Fn(&str) -> bool,
}

impl Host<'_> {
    /// What was written for `from`, if it means the same here.
    fn take(&self, imp: &PerOs<ImplDef>, from: Os) -> Option<ImplDef> {
        let i = imp.get(from)?;
        if from == self.os {
            return Some(i.clone());
        }
        let form = match &i.form {
            ImplForm::Chord(c) => ImplForm::Chord(c.on(self.os)?),
            ImplForm::Seq(steps) => ImplForm::Seq(seq_on(steps, self.os)?),
            ImplForm::Session(name) if !(self.has_session)(name) => return None,
            ImplForm::HotKey(_) | ImplForm::HostOnly(_) | ImplForm::Later => return None,
            ImplForm::Session(_) | ImplForm::Builtin { .. } | ImplForm::Unsupported(_) => i.form.clone(),
        };
        Some(ImplDef { form, ..i.clone() })
    }
}

impl Impls {
    /// First what was written for this system, then what was written for its twin. The data says for
    /// Linux only what differs there, so Windows listens to that only if it has nothing of its own.
    fn systems(&self, host: Os) -> impl Iterator<Item = Os> {
        let own = [&self.user, &self.catalog].into_iter().chain(self.scoped.iter().map(|s| &s.imp));
        let complete = host == Os::Windows && own.into_iter().any(|imp| imp.get(host).is_some());
        [Some(host), host.twin().filter(|_| !complete)].into_iter().flatten()
    }

    /// Layers come in their order: a later file replaces what an earlier one of the same kind says.
    pub fn add(&mut self, a: &ActionPart) {
        if a.layer == 0 { &mut self.catalog } else { &mut self.user }.overlay(&a.imp);
        self.scoped.extend(a.scoped.iter().cloned());
    }

    /// Written for one of the places in `chain`: an app, and then its groups by priority. With where it
    /// was found.
    pub fn in_place(&self, chain: &[Scope], host: &Host<'_>) -> Option<(ImplDef, String)> {
        let written = |from: Os, user: bool, place: &Scope| {
            let mut here = self.scoped.iter().rev().filter(|s| (s.layer >= 3) == user && s.scope == *place);
            let i = here.find_map(|s| host.take(&s.imp, from))?;
            Some((i, format!("{} scoped {}", if user { "user" } else { "catalog" }, place.describe())))
        };
        self.systems(host.os).find_map(|from| {
            [true, false].into_iter().find_map(|user| chain.iter().find_map(|p| written(from, user, p)))
        })
    }

    /// Written for no place in particular.
    pub fn everywhere(&self, host: &Host<'_>) -> Option<(ImplDef, String)> {
        self.systems(host.os).find_map(|from| {
            [("user", &self.user), ("catalog", &self.catalog)].into_iter().find_map(|(who, imp)| {
                host.take(imp, from).map(|i| (i, format!("{who} impl.{}", from.name())))
            })
        })
    }
}
