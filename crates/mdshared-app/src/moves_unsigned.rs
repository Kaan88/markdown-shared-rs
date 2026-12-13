//! Explicit recovery of old, unsigned move journals. The journal proposes paths.
//! Only live evidence and destination-only edits derived from those paths are signed.

use super::*;

const PIN: &str = "legacy-resolved-path";
const REVIEW_BYTES: u64 = 64 * 1024 * 1024;
const REVIEW_EDITS: usize = 16 * 1024 * 1024;

#[derive(Default, PartialEq, Eq)]
pub(super) struct Confirmation {
    pairs: Vec<(PathBuf, Proof, PathBuf)>,
    pub(super) edits: Vec<LegacyMoveEdit>,
}

pub(super) fn pins_paths(record: &Record) -> bool {
    record.originals.iter().any(|entry| entry.text == PIN)
}

fn resolution(path: &Path) -> String {
    let resolved = crate::paths::comparable(path);
    crate::update::sha256_hex(resolved.as_os_str().as_encoded_bytes())
}

pub(super) fn check_rewrite(record: &Record, forward: &Path, text: &str) -> Result<(), String> {
    if pins_paths(record)
        && !move_progress(record, forward, "forward-edit")
            .is_some_and(|edit| crate::update::sha256_hex(text.as_bytes()) == edit.sha256)
    {
        return Err(
            "The proposed rewrite does not match the bytes approved for legacy Undo.".into(),
        );
    }
    Ok(())
}

pub(super) fn changed_path(record: &Record) -> Option<Failure> {
    record.originals.iter().filter(|entry| entry.text == PIN)
        .find(|entry| resolution(&entry.path) != entry.sha256)
        .map(|entry| Failure {
            path: entry.path.clone(),
            why: "This path no longer resolves to the location approved for legacy Undo. Keep the files for manual recovery.".into(),
        })
}

fn file_pair(file: &MovedFile, proof: Option<&Proof>) -> LegacyMoveFile {
    LegacyMoveFile {
        from: file.from.clone(),
        to: file.to.clone(),
        expected_sha256: file.sha256.clone(),
        current_sha256: proof.map(|proof| proof.digest.clone()),
    }
}

pub(super) fn review(
    record: &Record,
    library: &Path,
    chosen_root: Option<&Path>,
) -> (LegacyMoveReview, Option<(Record, Confirmation)>) {
    match derive(record, library, chosen_root) {
        Ok(ready) => (ready.review, Some((ready.record, ready.confirmation))),
        Err(failure) => (
            LegacyMoveReview {
                files: record
                    .moved
                    .iter()
                    .flat_map(|moved| &moved.files)
                    .filter(|file| file.done)
                    .map(|file| file_pair(file, None))
                    .collect(),
                conflicts: vec![(failure.path, failure.why)],
            },
            None,
        ),
    }
}

struct Derived {
    review: LegacyMoveReview,
    record: Record,
    confirmation: Confirmation,
}

fn refuse(path: &Path, message: &str) -> Failure {
    Failure {
        path: path.to_path_buf(),
        why: format!("{message} The files are kept for manual recovery."),
    }
}

fn derive(record: &Record, library: &Path, chosen_root: Option<&Path>) -> Result<Derived, Failure> {
    let live = canon(library);
    let proposed = record
        .moved
        .as_ref()
        .ok_or_else(|| refuse(library, "The journal has no move mapping."))?;
    let root = chosen_root.map_or_else(|| live.clone(), canon);
    let old_library = if proposed.start == Start::Library {
        let old = proposed
            .library_from
            .as_deref()
            .ok_or_else(|| refuse(library, "The old library is missing from the mapping."))?;
        if chosen_root.is_none()
            || !root.is_dir()
            || root != canon(old)
            || root.starts_with(&live)
            || live.starts_with(&root)
        {
            return Err(refuse(
                old,
                "Choose and confirm the actual return library before reviewing this unsigned move.",
            ));
        }
        Some(root.clone())
    } else {
        if proposed.library_from.is_some() {
            return Err(refuse(
                library,
                "The mapping ambiguously names another library.",
            ));
        }
        None
    };

    let mut upgraded = record.clone();
    upgraded.version = runs::RECORD_VERSION_MOVE_OWNERS;
    upgraded.folders.clear();
    if old_library.is_some() {
        upgraded.group.file.clear();
        upgraded.group.home.clear();
    } else {
        let group = &record.group.file;
        if !group.is_absolute()
            || has_parent_dir(group)
            || !has_extension(group, &["md"])
            || canon(group.parent().unwrap_or(Path::new(""))) != live
            || !group.symlink_metadata().is_ok_and(|meta| meta.is_file())
        {
            return Err(refuse(
                group,
                "The proposed group is outside the current library or is ambiguous.",
            ));
        }
        upgraded.group.file = canon(group);
    }

    let mut moved = Moved {
        start: proposed.start,
        library_from: old_library.clone(),
        files: Vec::new(),
        changes: Vec::new(),
        emptied: Vec::new(),
    };
    let mut all_names = BTreeSet::new();
    let mut folders = BTreeSet::new();
    for file in proposed.files.iter().filter(|file| file.done) {
        if !matches!(file.kind, FileKind::Note | FileKind::Library)
            || file.outside
            || file.with.is_some()
            || !file.to.is_absolute()
            || !file.from.is_absolute()
            || has_parent_dir(&file.to)
            || has_parent_dir(&file.from)
            || !file.to.symlink_metadata().is_ok_and(|meta| meta.is_file())
            || !missing(&file.from)
            || file.to.file_name() != file.from.file_name()
            || !file.kind.fits(&file.to)
            || !file.kind.fits(&file.from)
        {
            return Err(refuse(
                &file.to,
                "The mapping has an occupied return path, an unsupported file, or an ambiguous name.",
            ));
        }
        let (from, to) = (canon(&file.from), canon(&file.to));
        if !from.starts_with(&root)
            || (file.kind == FileKind::Library
                && (old_library.is_none()
                    || from.parent() != Some(&root)
                    || to.parent() != Some(&live)))
        {
            return Err(refuse(
                &file.from,
                "The return or current path is outside its reviewed folder or has the wrong file kind.",
            ));
        }
        for path in [&from, &to] {
            if !all_names.insert(folded_link_name(path)) {
                return Err(refuse(
                    path,
                    "The journal proposes a duplicate resolved move path.",
                ));
            }
        }
        let base = from
            .parent()
            .ok_or_else(|| refuse(&from, "The return path has no parent."))?;
        if in_the_way(base).is_some() {
            return Err(refuse(base, "A file blocks a return directory."));
        }
        folders.extend(
            base.ancestors()
                .take_while(|path| missing(path))
                .map(Path::to_path_buf),
        );
        moved.files.push(MovedFile {
            from,
            to,
            links: false,
            sections: Vec::new(),
            ..file.clone()
        });
    }
    if moved.files.is_empty() {
        return Err(refuse(
            library,
            "The journal has no completed file mapping.",
        ));
    }
    for file in &moved.files {
        for path in [&file.from, &file.to] {
            if let Some(dir) = path
                .ancestors()
                .skip(1)
                .find(|dir| all_names.contains(&folded_link_name(dir)))
            {
                return Err(refuse(
                    dir,
                    "A move endpoint is also required as a directory.",
                ));
            }
        }
    }
    moved.emptied.extend(folders);

    let map = Mapping {
        pairs: moved
            .files
            .iter()
            .enumerate()
            .map(|(i, file)| (i, file.to.clone(), file.from.clone()))
            .collect(),
        dirs: old_library.as_ref().map(|old| (live.clone(), old.clone())),
        exact: true,
    };
    let groups =
        move_library_files(&live, moved.library_from.as_deref()).map_err(|e| refuse(&live, &e))?;
    let mut group_names = BTreeSet::new();
    let mut to_read = BTreeMap::new();
    for path in groups {
        if !path.symlink_metadata().is_ok_and(|meta| meta.is_file())
            || !group_names.insert(folded_link_name(&canon(&path)))
        {
            return Err(refuse(&path, "A library listing is aliased or ambiguous."));
        }
        to_read.insert(canon(&path), true);
    }
    let mut left = REVIEW_BYTES;
    let mut owners = BTreeSet::new();
    let mut capture = |path: &Path, group| {
        let limit = if group {
            library::MAX_FILE_BYTES as u64
        } else {
            links::RECOVERY_TEXT_MAX
        };
        let (proof, bytes) = Proof::read_bytes(path, limit.min(left)).ok_or_else(|| {
            refuse(
                path,
                "The file exceeds the review limit or its identity cannot be verified.",
            )
        })?;
        left -= bytes.len() as u64;
        if !owners.insert(proof.owner.clone()) {
            return Err(refuse(
                path,
                "Two reviewed paths have the same file identity.",
            ));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| refuse(path, "The note or group is not UTF-8."))?;
        Ok((proof, text, group))
    };

    let mut snapshots = BTreeMap::new();
    let home = if old_library.is_none() {
        let group = &upgraded.group.file;
        if to_read.remove(group) != Some(true) {
            return Err(refuse(
                group,
                "The proposed group is missing from the library scan.",
            ));
        }
        let snapshot = capture(group, true)?;
        let parsed = library::parse_checked(library_body(&snapshot.1), &live)
            .map_err(|e| refuse(group, e))?;
        let home = parsed
            .home
            .filter(|home| !has_parent_dir(home))
            .map(|home| canon(&home))
            .filter(|home| !live.starts_with(home));
        if root != live && (home.as_ref() != Some(&root) || !root.is_dir()) {
            return Err(refuse(
                &root,
                "The chosen folder is outside the current library and its declared group folder.",
            ));
        }
        upgraded.group.home = home.clone().unwrap_or_default();
        snapshots.insert(group.clone(), snapshot);
        home
    } else {
        None
    };
    for file in &moved.files {
        if !move_parent_inside(&file.to, &live, home.as_deref()) {
            return Err(refuse(
                &file.to,
                "The current file is outside the library and the group's declared folder.",
            ));
        }
        if file.to != upgraded.group.file {
            to_read.entry(file.to.clone()).or_insert(false);
        }
    }
    for (path, group) in to_read {
        let snapshot = capture(&path, group)?;
        snapshots.insert(path, snapshot);
    }

    let mut seen = LegacyMoveReview::default();
    let mut confirmation = Confirmation::default();
    let mut evidence = Vec::new();
    for file in &mut moved.files {
        let (proof, text, _) = &snapshots[&file.to];
        if !proof.digest.eq_ignore_ascii_case(&file.sha256) {
            return Err(refuse(
                &file.to,
                "The file no longer matches the reviewed move digest.",
            ));
        }
        if file.kind == FileKind::Note
            && [file.from.parent(), file.to.parent()]
                .into_iter()
                .flatten()
                .any(|dir| dir == live || old_library.as_deref() == Some(dir))
        {
            let plain = text.len() <= library::MAX_FILE_BYTES
                && library::parse_checked(library_body(text), &live)
                    .is_ok_and(|parsed| parsed.home.is_none() && parsed.entries.is_empty());
            if !plain {
                return Err(refuse(
                    &file.to,
                    "A root-level note cannot be distinguished from a group listing.",
                ));
            }
        }
        seen.files.push(file_pair(file, Some(proof)));
        confirmation
            .pairs
            .push((file.to.clone(), proof.clone(), file.from.clone()));
        file.sha256.clone_from(&proof.digest);
        file.len = text.len() as u64;
        evidence.push(receipt(
            &file.to,
            "forward-source",
            &proof.owner,
            &proof.digest,
            0,
        ));
    }
    let mut pinned = BTreeSet::from([live, root]);
    pinned.extend(
        moved
            .files
            .iter()
            .flat_map(|file| [file.from.clone(), file.to.clone()]),
    );
    let claimed_note_edits: BTreeSet<_> = proposed
        .changes
        .iter()
        .filter(|change| change.edit.kind == ChangeKind::Link)
        .map(|change| change.file.as_path())
        .collect();
    let mut link_work = REVIEW_EDITS;
    let mut preview_space = REVIEW_EDITS;
    for (path, (proof, text, group)) in &snapshots {
        let (back, own) = map.path(path);
        let (before, after) = (
            path.parent().unwrap_or(Path::new("")),
            back.parent().unwrap_or(Path::new("")),
        );
        let group = *group && own.is_none_or(|i| moved.files[i].kind == FileKind::Library);
        let restored = if group {
            let Some(planned) =
                plan_edits(text, before, after, &map, &[], own).map_err(|e| refuse(path, &e))?
            else {
                continue;
            };
            if old_library.is_some() && own.is_none() {
                return Err(refuse(
                    path,
                    "A whole-library Undo would rewrite a group that did not move.",
                ));
            }
            for edit in &planned.edits {
                let home = edit.kind == ChangeKind::Home;
                let context = library::move_destination_context(&edit.before, home);
                if context.is_none()
                    || context != library::move_destination_context(&edit.after, home)
                {
                    return Err(refuse(
                        path,
                        "The group edit would change bytes outside a link destination.",
                    ));
                }
            }
            let restored = apply_edits(text, &planned.edits, &planned.expect, &planned.base)
                .map_err(|e| refuse(path, &e))?;
            for (mut edit, row) in planned.edits.into_iter().zip(planned.edit_rows) {
                std::mem::swap(&mut edit.before, &mut edit.after);
                moved.changes.push(Change {
                    file: path.clone(),
                    edit,
                    row,
                });
            }
            restored
        } else {
            let Some(i) = own else {
                continue;
            };
            if !claimed_note_edits.contains(path.as_path()) {
                continue;
            }
            let restored = links::derive_legacy_return(
                text,
                before,
                after,
                &mut link_work,
                preview_space.saturating_sub(text.len()),
                &|target| {
                    let (path, row) = map.path(target);
                    (path, row.is_some())
                },
            )
            .ok_or_else(|| {
                refuse(
                    path,
                    "A note link cannot be derived from the mapping within the review limit.",
                )
            })?;
            if restored == *text {
                continue;
            }
            moved.files[i].links = true;
            moved.changes.extend(
                links::edits(&restored, text)
                    .into_iter()
                    .map(|edit| Change {
                        file: path.clone(),
                        edit,
                        row: Some(i),
                    }),
            );
            restored
        };
        preview_space = preview_space
            .checked_sub(text.len() + restored.len())
            .ok_or_else(|| {
                refuse(
                    path,
                    "The full text of the rewrites exceeds the review limit.",
                )
            })?;
        let digest = crate::update::sha256_hex(restored.as_bytes());
        evidence.push(receipt(
            path,
            "forward-edit",
            &digest,
            &proof.digest,
            text.len() as u64,
        ));
        evidence.push(receipt(
            path,
            "forward-edit-owner",
            &proof.owner,
            &proof.digest,
            0,
        ));
        pinned.insert(path.clone());
        confirmation.edits.push(LegacyMoveEdit {
            current_path: path.clone(),
            return_path: back,
            before: text.clone(),
            after: restored,
        });
    }

    // Old line text is solely a consistency check. The signed edits above came from disk.
    fn signatures(changes: &[Change]) -> Vec<(&Path, &str, &str, &str)> {
        let mut keys: Vec<_> = changes
            .iter()
            .map(|change| {
                (
                    change.file.as_path(),
                    change.edit.kind.as_str(),
                    change.edit.before.as_str(),
                    change.edit.after.as_str(),
                )
            })
            .collect();
        keys.sort();
        keys
    }
    if signatures(&proposed.changes) != signatures(&moved.changes) {
        return Err(refuse(
            library,
            "The journal's link edits do not match the edits derived from the reviewed mapping.",
        ));
    }
    evidence.extend(pinned.iter().map(|path| {
        let resolved = resolution(path);
        receipt(path, PIN, &resolved, &resolved, 0)
    }));
    upgraded.originals = evidence;
    upgraded.moved = Some(moved);
    Ok(Derived {
        review: seen,
        record: upgraded,
        confirmation,
    })
}

fn receipt(path: &Path, name: &str, before: &str, after: &str, len: u64) -> runs::Original {
    runs::Original {
        path: path.to_path_buf(),
        text: name.to_string(),
        sha256: before.to_string(),
        written: after.to_string(),
        len,
        bom: false,
    }
}
