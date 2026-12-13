//! Link dependencies for the original signed-v1 Undo. The caller checks the
//! selection again under the move reservations before changing any files.

use super::{
    Failure, FileKind, Moved, Record, UndoPlan, UndoProofs, canon, folded_link_name,
    kept_link_proof, links, missing_link_ignores_case, missing_unicode_alias, move_progress,
    restored_undo_note, shown, undo_rows,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

struct Endpoint {
    resolved: PathBuf,
    missing: bool,
    directory: bool,
}

#[derive(Default)]
struct Endpoints {
    paths: BTreeMap<PathBuf, Endpoint>,
    ignores_case: BTreeMap<PathBuf, Option<bool>>,
}

impl Endpoints {
    fn get(&mut self, path: &Path) -> &Endpoint {
        if !self.paths.contains_key(path) {
            #[cfg(test)]
            super::UNDO_PATH_PROBES.with(|count| count.set((count.get().0 + 1, count.get().1)));
            let metadata = path.symlink_metadata();
            self.paths.insert(
                path.to_path_buf(),
                Endpoint {
                    resolved: canon(path),
                    missing: metadata
                        .as_ref()
                        .is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound),
                    directory: metadata.is_ok_and(|meta| meta.is_dir()),
                },
            );
        }
        &self.paths[path]
    }

    fn ignores_case(&mut self, path: &Path) -> Option<bool> {
        let parent = path.parent()?;
        *self
            .ignores_case
            .entry(parent.to_path_buf())
            .or_insert_with(|| missing_link_ignores_case(path))
    }
}

/// A journal row and which of its two names a restored link will use.
type Claim = (usize, bool);

#[derive(Default)]
struct LinkNames {
    exact: BTreeMap<PathBuf, Vec<Claim>>,
    folded: BTreeMap<String, Vec<Claim>>,
    unicode: BTreeSet<PathBuf>,
}

impl LinkNames {
    fn add(&mut self, path: &Path, claim: Claim) {
        self.exact
            .entry(path.to_path_buf())
            .or_default()
            .push(claim);
        self.folded
            .entry(folded_link_name(path))
            .or_default()
            .push(claim);
        if !path.as_os_str().as_encoded_bytes().is_ascii() {
            self.unicode.insert(path.to_path_buf());
        }
    }

    fn claims(
        &self,
        path: &Path,
        resolved: &Path,
        missing: bool,
        moved: &Moved,
        endpoints: &mut Endpoints,
    ) -> (Vec<Claim>, bool) {
        if let Some(matches) = self.exact.get(resolved) {
            return (matches.clone(), matches.len() > 1);
        }
        if !missing {
            return (Vec::new(), false);
        }
        let unicode: Vec<_> = if resolved.as_os_str().as_encoded_bytes().is_ascii() {
            self.unicode
                .iter()
                .filter(|p| missing_unicode_alias(resolved, p))
                .flat_map(|p| self.exact[p].iter().copied())
                .collect()
        } else {
            self.exact
                .iter()
                .filter(|(p, _)| missing_unicode_alias(resolved, p))
                .flat_map(|(_, claims)| claims.iter().copied())
                .collect()
        };
        if !unicode.is_empty() {
            return (unicode, true);
        }
        let Some(matches) = self.folded.get(&folded_link_name(resolved)) else {
            return (Vec::new(), false);
        };
        match endpoints.ignores_case(path) {
            Some(false) => (Vec::new(), false),
            None => (matches.clone(), true),
            Some(true) => {
                let matches = matches
                    .iter()
                    .copied()
                    .filter(|&(i, original)| {
                        let file = &moved.files[i];
                        let name = if original { &file.from } else { &file.to };
                        endpoints.get(name).resolved.parent() == resolved.parent()
                    })
                    .collect::<Vec<_>>();
                let ambiguous = matches.len() > 1;
                (matches, ambiguous)
            }
        }
    }
}

enum Dependent {
    Carried(usize),
    RestoredLink { note: usize, original: bool },
}

struct Selection {
    returning: Vec<bool>,
    remaining: usize,
    pending: VecDeque<usize>,
    reasons: Vec<(usize, String)>,
}

impl Selection {
    fn new(count: usize, rows: &[usize]) -> Self {
        let mut returning = vec![false; count];
        for &i in rows {
            returning[i] = true;
        }
        let pending = (0..count).filter(|&i| !returning[i]).collect();
        Self {
            returning,
            remaining: rows.len(),
            pending,
            reasons: Vec::new(),
        }
    }

    fn keep(&mut self, row: usize, reason: impl FnOnce() -> String) {
        if self.returning[row] {
            self.returning[row] = false;
            self.remaining -= 1;
            self.pending.push_back(row);
            self.reasons.push((row, reason()));
        }
    }
}

pub(super) fn retain_independent_rows(
    record: &Record,
    moved: &Moved,
    stay: &mut Vec<usize>,
    plan: &mut UndoPlan,
    proofs: &mut UndoProofs,
) {
    if plan.rows.is_empty() {
        return;
    }
    let mut selection = Selection::new(moved.files.len(), &plan.rows);
    let original_stays: BTreeSet<_> = stay.iter().copied().collect();
    let mut endpoints = Endpoints::default();
    let mut leaving = BTreeMap::new();
    let mut kept_names = LinkNames::default();
    let mut dependents: Vec<Vec<Dependent>> = (0..moved.files.len()).map(|_| Vec::new()).collect();
    let can_stay: Vec<_> = moved
        .files
        .iter()
        .enumerate()
        .map(|(i, file)| {
            let forward = endpoints.get(&file.to);
            if selection.returning[i] {
                if !forward.missing {
                    leaving
                        .entry(forward.resolved.clone())
                        .or_insert_with(Vec::new)
                        .push(i);
                }
                if let Some(owner) = file.with {
                    dependents[owner].push(Dependent::Carried(i));
                }
            }
            let present = file.done && !forward.missing;
            if present || original_stays.contains(&i) {
                if file.done {
                    kept_names.add(&forward.resolved, (i, false));
                }
                kept_names.add(&endpoints.get(&file.from).resolved, (i, true));
                true
            } else {
                false
            }
        })
        .collect();

    add_restored_dependencies(
        record,
        moved,
        plan,
        proofs,
        &kept_names,
        &mut endpoints,
        &mut dependents,
        &mut selection,
    );

    // A row only enters the queue once. Load its current links when it becomes
    // a kept note. An unreadable kept note cannot prove any candidate is independent.
    while selection.remaining > 0 {
        let Some(i) = selection.pending.pop_front() else {
            break;
        };
        let file = &moved.files[i];
        for edge in &dependents[i] {
            match *edge {
                Dependent::Carried(row) => selection.keep(row, || "the note it went with stays where it is".into()),
                Dependent::RestoredLink { note, original } => selection.keep(note, || {
                    let target = if original { &file.from } else { &file.to };
                    format!(
                        "A restored link to {} cannot be verified because that file stays outside Undo.",
                        shown(target),
                    )
                }),
            }
        }
        if !can_stay[i] || file.kind != FileKind::Note || leaving.is_empty() {
            continue;
        }
        for path in std::iter::once(&file.from).chain(file.done.then_some(&file.to)) {
            let endpoint = endpoints.get(path);
            if endpoint.missing || endpoint.directory {
                continue;
            }
            let why = || format!("{} may still link to this file.", shown(path));
            let current = path
                .parent()
                .zip(links::note_text_up_to(path, links::RECOVERY_TEXT_MAX));
            let Some((base, text)) = current else {
                for &row in &plan.rows {
                    selection.keep(row, why);
                }
                break;
            };
            for link in links::undo_links(&text, base) {
                if let Some(rows) = leaving.get(&endpoints.get(&link.target).resolved) {
                    for &row in rows {
                        selection.keep(row, why);
                    }
                }
            }
        }
    }

    plan.rows.retain(|&i| selection.returning[i]);
    if plan.rows.is_empty()
        && let Some((_, why)) = selection.reasons.last()
    {
        plan.refusal = Some(why.clone());
    }
    plan.kept.extend(
        selection
            .reasons
            .into_iter()
            .map(|(i, why)| (moved.files[i].to.clone(), why)),
    );
    stay.extend(
        can_stay
            .into_iter()
            .enumerate()
            .filter_map(|(i, possible)| {
                (possible && !selection.returning[i] && !original_stays.contains(&i)).then_some(i)
            }),
    );
}

#[allow(clippy::too_many_arguments)]
fn add_restored_dependencies(
    record: &Record,
    moved: &Moved,
    plan: &UndoPlan,
    proofs: &mut UndoProofs,
    kept_names: &LinkNames,
    endpoints: &mut Endpoints,
    dependents: &mut [Vec<Dependent>],
    selection: &mut Selection,
) {
    let rows = undo_rows(record, moved, &plan.rows, proofs);
    let indices: BTreeMap<_, _> = plan.rows.iter().map(|&i| (&moved.files[i].to, i)).collect();
    let mut receipts = BTreeMap::new();
    for row in rows.iter().filter(|row| row.links) {
        let note = indices[&row.from];
        let checkpoint = move_progress(record, &row.from, "forward-edit");
        if checkpoint.is_none() && kept_names.exact.is_empty() {
            continue;
        }
        let text = match restored_undo_note(record, moved, row, checkpoint) {
            Ok(text) => text,
            Err(Failure { why, .. }) => {
                selection.keep(note, || why);
                continue;
            }
        };
        let Some(base) = row.to.parent() else {
            continue;
        };
        let mut seen = BTreeSet::new();
        for link in links::undo_links(&text, base) {
            let endpoint = endpoints.get(&link.target);
            let (missing, resolved) = (endpoint.missing, endpoint.resolved.clone());
            let (claims, ambiguous) =
                kept_names.claims(&link.target, &resolved, missing, moved, endpoints);
            for (target, original) in claims {
                let verified = !missing
                    && !ambiguous
                    && receipts
                        .entry((target, original))
                        .or_insert_with(|| {
                            kept_link_proof(record, &moved.files[target], original, proofs)
                        })
                        .as_ref()
                        .is_some_and(|proof| proofs.matches(&resolved, proof));
                if !verified && seen.insert(target) {
                    dependents[target].push(Dependent::RestoredLink { note, original });
                }
            }
        }
    }
}
