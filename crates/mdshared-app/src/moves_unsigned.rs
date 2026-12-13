//! Explicit recovery of old, unsigned move journals. The journal proposes paths.
//! Only live evidence and destination-only edits derived from those paths are signed.

use super::*;

const PIN: &str = "legacy-resolved-path";
const REVIEW_BYTES: u64 = 64 * 1024 * 1024;

pub(super) fn pins_paths(record: &Record) -> bool {
    record.originals.iter().any(|entry| entry.text == PIN)
}

fn resolution(path: &Path) -> String {
    let resolved = crate::paths::comparable(path);
    crate::update::sha256_hex(resolved.as_os_str().as_encoded_bytes())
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
) -> (LegacyMoveReview, Option<Record>) {
    match derive(record, library, chosen_root) {
        Ok(ready) => (ready.review, Some(ready.record)),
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
    let home = if old_library.is_some() {
        upgraded.group.file.clear();
        upgraded.group.home.clear();
        None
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
        let home = runs::declared_home(group, &live).map(|home| canon(&home));
        if root != live && (home.as_ref() != Some(&root) || !root.is_dir()) {
            return Err(refuse(
                &root,
                "The chosen folder is outside the current library and its declared group folder.",
            ));
        }
        upgraded.group.home = home.clone().unwrap_or_default();
        home
    };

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
            || !move_parent_inside(&to, &live, home.as_deref())
            || (file.kind == FileKind::Library
                && (old_library.is_none()
                    || from.parent() != Some(&root)
                    || to.parent() != Some(&live)))
            || (file.kind == FileKind::Note
                && (from.parent() == Some(&root) && (root == live || old_library.is_some())
                    || to.parent() == Some(&live)))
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
    moved.emptied.extend(folders);

    let map = Mapping {
        pairs: moved
            .files
            .iter()
            .enumerate()
            .map(|(i, file)| (i, file.to.clone(), file.from.clone()))
            .collect(),
        dirs: old_library.map(|old| (live.clone(), old)),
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
    for file in &moved.files {
        to_read.entry(file.to.clone()).or_insert(false);
    }
    let mut left = REVIEW_BYTES;
    let mut owners = BTreeSet::new();
    let mut snapshots = BTreeMap::new();
    for (path, group) in to_read {
        let limit = if group {
            library::MAX_FILE_BYTES as u64
        } else {
            links::RECOVERY_TEXT_MAX
        };
        let (proof, bytes) = Proof::read_bytes(&path, limit.min(left)).ok_or_else(|| {
            refuse(
                &path,
                "The file exceeds the review limit or its identity cannot be verified.",
            )
        })?;
        left -= bytes.len() as u64;
        if !owners.insert(proof.owner.clone()) {
            return Err(refuse(
                &path,
                "Two reviewed paths have the same file identity.",
            ));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| refuse(&path, "The note or group is not UTF-8."))?;
        snapshots.insert(path, (proof, text, group));
    }

    let mut seen = LegacyMoveReview::default();
    let mut evidence = Vec::new();
    for file in &mut moved.files {
        let (proof, text, _) = &snapshots[&file.to];
        if !proof.digest.eq_ignore_ascii_case(&file.sha256) {
            return Err(refuse(
                &file.to,
                "The file no longer matches the reviewed move digest.",
            ));
        }
        seen.files.push(file_pair(file, Some(proof)));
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
    for (path, (proof, text, group)) in &snapshots {
        let (back, own) = map.path(path);
        let (before, after) = (
            path.parent().unwrap_or(Path::new("")),
            back.parent().unwrap_or(Path::new("")),
        );
        let restored = if *group {
            let Some(planned) =
                plan_edits(text, before, after, &map, &[], own).map_err(|e| refuse(path, &e))?
            else {
                continue;
            };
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
            let restored = links::derive_legacy_return(text, before, after, &|target| {
                let (path, row) = map.path(target);
                (path, row.is_some())
            })
            .ok_or_else(|| refuse(path, "A note link cannot be derived from the mapping."))?;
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
    }

    // Old line text is solely a consistency check. The signed edits above came from disk.
    let signatures = |changes: &[Change]| {
        let mut keys: Vec<_> = changes
            .iter()
            .map(|change| {
                (
                    change.file.clone(),
                    change.edit.kind.as_str(),
                    change.edit.before.clone(),
                    change.edit.after.clone(),
                )
            })
            .collect();
        keys.sort();
        keys
    };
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
