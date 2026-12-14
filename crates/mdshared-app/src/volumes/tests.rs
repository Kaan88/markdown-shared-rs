use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use super::mountinfo;
use super::worker::{
    ProbeRegistry, fallback_volume_for_path, leading_drive_letter, unc_share_root,
};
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
fn find_same_volume_prefers_exact_guid_and_remote_matches_over_earlier_root_fallback() {
    let mut target_stick = Volume::fast(PathBuf::from(r"E:\"), Kind::Removable);
    target_stick.guid = Some(r"\\?\Volume{11111111-2222-3333-4444-555555555555}\".into());

    // An unprobed entry at E:\ sits earlier than the probed stick now at F:\.
    let unprobed_e = Volume::fast(PathBuf::from(r"E:\"), Kind::Removable);
    let mut moved_f = Volume::fast(PathBuf::from(r"F:\"), Kind::Removable);
    moved_f.guid = Some(r"\\?\Volume{11111111-2222-3333-4444-555555555555}\".into());
    moved_f.status = ProbeStatus::Ready;

    let candidates = [unprobed_e, moved_f];
    let found = find_same_volume(&candidates, &target_stick)
        .expect("exact GUID match must win over earlier unprobed root fallback");
    assert_eq!(found.letter, Some('F'));

    // Same priority for remote UNC target over an earlier unprobed drive at Z:\.
    let mut target_share = Volume::fast(PathBuf::from(r"Z:\"), Kind::Network);
    target_share.remote_target = Some(r"\\nas\media".into());

    let unprobed_z = Volume::fast(PathBuf::from(r"Z:\"), Kind::Network);
    let mut mapped_y = Volume::fast(PathBuf::from(r"Y:\"), Kind::Network);
    mapped_y.remote_target = Some(r"\\NAS\Media\".into());
    mapped_y.status = ProbeStatus::Ready;

    let remote_candidates = [unprobed_z, mapped_y];
    let found = find_same_volume(&remote_candidates, &target_share)
        .expect("exact remote match must win over earlier unprobed root fallback");
    assert_eq!(found.letter, Some('Y'));
}

#[test]
fn find_same_volume_prefers_confirmed_identity_over_earlier_cached_identity() {
    // Stick A (GUID G1) moved from E:\ to F:\; Stick B took E:\ and inherited A's cached GUID
    // before E:\ finished probing.
    let mut target_stick_a = Volume::fast(PathBuf::from(r"E:\"), Kind::Removable);
    target_stick_a.guid = Some(r"\\?\Volume{11111111-2222-3333-4444-555555555555}\".into());
    target_stick_a.identity_confirmed = true;
    target_stick_a.status = ProbeStatus::Ready;

    let mut stick_b_cached_at_e = Volume::fast(PathBuf::from(r"E:\"), Kind::Removable);
    stick_b_cached_at_e.merge_cached(&target_stick_a);
    assert!(!stick_b_cached_at_e.identity_confirmed);
    assert_eq!(stick_b_cached_at_e.status, ProbeStatus::Cached);

    let mut stick_a_confirmed_at_f = Volume::fast(PathBuf::from(r"F:\"), Kind::Removable);
    stick_a_confirmed_at_f.guid = target_stick_a.guid.clone();
    stick_a_confirmed_at_f.identity_confirmed = true;
    stick_a_confirmed_at_f.status = ProbeStatus::Ready;

    let list = [stick_b_cached_at_e, stick_a_confirmed_at_f];
    let found = find_same_volume(&list, &target_stick_a)
        .expect("confirmed GUID match at F: must outrank cached GUID at E:");
    assert_eq!(found.letter, Some('F'));
    assert!(found.identity_confirmed);

    // Same for remote target: confirmed match at Y:\ outranks cached match at Z:\.
    let mut target_net = Volume::fast(PathBuf::from(r"Z:\"), Kind::Network);
    target_net.remote_target = Some(r"\\nas\photos".into());
    target_net.identity_confirmed = true;
    target_net.status = ProbeStatus::Ready;

    let mut cached_z = Volume::fast(PathBuf::from(r"Z:\"), Kind::Network);
    cached_z.merge_cached(&target_net);

    let mut confirmed_y = Volume::fast(PathBuf::from(r"Y:\"), Kind::Network);
    confirmed_y.remote_target = Some(r"\\NAS\Photos".into());
    confirmed_y.identity_confirmed = true;
    confirmed_y.status = ProbeStatus::Ready;

    let net_list = [cached_z, confirmed_y];
    let found = find_same_volume(&net_list, &target_net)
        .expect("confirmed remote match at Y: must outrank cached remote at Z:");
    assert_eq!(found.letter, Some('Y'));
    assert!(found.identity_confirmed);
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

#[test]
fn mountinfo_parse_bytes_skips_only_invalid_utf8_lines_and_keeps_valid_mounts() {
    let mut raw = Vec::new();
    raw.extend_from_slice(b"28 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw\n");
    raw.extend_from_slice(b"29 28 8:17 / /mnt/bad");
    raw.push(0xFF);
    raw.extend_from_slice(b"name rw - ext4 /dev/sdb1 rw\n");
    raw.extend_from_slice(b"30 28 8:33 / /mnt/good rw - xfs /dev/sdc1 rw\n");

    let entries = mountinfo::parse_bytes(&raw);
    assert_eq!(
        entries.len(),
        2,
        "only the non-UTF-8 line should be skipped"
    );
    assert_eq!(entries[0].mount_point, PathBuf::from("/"));
    assert_eq!(entries[1].mount_point, PathBuf::from("/mnt/good"));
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
            identity_confirmed: true,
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
            identity_confirmed: false,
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
            identity_confirmed: false,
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

    // Oversized cache file (> MAX_CACHE_BYTES) is rejected with InvalidData before reading.
    let oversized = dir.join("oversized.cache");
    std::fs::write(&oversized, vec![b'a'; MAX_CACHE_BYTES + 1024]).unwrap();
    let err = read_cache(&oversized).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

    // Oversized in-memory text returns an empty list.
    let big_text = format!(
        "[volumes]\nversion=1\n# {}\n",
        "x".repeat(MAX_CACHE_BYTES + 64)
    );
    assert!(decode_cache(&big_text).is_empty());

    // Writer enforces MAX_CACHE_BYTES by dropping whole entries so written files always read back.
    let huge_vols: Vec<Volume> = (0..25)
        .map(|i| {
            let mut v = Volume::fast(PathBuf::from(format!("/mnt/big{i}")), Kind::Fixed);
            v.label = Some("L".repeat(20 * 1024));
            v
        })
        .collect();
    let encoded = encode_cache(&huge_vols);
    assert!(
        encoded.len() <= MAX_CACHE_BYTES,
        "encoded cache must never exceed MAX_CACHE_BYTES ({} > {})",
        encoded.len(),
        MAX_CACHE_BYTES
    );
    let capped_file = dir.join("capped.cache");
    write_cache(&capped_file, &huge_vols).unwrap();
    let round_tripped = read_cache(&capped_file).expect("written cache must always read back");
    assert!(!round_tripped.is_empty());
    assert!(round_tripped.len() < huge_vols.len());
    assert!(
        round_tripped
            .iter()
            .all(|v| v.label.as_deref().is_some_and(|l| l.len() == 20 * 1024))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn seed_from_cache_ignores_cached_entry_when_drive_kind_changed() {
    // Yesterday E: was a mapped network share; today E: is a removable USB stick.
    let mut cached_net = Volume::fast(PathBuf::from(r"E:\"), Kind::Network);
    cached_net.label = Some("NAS Backup".into());
    cached_net.remote_target = Some(r"\\nas\backup".into());
    cached_net.status = ProbeStatus::Cached;

    let fresh_usb = Volume::fast(PathBuf::from(r"E:\"), Kind::Removable);
    let seeded = seed_from_cache(vec![fresh_usb], &[cached_net]);
    assert_eq!(seeded.len(), 1);
    assert_eq!(
        seeded[0].kind,
        Kind::Removable,
        "fresh kind wins over cache"
    );
    assert_eq!(seeded[0].remote_target, None);
    assert_eq!(seeded[0].label, None);
    assert_eq!(seeded[0].status, ProbeStatus::Pending);

    // Reverse case: yesterday E: was a USB stick with a GUID; today E: is a mapped network drive.
    let mut cached_usb = Volume::fast(PathBuf::from(r"E:\"), Kind::Removable);
    cached_usb.guid = Some(r"\\?\Volume{11111111-2222-3333-4444-555555555555}\".into());
    cached_usb.status = ProbeStatus::Cached;

    let fresh_net = Volume::fast(PathBuf::from(r"E:\"), Kind::Network);
    let seeded = seed_from_cache(vec![fresh_net], &[cached_usb]);
    assert_eq!(seeded.len(), 1);
    assert_eq!(seeded[0].kind, Kind::Network);
    assert_eq!(
        seeded[0].guid, None,
        "stale GUID must not seed a network drive"
    );
    assert_eq!(seeded[0].status, ProbeStatus::Pending);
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
    let inbox = EventInbox::new_detached(Box::new(move || {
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

#[test]
fn repeated_refreshes_against_stalled_share_reuse_one_thread_and_drop_abandoned_wakes() {
    let registry = ProbeRegistry::new(4, 1);
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = Arc::new(std::sync::Mutex::new(release_rx));
    let prober_calls = Arc::new(AtomicUsize::new(0));

    let make_prober = || {
        let rx = release_rx.clone();
        let calls = prober_calls.clone();
        Arc::new(move |mut vol: Volume| -> Volume {
            calls.fetch_add(1, Ordering::Relaxed);
            let _ = rx.lock().unwrap().recv_timeout(Duration::from_secs(5));
            vol.status = ProbeStatus::Ready;
            vol
        })
    };

    // Refresh #1: capture a sentinel in the wake closure so we can verify it is dropped once the
    // batch times out and is dropped, even while the hung OS call is still blocked.
    let wake_sentinel = Arc::new(());
    let sentinel_in_wake = wake_sentinel.clone();
    let probe1 = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![Volume::fast(PathBuf::from(r"Z:\"), Kind::Network)],
        Duration::from_millis(40),
        move || {
            let _keep = &sentinel_in_wake;
        },
        make_prober(),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !probe1.running()));
    let out1 = probe1.take();
    assert_eq!(out1.len(), 1);
    assert_eq!(out1[0].status, ProbeStatus::NotResponding);
    drop(probe1);

    // Wait briefly for the watchdog thread to exit; the hung probe thread must NOT retain wake.
    assert!(
        wait_for(Duration::from_secs(2), || Arc::strong_count(&wake_sentinel)
            == 1),
        "abandoned hung probe thread must not retain the batch or wake closure"
    );
    assert_eq!(
        registry.live_thread_count(),
        1,
        "hung thread still holds its process-wide slot until it returns"
    );

    // Refreshes #2 and #3 against the same stalled Z:\ must reuse the existing in-flight probe
    // instead of spawning additional hung threads.
    for _ in 0..2 {
        let probe = VolumeProbe::start_with_registry(
            registry.clone(),
            vec![Volume::fast(PathBuf::from(r"Z:\"), Kind::Network)],
            Duration::from_millis(30),
            || {},
            make_prober(),
        )
        .unwrap();
        assert!(wait_for(Duration::from_secs(2), || !probe.running()));
        let out = probe.take();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].status, ProbeStatus::NotResponding);
        assert_eq!(prober_calls.load(Ordering::Relaxed), 1);
        assert_eq!(registry.live_thread_count(), 1);
    }

    // Once the stuck share finally returns, the single live thread releases its slot.
    let _ = release_tx.send(());
    assert!(
        wait_for(Duration::from_secs(2), || registry.live_thread_count() == 0),
        "slot is released once the hung thread exits"
    );
    assert_eq!(registry.in_flight_count(), 0);
}

#[test]
fn dead_remote_shares_do_not_starve_local_drives_and_large_batches_queue_cleanly() {
    // 4 total slots, 1 reserved for local => at most 3 remote threads may run concurrently.
    let registry = ProbeRegistry::new(4, 1);
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let gate = Arc::new(std::sync::Mutex::new(gate_rx));

    // Saturate all 3 remote slots using both VolumeProbe and PathVolumeQuery.
    let mut blocked_batches = Vec::new();
    for share in [r"\\dead1\s\", r"\\dead2\s\"] {
        let g = gate.clone();
        let p = VolumeProbe::start_with_registry(
            registry.clone(),
            vec![Volume::fast(PathBuf::from(share), Kind::Network)],
            Duration::from_secs(5),
            || {},
            Arc::new(move |mut v| {
                let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(5));
                v.status = ProbeStatus::Ready;
                v
            }),
        )
        .unwrap();
        blocked_batches.push(p);
    }
    let blocked_path = {
        let g = gate.clone();
        PathVolumeQuery::start_with_registry(
            registry.clone(),
            PathBuf::from(r"\\dead3\s\folder"),
            Duration::from_secs(5),
            || {},
            Box::new(move |_| {
                let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(5));
                Volume::fast(PathBuf::from(r"\\dead3\s\"), Kind::Network)
            }),
        )
        .unwrap()
    };
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 3
    }));

    // A 4th remote share must queue rather than taking the reserved local slot.
    let extra_remote = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![Volume::fast(PathBuf::from(r"\\dead4\s\"), Kind::Network)],
        Duration::from_millis(60),
        || {},
        Arc::new(|mut v| {
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert_eq!(
        registry.live_thread_count(),
        3,
        "4th remote share must not consume the local reserve"
    );

    // Meanwhile, a healthy batch of 10 local drives (exceeding both the 1 remaining slot and the
    // total cap of 4!) AND a local PathVolumeQuery must all complete as Ready via queueing.
    let local_vols: Vec<Volume> = (0..10)
        .map(|i| Volume::fast(PathBuf::from(format!("/local/vol{i}")), Kind::Fixed))
        .collect();
    let local_batch = VolumeProbe::start_with_registry(
        registry.clone(),
        local_vols,
        Duration::from_secs(2),
        || {},
        Arc::new(|mut v| {
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !local_batch.running()));
    let local_results = local_batch.take();
    assert_eq!(local_results.len(), 10);
    assert!(
        local_results.iter().all(|v| v.status == ProbeStatus::Ready),
        "all queued local drives complete as Ready even while remote slots are saturated"
    );

    registry.record_snapshot(&[Volume::fast(PathBuf::from("/local"), Kind::Fixed)]);
    let mut local_path = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/local"),
        Duration::from_secs(2),
        || {},
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from("/local"), Kind::Fixed);
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !local_path.running()));
    assert_eq!(local_path.take().unwrap().status, ProbeStatus::Ready);

    // The 4th remote share timed out cleanly while remote slots stayed saturated.
    assert!(wait_for(Duration::from_secs(2), || !extra_remote.running()));
    assert_eq!(extra_remote.take()[0].status, ProbeStatus::NotResponding);

    // Release all 3 blocked remote workers so threads exit cleanly.
    drop(blocked_batches);
    drop(blocked_path);
    for _ in 0..3 {
        let _ = gate_tx.send(());
    }
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn many_paths_on_stalled_nfs_usb_or_optical_mounts_cap_per_volume_and_preserve_fixed_reserve() {
    // 4 total slots, 1 reserved for known Kind::Fixed => 3 non-reserved slots.
    let registry = ProbeRegistry::new(4, 1);
    registry.record_snapshot(&[
        Volume::fast(PathBuf::from("/"), Kind::Fixed),
        Volume::fast(PathBuf::from("/mnt/nas"), Kind::Network),
        Volume::fast(PathBuf::from(r"E:\"), Kind::Removable),
        Volume::fast(PathBuf::from(r"D:\"), Kind::Optical),
    ]);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let gate = Arc::new(std::sync::Mutex::new(gate_rx));
    let mut held = Vec::new();

    // 15 different directories on one stalled NFS mount must occupy at most 1 thread.
    for i in 0..15 {
        let g = gate.clone();
        let q = PathVolumeQuery::start_with_registry(
            registry.clone(),
            PathBuf::from(format!("/mnt/nas/dir{i}")),
            Duration::from_secs(5),
            || {},
            Box::new(move |_| {
                let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(5));
                Volume::fast(PathBuf::from("/mnt/nas"), Kind::Network)
            }),
        )
        .unwrap();
        held.push(q);
    }
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == MAX_PATH_PROBES_PER_ENCLOSING
    }));
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(
        registry.live_thread_count(),
        MAX_PATH_PROBES_PER_ENCLOSING,
        "multiple paths on one stalled NFS mount must be capped at MAX_PATH_PROBES_PER_ENCLOSING"
    );

    // Stalled USB (E:\) and stalled optical (D:\) share the remaining non-reserved slot (total = 3).
    for path in [r"E:\sub1", r"E:\sub2", r"D:\track1", r"D:\track2"] {
        let g = gate.clone();
        let q = PathVolumeQuery::start_with_registry(
            registry.clone(),
            PathBuf::from(path),
            Duration::from_secs(5),
            || {},
            Box::new(move |_| {
                let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(5));
                Volume::fast(PathBuf::from(r"E:\"), Kind::Removable)
            }),
        )
        .unwrap();
        held.push(q);
    }
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 3
    }));

    // An unclassified Windows drive letter (not in snapshot) goes to the non-reserved pool and
    // must NOT consume the fixed-local reserve.
    let mut unclassified = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"X:\unknown\dir"),
        Duration::from_millis(50),
        || {},
        Box::new(|_| Volume::fast(PathBuf::from(r"X:\"), Kind::Unknown)),
    )
    .unwrap();
    assert_eq!(registry.live_thread_count(), 3);

    // Known fixed-local exact root `/` MUST still succeed immediately via the fixed-local reserve!
    let mut fixed = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/"),
        Duration::from_secs(2),
        || {},
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from("/"), Kind::Fixed);
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !fixed.running()));
    assert_eq!(fixed.take().unwrap().status, ProbeStatus::Ready);

    // Unclassified query timed out cleanly without starving fixed-local.
    assert!(wait_for(Duration::from_secs(2), || !unclassified.running()));
    assert_eq!(
        unclassified.take().unwrap().status,
        ProbeStatus::NotResponding
    );

    drop(held);
    for _ in 0..3 {
        let _ = gate_tx.send(());
    }
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn replacement_drive_on_same_letter_never_spawns_second_thread_and_discards_obsolete_result() {
    let registry = ProbeRegistry::new(4, 1);
    registry.record_snapshot(&[Volume::fast(PathBuf::from(r"E:\"), Kind::Network)]);

    let (old_gate_tx, old_gate_rx) = mpsc::channel::<()>();
    let old_gate = Arc::new(std::sync::Mutex::new(old_gate_rx));

    // Old mapped network share probe on E:\ hangs past its deadline.
    let old_probe = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![Volume::fast(PathBuf::from(r"E:\"), Kind::Network)],
        Duration::from_millis(40),
        || {},
        {
            let g = old_gate.clone();
            Arc::new(move |mut v| {
                let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(5));
                v.remote_target = Some(r"\\dead-nas\old".into());
                v.identity_confirmed = true;
                v.status = ProbeStatus::Ready;
                v
            })
        },
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !old_probe.running()));
    assert_eq!(old_probe.take()[0].status, ProbeStatus::NotResponding);
    assert_eq!(registry.live_thread_count(), 1);

    // Mapping removed, USB stick takes E:\ (Kind::Removable => generation bumped).
    registry.record_snapshot(&[Volume::fast(PathBuf::from(r"E:\"), Kind::Removable)]);

    // While the old thread on E:\ is STILL stuck, a new probe with a short deadline must NOT
    // spawn a second thread and must NOT attach to the obsolete network probe.
    let blocked_new = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![Volume::fast(PathBuf::from(r"E:\"), Kind::Removable)],
        Duration::from_millis(40),
        || {},
        Arc::new(|mut v| {
            v.guid = Some(r"\\?\Volume{99999999-aaaa-bbbb-cccc-dddddddddddd}\".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert_eq!(
        registry.live_thread_count(),
        1,
        "at most one live OS thread per physical root across generations"
    );
    assert!(wait_for(Duration::from_secs(2), || !blocked_new.running()));
    assert_eq!(blocked_new.take()[0].status, ProbeStatus::NotResponding);

    // Start a waiting replacement probe, then release the old network probe: the old probe's
    // stale result is discarded and the waiting replacement probe immediately runs on the freed
    // slot and returns Ready with the USB GUID.
    let waiting_new = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![Volume::fast(PathBuf::from(r"E:\"), Kind::Removable)],
        Duration::from_secs(2),
        || {},
        Arc::new(|mut v| {
            v.guid = Some(r"\\?\Volume{99999999-aaaa-bbbb-cccc-dddddddddddd}\".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert_eq!(registry.live_thread_count(), 1);

    let _ = old_gate_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || !waiting_new.running()));
    let got = waiting_new.take();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].status, ProbeStatus::Ready);
    assert_eq!(got[0].kind, Kind::Removable);
    assert_eq!(got[0].remote_target, None);
    assert!(got[0].guid.is_some());
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn changed_root_none_events_and_refreshes_never_exceed_one_thread_per_stalled_root() {
    let registry = ProbeRegistry::new(8, 2);
    registry.record_snapshot(&[Volume::fast(PathBuf::from(r"Z:\"), Kind::Network)]);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let gate = Arc::new(std::sync::Mutex::new(gate_rx));
    let calls = Arc::new(AtomicUsize::new(0));

    let make_prober = || {
        let g = gate.clone();
        let c = calls.clone();
        Arc::new(move |mut v: Volume| {
            c.fetch_add(1, Ordering::Relaxed);
            let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(5));
            v.status = ProbeStatus::Ready;
            v
        })
    };

    let first = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![Volume::fast(PathBuf::from(r"Z:\"), Kind::Network)],
        Duration::from_millis(30),
        || {},
        make_prober(),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !first.running()));
    assert_eq!(first.take()[0].status, ProbeStatus::NotResponding);
    assert_eq!(registry.live_thread_count(), 1);

    // Flood Changed { root: None } events + repeated refreshes: unchanged Z:\ must NEVER bump
    // generation or spawn additional threads.
    for _ in 0..10 {
        registry.notify_event(&VolumeEvent::Changed { root: None });
        registry.notify_event(&VolumeEvent::Changed { root: None });
        registry.record_snapshot(&[Volume::fast(PathBuf::from(r"Z:\"), Kind::Network)]);
        let p = VolumeProbe::start_with_registry(
            registry.clone(),
            vec![Volume::fast(PathBuf::from(r"Z:\"), Kind::Network)],
            Duration::from_millis(20),
            || {},
            make_prober(),
        )
        .unwrap();
        assert_eq!(registry.live_thread_count(), 1);
        assert!(wait_for(Duration::from_secs(2), || !p.running()));
        assert_eq!(p.take()[0].status, ProbeStatus::NotResponding);
    }
    assert_eq!(calls.load(Ordering::Relaxed), 1);

    let _ = gate_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn same_kind_network_replacement_discards_mismatched_remote_target_and_allows_fresh_probe() {
    let registry = ProbeRegistry::new(4, 1);
    let mut old_z = Volume::fast(PathBuf::from(r"Z:\"), Kind::Network);
    old_z.remote_target = Some(r"\\nas\old".into());
    registry.record_snapshot(&[old_z.clone()]);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let gate = Arc::new(std::sync::Mutex::new(gate_rx));

    // Old Z:\ (\\nas\old) probe hangs.
    let old_probe = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![old_z],
        Duration::from_secs(2),
        || {},
        {
            let g = gate.clone();
            Arc::new(move |mut v| {
                let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(5));
                v.remote_target = Some(r"\\nas\old".into());
                v.identity_confirmed = true;
                v.status = ProbeStatus::Ready;
                v
            })
        },
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 1
    }));

    // Same-kind replacement: Z:\ is still Kind::Network, but now expects \\nas\new.
    let mut new_z = Volume::fast(PathBuf::from(r"Z:\"), Kind::Network);
    new_z.remote_target = Some(r"\\nas\new".into());
    let waiter = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![new_z.clone()],
        Duration::from_secs(2),
        || {},
        Arc::new(|mut v| {
            v.remote_target = Some(r"\\nas\new".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    // Still at most 1 live thread on Z:\!
    assert_eq!(registry.live_thread_count(), 1);

    // Release old thread returning \\nas\old: waiter expecting \\nas\new must discard it
    // (Unavailable, NOT Ready with \\nas\old).
    let _ = gate_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || !waiter.running()));
    let out = waiter.take();
    assert_eq!(out.len(), 1);
    assert_eq!(
        out[0].status,
        ProbeStatus::Unavailable,
        "stale remote_target from same-kind replacement must be discarded"
    );
    drop(old_probe);
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));

    // Now that the slot is free, a fresh probe for Z:\ succeeds with \\nas\new.
    let fresh = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![new_z],
        Duration::from_secs(2),
        || {},
        Arc::new(|mut v| {
            v.remote_target = Some(r"\\nas\new".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !fresh.running()));
    let got = fresh.take();
    assert_eq!(got[0].status, ProbeStatus::Ready);
    assert_eq!(got[0].remote_target.as_deref(), Some(r"\\nas\new"));
}

#[test]
fn windows_nested_mount_beats_drive_letter_survives_fast_enum_and_uncertain_path_does_not_block_c()
{
    let registry = ProbeRegistry::new(4, 1);
    registry.record_snapshot(&[Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed)]);

    // Probe a nested NTFS mount point under C:\; the registry learns `C:\mnt\archive\`.
    let mut learn = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"C:\mnt\archive\photos\a.jpg"),
        Duration::from_secs(2),
        || {},
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from(r"C:\mnt\archive\"), Kind::Removable);
            v.guid = Some(r"\\?\Volume{nested-1}\".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !learn.running()));
    assert_eq!(learn.take().unwrap().status, ProbeStatus::Ready);

    // Nested mount root must beat drive-letter C:\, while sibling C:\mnt\archive2 matches C:\.
    assert_eq!(
        registry.longest_match_root(Path::new(r"C:\mnt\archive\sub\b.jpg")),
        Some(PathBuf::from(r"C:\mnt\archive\"))
    );
    assert_eq!(
        registry.longest_match_root(Path::new(r"C:\mnt\archive2\c.jpg")),
        Some(PathBuf::from(r"C:\"))
    );

    // Subsequent drive-letter `enumerate_fast()` keeps the learned nested mount while C:\ stays.
    registry.record_snapshot(&[Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed)]);
    assert_eq!(
        registry.longest_match_root(Path::new(r"C:\mnt\archive\sub\b.jpg")),
        Some(PathBuf::from(r"C:\mnt\archive\"))
    );

    // A stalled uncertain path query under C:\ (`C:\mnt\unknown\file`) runs under its own path
    // key in the non-reserved pool and must NOT take C:\'s slot.
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let uncertain = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"C:\mnt\unknown\file"),
        Duration::from_secs(5),
        || {},
        Box::new(move |_| {
            let _ = gate_rx.recv_timeout(Duration::from_secs(5));
            Volume::fast(PathBuf::from(r"C:\mnt\unknown\"), Kind::Network)
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 1
    }));

    // Probing C:\ itself must still succeed immediately without being blocked by the uncertain
    // path query.
    let c_probe = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed)],
        Duration::from_secs(2),
        || {},
        Arc::new(|mut v| {
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !c_probe.running()));
    assert_eq!(c_probe.take()[0].status, ProbeStatus::Ready);

    drop(uncertain);
    let _ = gate_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn cache_seeded_fixed_drive_keeps_fixed_local_reserve_under_48_stalled_non_reserved_probes() {
    let registry = ProbeRegistry::new(MAX_CONCURRENT_PROBES, LOCAL_PROBE_RESERVE);
    let mut snapshot = vec![Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed)];
    let mut stalled_shares = Vec::new();
    for i in 0..(MAX_CONCURRENT_PROBES - LOCAL_PROBE_RESERVE) {
        let share = Volume::fast(PathBuf::from(format!(r"\\dead{i}\s\")), Kind::Network);
        snapshot.push(share.clone());
        stalled_shares.push(share);
    }
    registry.record_snapshot(&snapshot);

    // Saturate all 48 non-reserved slots with stalled network probes.
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let gate = Arc::new(std::sync::Mutex::new(gate_rx));
    let stalled = VolumeProbe::start_with_registry(
        registry.clone(),
        stalled_shares,
        Duration::from_secs(5),
        || {},
        {
            let g = gate.clone();
            Arc::new(move |mut v| {
                let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(5));
                v.status = ProbeStatus::Ready;
                v
            })
        },
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(3), || {
        registry.live_thread_count() == MAX_CONCURRENT_PROBES - LOCAL_PROBE_RESERVE
    }));

    // Cache-seed C:\ (status becomes ProbeStatus::Cached, kind stays Kind::Fixed matching live
    // snapshot): it must STILL get a reserved Fixed-local slot and complete immediately.
    let mut cached_c = Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed);
    cached_c.label = Some("Windows".into());
    cached_c.status = ProbeStatus::Cached;
    let seeded = seed_from_cache(
        vec![Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed)],
        &[cached_c],
    );
    assert_eq!(seeded[0].status, ProbeStatus::Cached);

    let c_probe = VolumeProbe::start_with_registry(
        registry.clone(),
        seeded,
        Duration::from_secs(2),
        || {},
        Arc::new(|mut v| {
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !c_probe.running()));
    assert_eq!(c_probe.take()[0].status, ProbeStatus::Ready);

    drop(stalled);
    for _ in 0..(MAX_CONCURRENT_PROBES - LOCAL_PROBE_RESERVE) {
        let _ = gate_tx.send(());
    }
    assert!(wait_for(Duration::from_secs(3), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn uncertain_path_queries_are_capped_per_enclosing_root_and_at_four_overall() {
    let registry = ProbeRegistry::new(MAX_CONCURRENT_PROBES, LOCAL_PROBE_RESERVE);
    registry.record_snapshot(&[
        Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed),
        Volume::fast(PathBuf::from(r"D:\"), Kind::Fixed),
        Volume::fast(PathBuf::from(r"E:\"), Kind::Removable),
        Volume::fast(PathBuf::from(r"F:\"), Kind::Fixed),
        Volume::fast(PathBuf::from(r"G:\"), Kind::Fixed),
        Volume::fast(PathBuf::from(r"H:\"), Kind::Fixed),
        Volume::fast(PathBuf::from(r"I:\"), Kind::Fixed),
        Volume::fast(PathBuf::from(r"Z:\"), Kind::Network),
    ]);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let gate = Arc::new(std::sync::Mutex::new(gate_rx));
    let c_calls = Arc::new(AtomicUsize::new(0));

    // Launch 48 stalled uncertain queries under one enclosing root C:\mnt\archive\d0..d47.
    let mut c_queries = Vec::new();
    for i in 0..48 {
        let g = gate.clone();
        let calls = c_calls.clone();
        // Give the first MAX_PATH_PROBES_PER_ENCLOSING queries a long deadline so they hold
        // C:\'s path-pool slots; give the rest a short deadline to confirm queued queries time
        // out cleanly.
        let deadline = if i < MAX_PATH_PROBES_PER_ENCLOSING {
            Duration::from_secs(5)
        } else {
            Duration::from_millis(60)
        };
        let q = PathVolumeQuery::start_with_registry(
            registry.clone(),
            PathBuf::from(format!(r"C:\mnt\archive\d{i}")),
            deadline,
            || {},
            Box::new(move |_| {
                calls.fetch_add(1, Ordering::Relaxed);
                let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(5));
                Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed)
            }),
        )
        .unwrap();
        c_queries.push(q);
    }

    assert!(wait_for(Duration::from_secs(2), || {
        c_calls.load(Ordering::Relaxed) == MAX_PATH_PROBES_PER_ENCLOSING
    }));
    assert_eq!(
        registry.live_thread_count(),
        MAX_PATH_PROBES_PER_ENCLOSING,
        "48 uncertain queries under C:\\ must use at most MAX_PATH_PROBES_PER_ENCLOSING threads"
    );
    assert_eq!(
        registry.live_uncertain_count(),
        MAX_PATH_PROBES_PER_ENCLOSING
    );

    // Wait for the remaining queued C:\ queries to time out as NotResponding.
    for q in &mut c_queries[MAX_PATH_PROBES_PER_ENCLOSING..] {
        assert!(wait_for(Duration::from_secs(2), || !q.running()));
        assert_eq!(q.take().unwrap().status, ProbeStatus::NotResponding);
    }
    assert_eq!(
        c_calls.load(Ordering::Relaxed),
        MAX_PATH_PROBES_PER_ENCLOSING
    );

    // Launch stalled uncertain queries across 5 more distinct enclosing roots: overall live
    // uncertain workers must never exceed MAX_UNCERTAIN_PATH_PROBES (4).
    let mut other_uncertain = Vec::new();
    for letter in ['D', 'F', 'G', 'H', 'I'] {
        let g = gate.clone();
        let q = PathVolumeQuery::start_with_registry(
            registry.clone(),
            PathBuf::from(format!(r"{letter}:\mnt\stalled\sub")),
            Duration::from_secs(5),
            || {},
            Box::new(move |_| {
                let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(5));
                Volume::fast(PathBuf::from(format!(r"{letter}:\")), Kind::Fixed)
            }),
        )
        .unwrap();
        other_uncertain.push(q);
    }

    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_uncertain_count() == MAX_UNCERTAIN_PATH_PROBES
    }));
    assert_eq!(registry.live_thread_count(), MAX_UNCERTAIN_PATH_PROBES);

    // While all 4 uncertain slots are saturated, network, removable, and known-root probes must
    // still get workers immediately and succeed.
    let healthy = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![
            Volume::fast(PathBuf::from(r"Z:\"), Kind::Network),
            Volume::fast(PathBuf::from(r"E:\"), Kind::Removable),
            Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed),
        ],
        Duration::from_secs(2),
        || {},
        Arc::new(|mut v| {
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !healthy.running()));
    let got = healthy.take();
    assert_eq!(got.len(), 3);
    assert!(got.iter().all(|v| v.status == ProbeStatus::Ready));

    drop(c_queries);
    drop(other_uncertain);
    for _ in 0..8 {
        let _ = gate_tx.send(());
    }
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0 && registry.live_uncertain_count() == 0
    }));
}

#[test]
fn distinct_paths_under_one_known_root_serialise_without_sharing_results() {
    let registry = ProbeRegistry::new(8, 2);
    registry.record_snapshot(&[Volume::fast(PathBuf::from("/"), Kind::Fixed)]);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let docs_calls = Arc::new(AtomicUsize::new(0));
    let nas_calls = Arc::new(AtomicUsize::new(0));

    let mut q_docs_1 = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/home/user/docs"),
        Duration::from_secs(2),
        || {},
        {
            let c = docs_calls.clone();
            Box::new(move |_| {
                c.fetch_add(1, Ordering::Relaxed);
                let _ = gate_rx.recv_timeout(Duration::from_secs(5));
                let mut v = Volume::fast(PathBuf::from("/"), Kind::Fixed);
                v.label = Some("Root".into());
                v.status = ProbeStatus::Ready;
                v
            })
        },
    )
    .unwrap();

    assert!(wait_for(Duration::from_secs(2), || {
        docs_calls.load(Ordering::Relaxed) == 1
    }));

    // Same normalised path shares the in-flight query's result.
    let mut q_docs_2 = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/home/user/docs/"),
        Duration::from_secs(2),
        || {},
        {
            let c = docs_calls.clone();
            Box::new(move |_| {
                c.fetch_add(1, Ordering::Relaxed);
                Volume::fast(PathBuf::from("/"), Kind::Fixed)
            })
        },
    )
    .unwrap();

    // Distinct path under the same known root `/` runs independently in the path-query pool (up
    // to 2 live per enclosing root) and never receives `/home/user/docs`'s result.
    let mut q_nas = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/home/user/link-to-nas"),
        Duration::from_secs(2),
        || {},
        {
            let c = nas_calls.clone();
            Box::new(move |_| {
                c.fetch_add(1, Ordering::Relaxed);
                let mut v = Volume::fast(PathBuf::from("/mnt/nas"), Kind::Network);
                v.label = Some("NAS".into());
                v.remote_target = Some("//nas/share".into());
                v.identity_confirmed = true;
                v.status = ProbeStatus::Ready;
                v
            })
        },
    )
    .unwrap();

    // q_nas completes immediately even while q_docs_1 is still gated!
    assert!(wait_for(Duration::from_secs(2), || !q_nas.running()));
    let r_nas = q_nas.take().unwrap();
    assert_eq!(r_nas.label.as_deref(), Some("NAS"));
    assert_eq!(r_nas.root, PathBuf::from("/mnt/nas"));
    assert_eq!(r_nas.kind, Kind::Network);
    assert_eq!(nas_calls.load(Ordering::Relaxed), 1);

    let _ = gate_tx.send(());

    assert!(wait_for(Duration::from_secs(2), || !q_docs_1.running()));
    assert!(wait_for(Duration::from_secs(2), || !q_docs_2.running()));

    let r1 = q_docs_1.take().unwrap();
    let r2 = q_docs_2.take().unwrap();
    assert_eq!(r1.label.as_deref(), Some("Root"));
    assert_eq!(r2.label.as_deref(), Some("Root"));
    assert_eq!(docs_calls.load(Ordering::Relaxed), 1);
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn stalled_link_under_root_does_not_delay_root_volume_probe_or_healthy_local_path() {
    let registry = ProbeRegistry::new(MAX_CONCURRENT_PROBES, LOCAL_PROBE_RESERVE);
    registry.record_snapshot(&[Volume::fast(PathBuf::from("/"), Kind::Fixed)]);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let stalled_link = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/home/user/link-to-dead-share"),
        Duration::from_secs(5),
        || {},
        Box::new(move |_| {
            let _ = gate_rx.recv_timeout(Duration::from_secs(5));
            Volume::fast(PathBuf::from("/mnt/dead"), Kind::Network)
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 1
    }));

    // 1) VolumeProbe for `/` must not be blocked by the stalled path under `/`.
    let root_probe = VolumeProbe::start_with_registry(
        registry.clone(),
        vec![Volume::fast(PathBuf::from("/"), Kind::Fixed)],
        Duration::from_secs(2),
        || {},
        Arc::new(|mut v| {
            v.label = Some("System".into());
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !root_probe.running()));
    let got_root = root_probe.take();
    assert_eq!(got_root.len(), 1);
    assert_eq!(got_root[0].status, ProbeStatus::Ready);

    // 2) Healthy local path `/home/user/docs` must also complete immediately.
    let mut local_q = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/home/user/docs"),
        Duration::from_secs(2),
        || {},
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from("/"), Kind::Fixed);
            v.label = Some("System".into());
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !local_q.running()));
    assert_eq!(local_q.take().unwrap().status, ProbeStatus::Ready);

    drop(stalled_link);
    let _ = gate_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn before_enumeration_stalled_path_does_not_block_healthy_local_path() {
    // Fresh registry with no enumerate_fast() snapshot yet.
    let registry = ProbeRegistry::new(MAX_CONCURRENT_PROBES, LOCAL_PROBE_RESERVE);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let stalled = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/mnt/dead"),
        Duration::from_secs(5),
        || {},
        Box::new(move |_| {
            let _ = gate_rx.recv_timeout(Duration::from_secs(5));
            Volume::fast(PathBuf::from("/mnt/dead"), Kind::Network)
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 1
    }));

    let mut healthy = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/home/user/docs"),
        Duration::from_secs(2),
        || {},
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from("/"), Kind::Fixed);
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !healthy.running()));
    assert_eq!(healthy.take().unwrap().status, ProbeStatus::Ready);

    drop(stalled);
    let _ = gate_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn late_path_result_does_not_overwrite_newer_nested_mount_identity() {
    let registry = ProbeRegistry::new(8, 2);
    registry.record_snapshot(&[Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed)]);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();

    // Query 1 starts before `C:\mnt\archive\` is known (captures C:\'s gen and global gen 1),
    // resolves the old nested volume GUID-OLD, and stalls before returning.
    let mut late_q = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"C:\mnt\archive\photos"),
        Duration::from_secs(2),
        || {},
        Box::new(move |_| {
            let _ = gate_rx.recv_timeout(Duration::from_secs(5));
            let mut v = Volume::fast(PathBuf::from(r"C:\mnt\archive\"), Kind::Removable);
            v.guid = Some(r"\\?\Volume{old-nested}\".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 1
    }));

    // Meanwhile, the nested volume is replaced and a newer query resolves GUID-NEW at
    // `C:\mnt\archive\` (bumping `c:\mnt\archive`'s generation above late_q's global gen).
    let mut newer_q = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"C:\mnt\archive\other"),
        Duration::from_secs(2),
        || {},
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from(r"C:\mnt\archive\"), Kind::Removable);
            v.guid = Some(r"\\?\Volume{new-nested}\".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !newer_q.running()));
    assert_eq!(newer_q.take().unwrap().status, ProbeStatus::Ready);
    assert_eq!(
        registry
            .confirmed_guid_for(Path::new(r"C:\mnt\archive\"))
            .as_deref(),
        Some(r"\\?\Volume{new-nested}\")
    );

    // Release the late query: it must be rejected as stale (Unavailable) and must NOT overwrite
    // the newer confirmed nested-mount identity.
    let _ = gate_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || !late_q.running()));
    assert_eq!(late_q.take().unwrap().status, ProbeStatus::Unavailable);
    assert_eq!(
        registry
            .confirmed_guid_for(Path::new(r"C:\mnt\archive\"))
            .as_deref(),
        Some(r"\\?\Volume{new-nested}\")
    );
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn uncertain_path_succeeds_after_enclosing_drive_removal_and_reinsertion() {
    let registry = ProbeRegistry::new(4, 1);
    registry.record_snapshot(&[Volume::fast(PathBuf::from(r"E:\"), Kind::Fixed)]);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let mut old_q = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"E:\Photos"),
        Duration::from_secs(2),
        || {},
        Box::new(move |_| {
            let _ = gate_rx.recv_timeout(Duration::from_secs(5));
            let mut v = Volume::fast(PathBuf::from(r"E:\"), Kind::Fixed);
            v.label = Some("OldStick".into());
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 1
    }));

    // E:\ is removed and reinserted (bumping E:\'s generation).
    registry.notify_event(&VolumeEvent::Removed {
        root: Some(PathBuf::from(r"E:\")),
        media: false,
        network: false,
    });
    registry.record_snapshot(&[Volume::fast(PathBuf::from(r"E:\"), Kind::Fixed)]);

    // Release the pre-removal query: its result must be discarded as stale.
    let _ = gate_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || !old_q.running()));
    assert_eq!(old_q.take().unwrap().status, ProbeStatus::Unavailable);
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));

    // A new query for E:\Photos captures E:\'s current generation and succeeds cleanly.
    let mut fresh_q = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"E:\Photos"),
        Duration::from_secs(2),
        || {},
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from(r"E:\"), Kind::Fixed);
            v.label = Some("NewStick".into());
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !fresh_q.running()));
    let got = fresh_q.take().unwrap();
    assert_eq!(got.status, ProbeStatus::Ready);
    assert_eq!(got.label.as_deref(), Some("NewStick"));
}

#[test]
fn distinct_path_queries_do_not_grow_last_gen_map() {
    let registry = ProbeRegistry::new(8, 2);
    registry.record_snapshot(&[
        Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed),
        Volume::fast(PathBuf::from("/"), Kind::Fixed),
    ]);
    let before = registry.last_gen_len();
    assert_eq!(before, 2);

    // Many distinct uncertain paths under C:\, known paths under /, and unmapped UNC paths
    // must never insert per-path entries into MountSnapshot::last_gen.
    for i in 0..40 {
        let mut q1 = PathVolumeQuery::start_with_registry(
            registry.clone(),
            PathBuf::from(format!(r"C:\Users\me\folder_{i}")),
            Duration::from_secs(2),
            || {},
            Box::new(|_| {
                let mut v = Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed);
                v.status = ProbeStatus::Ready;
                v
            }),
        )
        .unwrap();
        assert!(wait_for(Duration::from_secs(2), || !q1.running()));
        assert_eq!(q1.take().unwrap().status, ProbeStatus::Ready);

        let mut q2 = PathVolumeQuery::start_with_registry(
            registry.clone(),
            PathBuf::from(format!("/home/user/dir_{i}")),
            Duration::from_secs(2),
            || {},
            Box::new(|_| {
                let mut v = Volume::fast(PathBuf::from("/"), Kind::Fixed);
                v.status = ProbeStatus::Ready;
                v
            }),
        )
        .unwrap();
        assert!(wait_for(Duration::from_secs(2), || !q2.running()));
        assert_eq!(q2.take().unwrap().status, ProbeStatus::Ready);

        let mut q3 = PathVolumeQuery::start_with_registry(
            registry.clone(),
            PathBuf::from(format!(r"\\unseen{i}\share\sub")),
            Duration::from_secs(2),
            || {},
            Box::new(|p| Volume::fast(p.to_path_buf(), Kind::Unknown)),
        )
        .unwrap();
        assert!(wait_for(Duration::from_secs(2), || !q3.running()));
        let _ = q3.take();
    }

    assert_eq!(
        registry.last_gen_len(),
        before,
        "last_gen must only hold durable records for mount roots, never per path"
    );
}

#[test]
fn initial_snapshot_discovery_between_submission_and_completion_delivers_result() {
    let registry = ProbeRegistry::new(8, 2);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let mut q = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/home/user/docs"),
        Duration::from_secs(2),
        || {},
        Box::new(move |_| {
            let _ = gate_rx.recv_timeout(Duration::from_secs(5));
            let mut v = Volume::fast(PathBuf::from("/"), Kind::Fixed);
            v.label = Some("System".into());
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 1
    }));

    // Initial mount-table snapshot arrives while the first path query is still running.
    registry.record_snapshot(&[Volume::fast(PathBuf::from("/"), Kind::Fixed)]);

    let _ = gate_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || !q.running()));
    let got = q.take().unwrap();
    assert_eq!(got.status, ProbeStatus::Ready);
    assert_eq!(got.label.as_deref(), Some("System"));
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn two_concurrent_discoveries_of_same_new_nested_mount_both_succeed() {
    let registry = ProbeRegistry::new(8, 2);
    registry.record_snapshot(&[Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed)]);

    let (gate1_tx, gate1_rx) = mpsc::channel::<()>();
    let (gate2_tx, gate2_rx) = mpsc::channel::<()>();

    let mut q1 = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"C:\mnt\archive\a"),
        Duration::from_secs(2),
        || {},
        Box::new(move |_| {
            let _ = gate1_rx.recv_timeout(Duration::from_secs(5));
            let mut v = Volume::fast(PathBuf::from(r"C:\mnt\archive\"), Kind::Removable);
            v.guid = Some(r"\\?\Volume{same-nested}\".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();

    let mut q2 = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"C:\mnt\archive\b"),
        Duration::from_secs(2),
        || {},
        Box::new(move |_| {
            let _ = gate2_rx.recv_timeout(Duration::from_secs(5));
            let mut v = Volume::fast(PathBuf::from(r"C:\mnt\archive\"), Kind::Removable);
            v.guid = Some(r"\\?\Volume{same-nested}\".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();

    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 2
    }));

    // First query discovers `C:\mnt\archive\`; second concurrent query returns the same identity
    // and must also succeed as Ready instead of being rejected as stale.
    let _ = gate1_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || !q1.running()));
    assert_eq!(q1.take().unwrap().status, ProbeStatus::Ready);

    let _ = gate2_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || !q2.running()));
    assert_eq!(q2.take().unwrap().status, ProbeStatus::Ready);
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn background_snapshot_seeding_dedupes_in_flight_and_retries_after_empty_enumeration() {
    let registry = ProbeRegistry::new(4, 1);

    let (started_tx, started_rx) = mpsc::channel::<()>();
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let second_called = Arc::new(AtomicUsize::new(0));

    // 1) Start a seed worker that will return an empty list (simulating a failed mount read).
    registry.ensure_snapshot_seeded_with(move || {
        let _ = started_tx.send(());
        let _ = gate_rx.recv_timeout(Duration::from_secs(5));
        let _ = done_tx.send(());
        Vec::new()
    });
    assert!(started_rx.recv_timeout(Duration::from_secs(2)).is_ok());

    // 2) While the first seed worker is still active, a second call must not spawn another worker.
    let c = second_called.clone();
    registry.ensure_snapshot_seeded_with(move || {
        c.fetch_add(1, Ordering::Relaxed);
        vec![Volume::fast(PathBuf::from("/"), Kind::Fixed)]
    });
    assert_eq!(second_called.load(Ordering::Relaxed), 0);

    // 3) Let the empty seed worker finish; once it resets to idle, a retry succeeds and latches.
    let _ = gate_tx.send(());
    assert!(done_rx.recv_timeout(Duration::from_secs(2)).is_ok());
    assert!(wait_for(Duration::from_secs(2), || {
        registry
            .ensure_snapshot_seeded_with(|| vec![Volume::fast(PathBuf::from("/"), Kind::Fixed)]);
        registry.is_snapshot_seeded()
    }));
    assert_eq!(
        registry.longest_match_root(Path::new("/home/user")),
        Some(PathBuf::from("/"))
    );

    // 4) Once seeded, further calls are no-ops.
    let after_called = Arc::new(AtomicUsize::new(0));
    let c2 = after_called.clone();
    registry.ensure_snapshot_seeded_with(move || {
        c2.fetch_add(1, Ordering::Relaxed);
        vec![Volume::fast(PathBuf::from("/"), Kind::Fixed)]
    });
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(after_called.load(Ordering::Relaxed), 0);
}

#[test]
fn cross_root_path_query_refines_unconfirmed_fast_enum_kind_but_rejects_confirmed_guid_conflict() {
    let registry = ProbeRegistry::new(8, 2);
    // Fast enumeration on Linux skips sysfs, so a USB drive at `/mnt/archive` starts as
    // preliminary `Kind::Fixed` (unconfirmed).
    registry.record_snapshot(&[
        Volume::fast(PathBuf::from("/"), Kind::Fixed),
        Volume::fast(PathBuf::from("/mnt/archive"), Kind::Fixed),
    ]);

    // A symlink `/home/user/archive-link` lexically matches `/`, resolves `/mnt/archive`, reads
    // sysfs -> `Kind::Removable` with confirmed GUID: must be accepted (not rejected as stale).
    let mut refine_q = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/home/user/archive-link"),
        Duration::from_secs(2),
        || {},
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from("/mnt/archive"), Kind::Removable);
            v.guid = Some("uuid-usb-1".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !refine_q.running()));
    let got = refine_q.take().unwrap();
    assert_eq!(got.status, ProbeStatus::Ready);
    assert_eq!(got.kind, Kind::Removable);
    assert_eq!(got.guid.as_deref(), Some("uuid-usb-1"));
    assert_eq!(
        registry
            .confirmed_guid_for(Path::new("/mnt/archive"))
            .as_deref(),
        Some("uuid-usb-1")
    );

    // Once `/mnt/archive` has a confirmed GUID, a cross-root query returning a conflicting
    // confirmed GUID must still be rejected without overwriting `uuid-usb-1`.
    let mut conflict_q = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from("/home/user/other-archive-link"),
        Duration::from_secs(2),
        || {},
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from("/mnt/archive"), Kind::Removable);
            v.guid = Some("uuid-old-usb".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !conflict_q.running()));
    assert_eq!(conflict_q.take().unwrap().status, ProbeStatus::Unavailable);
    assert_eq!(
        registry
            .confirmed_guid_for(Path::new("/mnt/archive"))
            .as_deref(),
        Some("uuid-usb-1")
    );
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
}

#[test]
fn late_network_result_is_rejected_after_confirmed_removable_replacement() {
    let registry = ProbeRegistry::new(8, 2);
    registry.record_snapshot(&[Volume::fast(PathBuf::from(r"C:\"), Kind::Fixed)]);

    let (gate_tx, gate_rx) = mpsc::channel::<()>();

    // Old network-mount probe stalls with a confirmed UNC target (no GUID).
    let mut late_net = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"C:\mnt\archive\net-file"),
        Duration::from_secs(2),
        || {},
        Box::new(move |_| {
            let _ = gate_rx.recv_timeout(Duration::from_secs(5));
            let mut v = Volume::fast(PathBuf::from(r"C:\mnt\archive\"), Kind::Network);
            v.remote_target = Some(r"\\nas\old".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 1
    }));

    // Newer probe confirms a replacement removable drive with a GUID (no remote_target).
    let mut newer_usb = PathVolumeQuery::start_with_registry(
        registry.clone(),
        PathBuf::from(r"C:\mnt\archive\usb-file"),
        Duration::from_secs(2),
        || {},
        Box::new(|_| {
            let mut v = Volume::fast(PathBuf::from(r"C:\mnt\archive\"), Kind::Removable);
            v.guid = Some(r"\\?\Volume{usb-new}\".into());
            v.identity_confirmed = true;
            v.status = ProbeStatus::Ready;
            v
        }),
    )
    .unwrap();
    assert!(wait_for(Duration::from_secs(2), || !newer_usb.running()));
    assert_eq!(newer_usb.take().unwrap().status, ProbeStatus::Ready);
    assert_eq!(
        registry
            .confirmed_guid_for(Path::new(r"C:\mnt\archive\"))
            .as_deref(),
        Some(r"\\?\Volume{usb-new}\")
    );

    // Release the late network result: confirmed kind conflict (Removable vs Network) must reject
    // it without overwriting the replacement removable drive's confirmed GUID.
    let _ = gate_tx.send(());
    assert!(wait_for(Duration::from_secs(2), || !late_net.running()));
    assert_eq!(late_net.take().unwrap().status, ProbeStatus::Unavailable);
    assert_eq!(
        registry
            .confirmed_guid_for(Path::new(r"C:\mnt\archive\"))
            .as_deref(),
        Some(r"\\?\Volume{usb-new}\")
    );
    assert!(wait_for(Duration::from_secs(2), || {
        registry.live_thread_count() == 0
    }));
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
    // 3. Stale cached identity fields (e.g. a bogus UNC target or stale label) are cleared on a
    // successful live probe of a local drive.
    let mut stale = Volume::fast(expected_root.clone(), Kind::Network);
    stale.remote_target = Some(r"\\stale-server\old-share".into());
    stale.label = Some("Stale Cached Label".into());
    stale.status = ProbeStatus::Cached;
    let reprobe = VolumeProbe::start(vec![stale], || {}).unwrap();
    assert!(wait_for(Duration::from_secs(5), || !reprobe.running()));
    let reprobed = reprobe.take();
    assert_eq!(reprobed.len(), 1);
    assert_eq!(reprobed[0].status, ProbeStatus::Ready);
    if !probed.is_remote() {
        assert_eq!(
            reprobed[0].remote_target, None,
            "successful local probe must clear stale cached UNC target"
        );
        assert_eq!(reprobed[0].kind, probed.kind);
        assert_eq!(reprobed[0].guid, probed.guid);
    }
}

#[cfg(windows)]
#[test]
fn windows_drive_mask_diff_reports_arrivals_and_removals_without_losing_events() {
    let inbox = EventInbox::new_detached(Box::new(|| {}));
    // Previous mask had C (bit 2) and D (bit 3); new mask has C (bit 2) and E (bit 4).
    let prev = (1 << 2) | (1 << 3);
    let now = (1 << 2) | (1 << 4);
    assert_eq!(windows::diff_drive_masks(prev, now), (vec!['E'], vec!['D']));

    windows::emit_drive_mask_diff_with(&inbox, prev, now, |p| p == Path::new(r"E:\"));
    let events = inbox.take();
    assert_eq!(
        events,
        vec![
            VolumeEvent::Arrived {
                root: Some(PathBuf::from(r"E:\")),
                media: false,
                network: true,
            },
            VolumeEvent::Removed {
                root: Some(PathBuf::from(r"D:\")),
                media: false,
                network: false,
            },
        ]
    );
}

#[cfg(windows)]
#[test]
fn windows_volume_watcher_starts_non_blocking_and_drops_cleanly() {
    let wait_exit = |sig: &std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>| {
        let (lock, cv) = &**sig;
        let guard = lock.lock().unwrap();
        let (guard, _) = cv
            .wait_timeout_while(guard, Duration::from_secs(3), |done| !*done)
            .unwrap();
        assert!(*guard, "watcher background thread must exit after drop");
    };

    // Immediate drop exercises drop-before/during background window initialization, and we verify
    // each background thread actually exits cleanly.
    for _ in 0..3 {
        let watcher = VolumeWatcher::start(|| {}).expect("watcher spawns immediately");
        let exited = watcher.exit_signal();
        assert!(watcher.take().is_empty());
        drop(watcher);
        wait_exit(&exited);
    }

    let watcher = VolumeWatcher::start(|| {}).expect("watcher spawns immediately");
    let exited = watcher.exit_signal();
    std::thread::sleep(Duration::from_millis(30));
    let events = watcher.take();
    assert!(
        !events.contains(&VolumeEvent::WatcherFailed),
        "watcher initialized cleanly: {events:?}"
    );
    drop(watcher);
    wait_exit(&exited);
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
