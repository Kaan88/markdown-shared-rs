use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use super::mountinfo;
use super::worker::{fallback_volume_for_path, leading_drive_letter, unc_share_root};
use super::*;

fn wait_for(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + timeout;
    while !pred() {
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    true
}

// -----------------------------------------------------------------------------------------------
// Pure model, identity and helper tests (all platforms)
// -----------------------------------------------------------------------------------------------

#[test]
fn drive_bitmask_decodes_letters_in_order_and_ignores_high_bits() {
    assert_eq!(decode_drive_mask(0), Vec::<char>::new());
    // Bit 0 = A, bit 2 = C, bit 25 = Z, bit 26+ ignored.
    let mask = (1 << 0) | (1 << 2) | (1 << 25) | (1 << 26) | (1 << 31);
    assert_eq!(decode_drive_mask(mask), vec!['A', 'C', 'Z']);
}

#[test]
fn drive_letter_and_root_helpers_handle_windows_and_unix_spellings() {
    assert_eq!(drive_letter_of(Path::new(r"C:\")), Some('C'));
    assert_eq!(drive_letter_of(Path::new("c:/")), Some('C'));
    assert_eq!(drive_letter_of(Path::new("d:")), Some('D'));
    assert_eq!(drive_letter_of(Path::new(r"\\?\e:\")), Some('E'));
    assert_eq!(drive_letter_of(Path::new(r"C:\Users")), None);
    assert_eq!(drive_letter_of(Path::new("/mnt/c")), None);
    assert_eq!(drive_letter_of(Path::new("")), None);

    assert_eq!(windows_drive_root('e'), Some(PathBuf::from(r"E:\")));
    assert_eq!(windows_drive_root('5'), None);

    assert_eq!(
        unc_share_root(Path::new(r"\\fileserver\media\albums")),
        Some(r"\\fileserver\media".to_string())
    );
    assert_eq!(
        unc_share_root(Path::new(r"\\?\UNC\nas\backups\2026")),
        Some(r"\\nas\backups".to_string())
    );
    assert_eq!(unc_share_root(Path::new(r"\\?\C:\Windows")), None);
    assert_eq!(unc_share_root(Path::new(r"\\onlyserver")), None);
    assert_eq!(leading_drive_letter(Path::new(r"\\?\f:\sub")), Some('F'));
    assert_eq!(leading_drive_letter(Path::new("/home/user")), None);
}

#[test]
fn space_arithmetic_handles_zero_total_and_available_exceeding_total() {
    let empty = Space {
        total: 0,
        available: 0,
        free: 0,
    };
    assert_eq!(empty.used(), 0);
    assert_eq!(empty.used_fraction(), 0.0);

    let weird = Space {
        total: 100,
        available: 200,
        free: 200,
    };
    assert_eq!(weird.used(), 0);
    assert_eq!(weird.used_fraction(), 0.0);

    let half = Space {
        total: 1_000,
        available: 250,
        free: 300,
    };
    assert_eq!(half.used(), 750);
    assert!((half.used_fraction() - 0.75).abs() < 1e-6);
}

#[test]
fn guid_identity_matches_same_usb_stick_across_different_drive_letters() {
    let mut stick_as_e = Volume::fast(PathBuf::from(r"E:\"), Kind::Removable);
    stick_as_e.label = Some("BACKUP".into());
    stick_as_e.guid = Some(r"\\?\Volume{11111111-2222-3333-4444-555555555555}\".into());
    stick_as_e.status = ProbeStatus::Ready;

    let mut stick_as_f = Volume::fast(PathBuf::from(r"F:\"), Kind::Removable);
    stick_as_f.label = Some("BACKUP".into());
    // Upper/lowercase hex variation must still match.
    stick_as_f.guid = Some(r"\\?\Volume{11111111-2222-3333-4444-555555555555}\".to_uppercase());
    stick_as_f.status = ProbeStatus::Ready;

    let mut different_stick_as_e = Volume::fast(PathBuf::from(r"E:\"), Kind::Removable);
    different_stick_as_e.guid = Some(r"\\?\Volume{aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}\".into());
    different_stick_as_e.status = ProbeStatus::Ready;

    assert!(stick_as_e.same_volume(&stick_as_f));
    assert!(stick_as_e.id().same(&stick_as_f.id()));
    assert!(
        !stick_as_e.same_volume(&different_stick_as_e),
        "a different USB stick on the same letter must not match"
    );

    let current = vec![different_stick_as_e.clone(), stick_as_f.clone()];
    let found = find_same_volume(&current, &stick_as_e).expect("stick found under F:");
    assert_eq!(found.letter, Some('F'));
}

#[test]
fn remote_unc_identity_matches_same_share_across_letters_and_classifies_remote() {
    let mut mapped_y = Volume::fast(PathBuf::from(r"Y:\"), Kind::Unknown);
    mapped_y.remote_target = Some(r"\\nas\Media".into());

    let mut mapped_z = Volume::fast(PathBuf::from(r"Z:\"), Kind::Network);
    mapped_z.remote_target = Some(r"\\NAS\media\".into());

    assert!(
        mapped_y.is_remote(),
        "UNC target classifies drive as remote"
    );
    assert!(mapped_z.is_remote());
    assert!(mapped_y.same_volume(&mapped_z));
    assert!(mapped_y.id().same(&mapped_z.id()));
    assert!(matches!(mapped_y.id(), VolumeId::Remote(_)));
}

#[test]
fn fallback_volume_for_path_classifies_unc_and_drive_paths_without_io() {
    let unc = fallback_volume_for_path(
        Path::new(r"\\dead-nas\share\docs\report.md"),
        ProbeStatus::NotResponding,
    );
    assert_eq!(unc.kind, Kind::Network);
    assert!(unc.is_remote());
    assert_eq!(unc.remote_target.as_deref(), Some(r"\\dead-nas\share"));
    assert_eq!(unc.root, PathBuf::from(r"\\dead-nas\share\"));
    assert_eq!(unc.status, ProbeStatus::NotResponding);

    let local = fallback_volume_for_path(Path::new(r"d:\projects\app"), ProbeStatus::NotResponding);
    assert_eq!(local.root, PathBuf::from(r"D:\"));
    assert_eq!(local.letter, Some('D'));
    assert_eq!(local.status, ProbeStatus::NotResponding);
}

// -----------------------------------------------------------------------------------------------
// Linux /proc/self/mountinfo parsing tests (headless, all platforms)
// -----------------------------------------------------------------------------------------------

#[test]
fn mountinfo_parses_real_lines_octal_escapes_and_filters_pseudo_filesystems() {
    let sample = "\
22 28 0:21 / /sys rw,nosuid,nodev,noexec,relatime shared:7 - sysfs sysfs rw
23 28 0:5 / /proc rw,nosuid,nodev,noexec,relatime shared:12 - proc proc rw
24 28 0:6 / /dev rw,nosuid,relatime shared:2 - devtmpfs udev rw
25 28 0:23 / /run rw,nosuid,nodev,noexec,relatime shared:5 - tmpfs tmpfs rw
28 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw,errors=remount-ro
60 28 7:0 / /snap/core22/100 ro,nodev,relatime shared:20 - squashfs /dev/loop0 ro
71 25 8:17 / /run/media/kaan/USB\\040Stick\\1341 rw,nosuid,nodev shared:30 master:2 - exfat /dev/sdb1 rw
82 28 0:45 / /mnt/nas\\011share rw,relatime - cifs //nas.local/photos\\0402026 rw
83 28 0:46 / /mnt/nfs rw,relatime shared:40 - nfs4 10.0.0.5:/srv/export rw
84 28 11:0 / /media/cdrom ro,relatime - iso9660 /dev/sr0 ro
90 28 8:33 / /mnt/data rw,relatime - ext4 /dev/sdc1 rw
91 90 8:49 / /mnt/data rw,relatime - btrfs /dev/sdd1 rw
malformed line without separator
";

    let entries = mountinfo::parse(sample);
    assert_eq!(entries.len(), 12, "malformed line skipped cleanly");

    let usb = entries
        .iter()
        .find(|e| e.mount_id == 71)
        .expect("USB entry parsed");
    assert_eq!(
        usb.mount_point,
        PathBuf::from(r"/run/media/kaan/USB Stick\1")
    );
    assert_eq!(usb.fs_type, "exfat");
    assert_eq!(usb.source, "/dev/sdb1");

    let nas = entries
        .iter()
        .find(|e| e.mount_id == 82)
        .expect("NAS entry parsed with zero optional fields");
    assert_eq!(nas.mount_point, PathBuf::from("/mnt/nas\tshare"));
    assert_eq!(nas.source, "//nas.local/photos 2026");

    let vols = mountinfo::volumes_from_entries(&entries, |_| None);
    let roots: Vec<&Path> = vols.iter().map(|v| v.root.as_path()).collect();
    assert!(roots.contains(&Path::new("/")));
    assert!(roots.contains(&Path::new(r"/run/media/kaan/USB Stick\1")));
    assert!(roots.contains(&Path::new("/mnt/nas\tshare")));
    assert!(roots.contains(&Path::new("/mnt/nfs")));
    assert!(roots.contains(&Path::new("/media/cdrom")));
    assert!(roots.contains(&Path::new("/mnt/data")));
    assert!(!roots.contains(&Path::new("/proc")));
    assert!(!roots.contains(&Path::new("/sys")));
    assert!(!roots.contains(&Path::new("/dev")));
    assert!(!roots.contains(&Path::new("/run")));
    assert!(!roots.contains(&Path::new("/snap/core22/100")));

    // Check classifications and over-mount shadowing on /mnt/data.
    let by_root = |p: &str| vols.iter().find(|v| v.root == Path::new(p)).unwrap();
    assert_eq!(by_root("/").kind, Kind::Fixed);
    assert_eq!(
        by_root(r"/run/media/kaan/USB Stick\1").kind,
        Kind::Removable
    );
    assert_eq!(by_root("/mnt/nas\tshare").kind, Kind::Network);
    assert_eq!(
        by_root("/mnt/nas\tshare").remote_target.as_deref(),
        Some("//nas.local/photos 2026")
    );
    assert_eq!(by_root("/mnt/nfs").kind, Kind::Network);
    assert_eq!(
        by_root("/mnt/nfs").remote_target.as_deref(),
        Some("10.0.0.5:/srv/export")
    );
    assert_eq!(by_root("/media/cdrom").kind, Kind::Optical);
    assert_eq!(
        by_root("/mnt/data").file_system.as_deref(),
        Some("btrfs"),
        "later mount on the same mount point shadows earlier one"
    );
    assert_eq!(
        vols.iter()
            .filter(|v| v.root == Path::new("/mnt/data"))
            .count(),
        1
    );
}

#[test]
fn mountinfo_mount_for_path_picks_deepest_ancestor_without_prefix_confusion() {
    let sample = "\
1 0 8:1 / / rw - ext4 /dev/sda1 rw
2 1 8:2 / /mnt/data rw - ext4 /dev/sdb1 rw
3 2 8:3 / /mnt/data/sub rw - xfs /dev/sdc1 rw
4 2 8:4 / /mnt/data rw - btrfs /dev/sdd1 rw
";
    let entries = mountinfo::parse(sample);
    assert_eq!(
        mountinfo::mount_for_path(&entries, Path::new("/mnt/data/sub/file.txt"))
            .unwrap()
            .fs_type,
        "xfs"
    );
    assert_eq!(
        mountinfo::mount_for_path(&entries, Path::new("/mnt/data/file.txt"))
            .unwrap()
            .fs_type,
        "btrfs",
        "later mount on /mnt/data wins"
    );
    assert_eq!(
        mountinfo::mount_for_path(&entries, Path::new("/mnt/data2/file.txt"))
            .unwrap()
            .mount_point,
        PathBuf::from("/"),
        "/mnt/data must not match sibling /mnt/data2"
    );
}

// -----------------------------------------------------------------------------------------------
// Cache round-trip and seed_from_cache tests (headless, all platforms)
// -----------------------------------------------------------------------------------------------

#[test]
fn cache_round_trips_all_fields_and_special_characters() {
    let original = vec![
        Volume {
            root: PathBuf::from(r"C:\"),
            letter: Some('C'),
            kind: Kind::Fixed,
            label: Some("OS = 100% Ready\nLine2".into()),
            file_system: Some("NTFS".into()),
            space: Some(Space {
                total: 500_000_000_000,
                available: 120_000_000_000,
                free: 125_000_000_000,
            }),
            guid: Some(r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\".into()),
            remote_target: None,
            status: ProbeStatus::Ready,
        },
        Volume {
            root: PathBuf::from(r"Z:\"),
            letter: Some('Z'),
            kind: Kind::Network,
            label: Some("Media".into()),
            file_system: Some("SMB".into()),
            space: Some(Space {
                total: 4_000_000_000_000,
                available: 1_500_000_000_000,
                free: 1_500_000_000_000,
            }),
            guid: None,
            remote_target: Some(r"\\nas\Media".into()),
            status: ProbeStatus::NotResponding,
        },
        Volume {
            root: PathBuf::from("/mnt/usb"),
            letter: None,
            kind: Kind::Removable,
            label: None,
            file_system: Some("exfat".into()),
            space: None,
            guid: Some("ABCD-1234".into()),
            remote_target: None,
            status: ProbeStatus::Pending,
        },
    ];

    let text = encode_cache(&original);
    let decoded = decode_cache(&text);
    assert_eq!(decoded.len(), original.len());

    for (orig, got) in original.iter().zip(decoded.iter()) {
        assert_eq!(got.root, orig.root);
        assert_eq!(got.letter, orig.letter);
        assert_eq!(got.kind, orig.kind);
        assert_eq!(got.label, orig.label);
        assert_eq!(got.file_system, orig.file_system);
        assert_eq!(got.space, orig.space);
        assert_eq!(got.guid, orig.guid);
        assert_eq!(got.remote_target, orig.remote_target);
        assert_eq!(
            got.status,
            ProbeStatus::Cached,
            "decoded cache entries always start as Cached"
        );
    }
}

#[test]
fn cache_decoder_tolerates_corrupt_hand_edited_and_wrong_version_input() {
    assert!(decode_cache("").is_empty());
    assert!(decode_cache("not a cache file at all\nfoo=bar\n").is_empty());
    assert!(
        decode_cache("[volumes]\nversion=999\n\n[volume]\nroot=C:\\\nkind=fixed\n").is_empty(),
        "unknown future version is ignored"
    );

    let hand_edited = "\
# user comment
[volumes]
version=1

[volume]
# missing root must be skipped
kind=fixed
label=Orphan

[volume]
root=D:\\
kind=bogus_kind
total=not_a_number
available=50
unknown_key=ignored
remote=\\\\server\\share

[volume]
root=E:\\
kind=optical
total=1000
free=250
";
    let decoded = decode_cache(hand_edited);
    assert_eq!(decoded.len(), 2);

    assert_eq!(decoded[0].root, PathBuf::from(r"D:\"));
    assert_eq!(decoded[0].letter, Some('D'));
    assert_eq!(
        decoded[0].kind,
        Kind::Network,
        "remote target infers Network when kind was invalid"
    );
    assert_eq!(decoded[0].space, None);

    assert_eq!(decoded[1].root, PathBuf::from(r"E:\"));
    assert_eq!(decoded[1].kind, Kind::Optical);
    assert_eq!(
        decoded[1].space,
        Some(Space {
            total: 1000,
            available: 250,
            free: 250,
        })
    );
}

#[test]
fn cache_file_write_and_read_round_trip_and_missing_file_is_empty() {
    let dir = std::env::temp_dir().join(format!(
        "mdshared-volumes-cache-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let file = dir.join("volumes.cache");

    assert_eq!(read_cache(&file).unwrap(), Vec::new());

    let mut c = Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed);
    c.label = Some("System".into());
    c.space = Some(Space {
        total: 1000,
        available: 400,
        free: 400,
    });
    write_cache(&file, &[c]).unwrap();

    let loaded = read_cache(&file).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].label.as_deref(), Some("System"));
    assert_eq!(loaded[0].status, ProbeStatus::Cached);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn seed_from_cache_populates_present_drives_and_drops_gone_ones() {
    let fast = vec![
        Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed),
        Volume::fast(PathBuf::from(r"E:\"), Kind::Removable),
    ];
    let mut cached_c = Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed);
    cached_c.label = Some("Windows".into());
    cached_c.guid = Some(r"\\?\Volume{1}\".into());
    cached_c.space = Some(Space {
        total: 100,
        available: 40,
        free: 40,
    });
    cached_c.status = ProbeStatus::Cached;

    let mut cached_gone = Volume::fast(PathBuf::from(r"Z:\"), Kind::Network);
    cached_gone.remote_target = Some(r"\\nas\old".into());
    cached_gone.status = ProbeStatus::Cached;

    let seeded = seed_from_cache(fast, &[cached_c, cached_gone]);
    assert_eq!(seeded.len(), 2);
    assert_eq!(seeded[0].root, PathBuf::from(r"C:\"));
    assert_eq!(seeded[0].label.as_deref(), Some("Windows"));
    assert_eq!(seeded[0].status, ProbeStatus::Cached);
    assert_eq!(seeded[1].root, PathBuf::from(r"E:\"));
    assert_eq!(seeded[1].status, ProbeStatus::Pending);
}

// -----------------------------------------------------------------------------------------------
// Deadline / "not responding" worker tests with fake slow probers (headless, all platforms)
// -----------------------------------------------------------------------------------------------

#[test]
fn volume_probe_delivers_fast_drives_immediately_and_marks_slow_drive_not_responding() {
    let (release_slow_tx, release_slow_rx) = mpsc::channel::<()>();
    let release_slow_rx = Arc::new(std::sync::Mutex::new(release_slow_rx));
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = wakes.clone();

    let fast_vol = Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed);
    let slow_vol = Volume::fast(PathBuf::from(r"Z:\"), Kind::Network);

    let prober = {
        let rx = release_slow_rx.clone();
        Arc::new(move |mut vol: Volume| -> Volume {
            if vol.letter == Some('Z') {
                // Simulate a dead network share hanging past the deadline.
                let guard = rx.lock().unwrap();
                let _ = guard.recv_timeout(Duration::from_secs(5));
            }
            vol.label = Some(format!("Drive {}", vol.letter.unwrap_or('?')));
            vol.file_system = Some("NTFS".into());
            vol.space = Some(Space {
                total: 1000,
                available: 600,
                free: 600,
            });
            vol.status = ProbeStatus::Ready;
            vol
        })
    };

    let probe = VolumeProbe::start_with_prober(
        vec![fast_vol, slow_vol],
        Duration::from_millis(80),
        move || {
            wakes_cb.fetch_add(1, Ordering::Relaxed);
        },
        prober,
    )
    .unwrap();

    // Fast drive C:\ must finish well before the slow drive's deadline.
    let mut got_c = None;
    let ok = wait_for(Duration::from_secs(2), || {
        for v in probe.take() {
            if v.letter == Some('C') {
                got_c = Some(v);
            }
        }
        got_c.is_some()
    });
    assert!(ok, "fast drive C: arrived promptly");
    let c = got_c.unwrap();
    assert_eq!(c.status, ProbeStatus::Ready);
    assert_eq!(c.label.as_deref(), Some("Drive C"));

    // Slow drive Z:\ must time out as NotResponding once its deadline elapses.
    let mut got_z = None;
    let ok = wait_for(Duration::from_secs(2), || {
        for v in probe.take() {
            if v.letter == Some('Z') {
                got_z = Some(v);
            }
        }
        got_z.is_some()
    });
    assert!(ok, "slow drive Z: reported NotResponding at deadline");
    let z = got_z.unwrap();
    assert_eq!(z.status, ProbeStatus::NotResponding);
    assert_eq!(z.kind, Kind::Network);
    assert!(!probe.running(), "probe finishes once deadline expires");
    assert_eq!(probe.pending(), 0);

    // Releasing the hung worker afterwards must not send late wakes or duplicate results.
    let wakes_before = wakes.load(Ordering::Relaxed);
    let _ = release_slow_tx.send(());
    std::thread::sleep(Duration::from_millis(30));
    assert!(probe.take().is_empty());
    assert_eq!(wakes.load(Ordering::Relaxed), wakes_before);
}

#[test]
fn volume_probe_handles_empty_list_and_panicking_worker() {
    let empty = VolumeProbe::start_with_prober(
        Vec::new(),
        Duration::from_millis(50),
        || {},
        Arc::new(|v| v),
    )
    .unwrap();
    assert!(!empty.running());
    assert_eq!(empty.pending(), 0);
    assert!(empty.take().is_empty());

    let probe = VolumeProbe::start_with_prober(
        vec![Volume::fast(PathBuf::from(r"D:\"), Kind::Optical)],
        Duration::from_secs(2),
        || {},
        Arc::new(|_| panic!("simulated worker panic")),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !probe.running()));
    let results = probe.take();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].status, ProbeStatus::Unavailable);
}

#[test]
fn path_volume_query_returns_ready_or_not_responding_at_deadline() {
    // Fast query path.
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = wakes.clone();
    let mut fast = PathVolumeQuery::start_with_prober(
        PathBuf::from(r"C:\Users\demo"),
        Duration::from_secs(2),
        move || {
            wakes_cb.fetch_add(1, Ordering::Relaxed);
        },
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed);
            v.space = Some(Space {
                total: 2000,
                available: 500,
                free: 500,
            });
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert_eq!(fast.path(), Path::new(r"C:\Users\demo"));
    assert!(wait_for(Duration::from_secs(2), || !fast.running()));
    let vol = fast.take().expect("fast path query result");
    assert_eq!(vol.status, ProbeStatus::Ready);
    assert_eq!(vol.space.unwrap().available, 500);
    assert!(fast.take().is_none(), "result taken once");
    assert_eq!(wakes.load(Ordering::Relaxed), 1);

    // Hung network path times out at deadline without blocking.
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let mut slow = PathVolumeQuery::start_with_prober(
        PathBuf::from(r"\\dead-server\share\folder"),
        Duration::from_millis(60),
        || {},
        Box::new(move |_| {
            let _ = gate_rx.recv_timeout(Duration::from_secs(5));
            Volume::fast(PathBuf::from(r"\\dead-server\share\"), Kind::Network)
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !slow.running()));
    let timed_out = slow.take().expect("deadline result");
    assert_eq!(timed_out.status, ProbeStatus::NotResponding);
    assert_eq!(timed_out.kind, Kind::Network);
    assert_eq!(
        timed_out.remote_target.as_deref(),
        Some(r"\\dead-server\share")
    );
    let _ = gate_tx.send(());
}

#[test]
fn event_inbox_deduplicates_coalesces_wakes_and_caps_overflow() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = wakes.clone();
    let inbox = EventInbox::new(Box::new(move || {
        wakes_cb.fetch_add(1, Ordering::Relaxed);
    }));

    let ev = VolumeEvent::Arrived {
        root: Some(PathBuf::from(r"E:\")),
        media: false,
        network: false,
    };
    inbox.push(ev.clone());
    inbox.push(ev.clone());
    assert_eq!(wakes.load(Ordering::Relaxed), 1, "one wake for burst");
    assert_eq!(inbox.take(), vec![ev], "duplicate suppressed");

    // Re-armed after take.
    for i in 0..(MAX_WATCHER_EVENTS + 10) {
        inbox.push(VolumeEvent::Changed {
            root: Some(PathBuf::from(format!("/mnt/v{i}"))),
        });
    }
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
    let drained = inbox.take();
    assert!(drained.len() <= MAX_WATCHER_EVENTS);
    assert!(drained.contains(&VolumeEvent::Changed { root: None }));

    inbox.close();
    inbox.push(VolumeEvent::Changed { root: None });
    assert_eq!(wakes.load(Ordering::Relaxed), 2, "no wake after close");
    assert!(inbox.take().is_empty());
}

#[test]
fn kind_names_round_trip_and_cache_respects_max_volumes_cap() {
    for kind in [
        Kind::Fixed,
        Kind::Removable,
        Kind::Network,
        Kind::Optical,
        Kind::RamDisk,
        Kind::Unknown,
    ] {
        assert_eq!(Kind::from_name(kind.name()), Some(kind));
    }
    assert_eq!(Kind::from_name("not-a-kind"), None);

    let many: Vec<Volume> = (0..(MAX_CACHED_VOLUMES + 20))
        .map(|i| Volume::fast(PathBuf::from(format!("/mnt/v{i}")), Kind::Fixed))
        .collect();
    let encoded = encode_cache(&many);
    let decoded = decode_cache(&encoded);
    assert_eq!(decoded.len(), MAX_CACHED_VOLUMES);
}

#[test]
fn cancelling_probe_and_path_query_stops_immediately_without_waiting_or_waking() {
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let gate_rx = Arc::new(std::sync::Mutex::new(gate_rx));
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = wakes.clone();

    let probe = VolumeProbe::start_with_prober(
        vec![Volume::fast(PathBuf::from(r"Z:\"), Kind::Network)],
        Duration::from_secs(5),
        move || {
            wakes_cb.fetch_add(1, Ordering::Relaxed);
        },
        {
            let rx = gate_rx.clone();
            Arc::new(move |mut v| {
                let _ = rx.lock().unwrap().recv_timeout(Duration::from_secs(5));
                v.status = ProbeStatus::Ready;
                v
            })
        },
    )
    .unwrap();
    assert!(probe.running());
    probe.cancel();
    assert!(!probe.running());
    assert_eq!(probe.pending(), 0);
    assert!(probe.take().is_empty());
    let _ = gate_tx.send(());

    let (p_tx, p_rx) = mpsc::channel::<()>();
    let p_wakes = Arc::new(AtomicUsize::new(0));
    let p_wakes_cb = p_wakes.clone();
    let mut query = PathVolumeQuery::start_with_prober(
        PathBuf::from(r"Z:\folder"),
        Duration::from_secs(5),
        move || {
            p_wakes_cb.fetch_add(1, Ordering::Relaxed);
        },
        Box::new(move |_| {
            let _ = p_rx.recv_timeout(Duration::from_secs(5));
            Volume::fast(PathBuf::from(r"Z:\"), Kind::Network)
        }),
    )
    .unwrap();
    assert!(query.running());
    query.cancel();
    assert!(!query.running());
    assert!(query.take().is_none());
    let _ = p_tx.send(());

    std::thread::sleep(Duration::from_millis(25));
    assert_eq!(wakes.load(Ordering::Relaxed), 0);
    assert_eq!(p_wakes.load(Ordering::Relaxed), 0);
}

// -----------------------------------------------------------------------------------------------
// Windows-only real OS enumeration, probe, single-path query and watcher tests
// -----------------------------------------------------------------------------------------------

#[cfg(windows)]
#[test]
fn windows_fast_enumeration_lists_at_least_one_mounted_drive() {
    let vols = enumerate_fast();
    assert!(
        !vols.is_empty(),
        "a Windows machine has at least one logical drive"
    );
    for vol in &vols {
        assert!(vol.letter.is_some(), "logical drive has a letter: {vol:?}");
        assert_eq!(vol.status, ProbeStatus::Pending);
    }
}

#[cfg(windows)]
#[test]
fn windows_probe_and_path_query_resolve_temp_drive_space_fs_and_guid() {
    let temp = std::env::temp_dir();
    let expected_letter = leading_drive_letter(&temp).expect("temp dir on a drive letter");
    let expected_root = windows_drive_root(expected_letter).unwrap();

    // 1. Per-volume probe on the system/temp drive.
    let fast = enumerate_fast();
    let target = fast
        .into_iter()
        .find(|v| v.letter == Some(expected_letter))
        .expect("temp drive present in enumerate_fast");
    let probe = VolumeProbe::start(vec![target], || {}).unwrap();
    assert!(wait_for(Duration::from_secs(5), || !probe.running()));
    let results = probe.take();
    assert_eq!(results.len(), 1);
    let probed = &results[0];
    assert_eq!(probed.root, expected_root);
    assert_eq!(probed.status, ProbeStatus::Ready);
    assert!(
        probed.file_system.as_deref().is_some_and(|s| !s.is_empty()),
        "probed drive has a file system name: {probed:?}"
    );
    let space = probed.space.expect("probed drive has space");
    assert!(space.total > 0);
    if !probed.is_remote() {
        assert!(
            probed
                .guid
                .as_deref()
                .is_some_and(|g| g.starts_with(r"\\?\Volume{")),
            "local Windows volume has a volume GUID path: {probed:?}"
        );
    }

    // 2. Single-path volume query for Inbound's free-space bar use case.
    let mut query = PathVolumeQuery::start(&temp, || {}).unwrap();
    assert!(wait_for(Duration::from_secs(5), || !query.running()));
    let by_path = query.take().expect("path query returned volume");
    assert_eq!(by_path.status, ProbeStatus::Ready);
    assert!(by_path.space.is_some_and(|s| s.total > 0));
    assert!(
        by_path.same_volume(probed),
        "path query resolves the same volume as the drive probe"
    );
}

#[cfg(windows)]
#[test]
fn windows_volume_watcher_starts_and_drops_cleanly() {
    let watcher = VolumeWatcher::start(|| {}).expect("watcher hidden window starts");
    assert!(watcher.take().is_empty());
    drop(watcher);
}

// -----------------------------------------------------------------------------------------------
// Unix real OS smoke tests (Linux and macOS)
// -----------------------------------------------------------------------------------------------

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn unix_fast_enumeration_and_root_path_query_succeed() {
    let vols = enumerate_fast();
    assert!(
        vols.iter().any(|v| v.root == Path::new("/")),
        "root mount / is present in enumerate_fast: {vols:?}"
    );

    let mut query = PathVolumeQuery::start(Path::new("/"), || {}).unwrap();
    assert!(wait_for(Duration::from_secs(5), || !query.running()));
    let root = query.take().expect("root query result");
    assert_eq!(root.status, ProbeStatus::Ready);
    assert!(root.space.is_some_and(|s| s.total > 0));

    let watcher = VolumeWatcher::start(|| {}).expect("volume watcher starts");
    let _ = watcher.take();
    drop(watcher);
}
