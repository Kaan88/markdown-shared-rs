//! Choose where to find the private registration. Both endpoint locations share
//! one registration per settings directory, not per settings file.

use super::record::{self, Directory};
use super::registration::{self, ClaimError, Discovery, Registration};
use super::settings_dir;
use super::timing::Clock;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn primary_path(settings: &Path) -> PathBuf {
    settings_dir(settings).join("instance-v2")
}

fn primary(settings: &Path, create: bool) -> Option<Directory> {
    if create {
        fs::create_dir_all(settings_dir(settings)).ok()?;
    }
    Directory::open(&primary_path(settings), create)
}

type Base = Option<(PathBuf, bool)>;

fn runtime<'a>(
    settings: &'a Path,
    bases: &'a [Base],
    create: bool,
    open: impl Fn(&Path, bool) -> Option<Directory> + 'a,
) -> impl Iterator<Item = Directory> + 'a {
    let name = std::sync::LazyLock::new(|| {
        let folder = crate::paths::comparable(settings_dir(settings));
        let hash = crate::update::sha256_hex(folder.as_os_str().as_encoded_bytes());
        format!("mdshared-instance-v2-{hash}")
    });
    bases
        .iter()
        .flatten()
        .filter(|(base, _)| base.is_absolute())
        .filter_map(move |(base, make_base)| {
            // Verify both the base and child. Holding the Unix base open does not
            // pin its pathname. The system creates the platform runtime base, not us.
            let _base = open(base, create && *make_base)?;
            open(&base.join(name.as_str()), create)
        })
}

pub(super) fn claim(settings: &Path, clock: &dyn Clock) -> Option<(Directory, Registration)> {
    claim_at(settings, &record::runtime_bases(), |dir| {
        registration::claim(dir, clock)
    })
}

fn claim_at(
    settings: &Path,
    bases: &[Base],
    mut lock: impl FnMut(&Directory) -> Result<Registration, ClaimError>,
) -> Option<(Directory, Registration)> {
    // If the settings folder has since become usable, do not start alongside a
    // listener still using the runtime directory.
    if runtime(settings, bases, false, Directory::open)
        .any(|dir| !matches!(registration::discover(&dir), Discovery::Absent))
    {
        return None;
    }
    if let Some(dir) = primary(settings, true) {
        let existing = dir.existing_locks();
        match lock(&dir) {
            Ok(registration) => return Some((dir, registration)),
            Err(ClaimError::Unavailable) if dir.clear_for_fallback(existing) => {}
            Err(_) => return None,
        }
    } else if !record::unopened_primary_is_clear(&primary_path(settings)) {
        return None;
    }
    for dir in runtime(settings, bases, true, Directory::open) {
        match lock(&dir) {
            Ok(registration) => return Some((dir, registration)),
            Err(ClaimError::Busy) => return None,
            Err(ClaimError::Unavailable) => {}
        }
    }
    None
}

pub(super) fn discover(settings: &Path) -> Discovery {
    discover_at(settings, &record::runtime_bases())
}

fn discover_at(settings: &Path, bases: &[Base]) -> Discovery {
    if let Some(dir) = primary(settings, false) {
        let state = registration::discover(&dir);
        if !matches!(state, Discovery::Absent) {
            return state;
        }
    }
    runtime(settings, bases, false, Directory::open)
        .map(|dir| registration::discover(&dir))
        .find(|state| !matches!(state, Discovery::Absent))
        .unwrap_or(Discovery::Absent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::single::record::Record;
    use crate::single::timing::SystemClock;
    use std::fs::TryLockError;
    use std::io;

    #[test]
    fn a_lock_error_falls_back_but_contention_never_does() {
        for failing_lock in [1, 2] {
            let root = std::env::temp_dir().join(format!(
                "mdshared-lock-fallback-{}-{failing_lock}",
                std::process::id()
            ));
            fs::create_dir(&root).unwrap();
            let folder = root.join("settings");
            fs::create_dir(&folder).unwrap();
            let first = folder.join("one.ini");
            let second = folder.join("two.ini");
            #[cfg(unix)]
            {
                fs::write(root.join("target.ini"), b"settings").unwrap();
                std::os::unix::fs::symlink(root.join("target.ini"), &first).unwrap();
                std::os::unix::fs::symlink(&folder, root.join("alias")).unwrap();
            }
            let bases = [Some((root.join("runtime"), true))];
            let mut attempts = 0;
            let (dir, registration) = claim_at(&first, &bases, |dir| {
                attempts += 1;
                let mut locks = 0;
                registration::claim_locks(
                    dir,
                    || false,
                    |file| {
                        locks += 1;
                        if attempts == 1 && locks == failing_lock {
                            Err(TryLockError::Error(io::ErrorKind::Unsupported.into()))
                        } else {
                            file.try_lock()
                        }
                    },
                )
            })
            .unwrap();
            assert_eq!(attempts, 2, "a locking error uses the runtime directory");
            assert!(primary(&first, false).is_some(), "primary is private");
            let (held, _) = registration.publish(&dir, 12345).unwrap();
            let ready = |settings: &Path| matches!(discover_at(settings, &bases), Discovery::Ready(r) if r.port == 12345);
            assert!(
                ready(&second),
                "different settings names share the endpoint"
            );
            assert!(!ready(&root.join("other/two.ini")));
            #[cfg(unix)]
            {
                fs::remove_file(&first).unwrap();
                fs::write(&first, b"saved").unwrap();
                assert!(ready(&first), "replacing a settings link keeps the key");
                assert!(ready(&root.join("alias/one.ini")), "canonically one folder");
            }
            assert!(claim_at(&second, &bases, |_| panic!("runtime is already held")).is_none());
            drop((held, dir));

            let mut claims = 0;
            assert!(
                claim_at(&first, &bases, |dir| {
                    claims += 1;
                    assert_eq!(claims, 1, "contention must not try the runtime directory");
                    let mut locks = 0;
                    registration::claim_locks(
                        dir,
                        || false,
                        |file| {
                            locks += 1;
                            if locks == failing_lock {
                                Err(TryLockError::WouldBlock)
                            } else {
                                file.try_lock()
                            }
                        },
                    )
                })
                .is_none()
            );
            assert_eq!(claims, 1);
            assert!(
                claim_at(&first, &bases, |dir| registration::claim(dir, &SystemClock)).is_some()
            );
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn a_transient_claim_error_does_not_bypass_a_primary_record_or_live_lock() {
        let root =
            std::env::temp_dir().join(format!("mdshared-live-primary-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let settings = root.join("settings.ini");
        let bases = [Some((root.join("runtime"), true))];
        let primary = primary(&settings, true).unwrap();
        let mut registration = registration::claim(&primary, &SystemClock).unwrap();
        registration.defer(&primary).unwrap();
        let check = || {
            let mut attempts = 0;
            let result = claim_at(&settings, &bases, |dir| {
                attempts += 1;
                registration::claim_locks(
                    dir,
                    || false,
                    |_| Err(TryLockError::Error(io::ErrorKind::Interrupted.into())),
                )
            });
            assert!(result.is_none());
            assert_eq!(attempts, 1);
            assert!(!root.join("runtime").exists());
        };
        check(); // A deferred primary has a held lifetime lock but no record.
        drop(registration);
        Record::publish(&primary, 12345).unwrap();
        check(); // Even without a usable lock, a record is not clearly absent.
        assert!(!record::unopened_primary_is_clear(&primary_path(&settings)));
        drop(primary);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn unix_fallback_rejects_public_linked_and_other_owner_bases() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let root =
            std::env::temp_dir().join(format!("mdshared-runtime-bases-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let settings = root.join("settings.ini");
        let good = root.join("good");
        drop(Directory::open(&good, true).unwrap());
        let public = root.join("public");
        fs::create_dir(&public).unwrap();
        fs::set_permissions(&public, fs::Permissions::from_mode(0o755)).unwrap();
        let link = root.join("link");
        symlink(&good, &link).unwrap();
        for base in [public, link] {
            assert!(
                runtime(&settings, &[Some((base, false))], true, Directory::open)
                    .next()
                    .is_none()
            );
        }
        let bases = [Some((good.clone(), false))];
        assert!(
            runtime(&settings, &bases, true, Directory::open_as_other_owner)
                .next()
                .is_none()
        );
        assert_eq!(good.read_dir().unwrap().count(), 0);
        fs::write(primary_path(&settings), b"not a directory").unwrap();
        let (dir, held) = claim_at(&settings, &bases, |dir| {
            registration::claim(dir, &SystemClock)
        })
        .expect("an owner-only base works");
        let (held, _) = held.publish(&dir, 12345).unwrap();
        assert!(matches!(discover_at(&settings, &bases), Discovery::Ready(r) if r.port == 12345));
        drop((held, dir));
        fs::remove_dir_all(root).unwrap();
    }
}
