use super::*;
use genesis_block_native::OpenOptions as GenesisOpenOptions;

#[test]
fn private_spool_uses_separate_diagnostics_tree_and_validates_identity() {
    let dir = tempfile::tempdir().unwrap();
    let project = ordinary_owned_temp(dir.path());
    let recording = Uuid::new_v4().to_string();
    let source = Uuid::new_v4().to_string();
    let private = private_spool_directory(&project, &recording, &source, 2).unwrap();
    assert_eq!(
        private,
        project
            .join("diagnostics")
            .join("routed")
            .join(&recording)
            .join("sources")
            .join(&source)
            .join("epoch-2")
    );
    assert!(!private.starts_with(project.join("live").join(&recording)));
    let spool = PrivateSpool::new_under_project(&project, &private).unwrap();
    assert!(spool.pcm_path.is_file());
    assert!(spool.metadata_path.is_file());
    assert!(private_spool_directory(&project, "../outside", &source, 1).is_err());
    assert!(private_spool_directory(&project, &recording, "../outside", 1).is_err());
    assert!(private_spool_directory(&project, &recording, &source, 0).is_err());
    assert!(
        PrivateSpool::new_under_project(&project, &project.join("..").join("outside")).is_err()
    );
    assert!(
        PrivateSpool::new_under_project(&project, &private).is_err(),
        "spool names must not overwrite existing files"
    );
}

struct Fixture {
    _temp: tempfile::TempDir,
    base: PathBuf,
    storage: Arc<Storage>,
    project: String,
    root: PathBuf,
}
fn ordinary_owned_temp(path: &Path) -> PathBuf {
    let canonical = path.canonicalize().unwrap();
    #[cfg(windows)]
    let canonical = {
        use std::path::{Component, Prefix};
        match canonical.components().next() {
            Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimDisk(_)) => {
                PathBuf::from(
                    canonical
                        .to_str()
                        .unwrap()
                        .strip_prefix(r"\\?\")
                        .expect("canonical local drive prefix"),
                )
            }
            Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)) => {
                canonical
            }
            _ => panic!("owned fixture temp directory must be on an ordinary local drive"),
        }
    };
    ordinary_local_path(&canonical).unwrap();
    canonical
}
fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let base = ordinary_owned_temp(temp.path());
    let root = base.join("project");
    fs::create_dir(&root).unwrap();
    let storage = Arc::new(
        Storage::open(GenesisOpenOptions {
            path: base.join("db").display().to_string(),
            page_cache_mb: Some(16),
            read_only: Some(false),
            vector_dim: Some(4),
            retention: None,
        })
        .unwrap(),
    );
    ga::install(&storage).unwrap();
    let project = Uuid::new_v4().to_string();
    ga::commit_rows(&storage,vec![ga::upsert("projects",json!({"id":project,"name":"User project name","storage_path":root,"active_recording_id":null,"created_at":"t","updated_at":"t"}))]).unwrap();
    Fixture {
        _temp: temp,
        base,
        storage,
        project,
        root,
    }
}
#[test]
fn fixture_persists_canonical_owned_temp_root_as_ordinary_long_path() {
    let f = fixture();
    assert_eq!(f.base, ordinary_owned_temp(f._temp.path()));
    assert_eq!(f.root, f.base.join("project"));
    assert_eq!(local_root(&f.root).unwrap(), f.root);
    let rows = ga::query(
        &f.storage,
        "projects",
        &["storage_path"],
        vec![ga::eq("projects", "id", json!(f.project))],
        1,
    )
    .unwrap();
    assert_eq!(rows[0]["projects.storage_path"], json!(f.root));
}
#[cfg(windows)]
#[test]
fn raw_temp_alias_cannot_bypass_unchanged_production_path_guard() {
    let f = fixture();
    let raw = f._temp.path().join("project");
    let aliased = !raw
        .to_string_lossy()
        .eq_ignore_ascii_case(&f.root.to_string_lossy());
    let expected = if aliased {
        Err("project root alias rejected".into())
    } else {
        Ok(raw.clone())
    };
    eprintln!(
        "fixture raw={} ordinary={} aliased={aliased}",
        raw.display(),
        f.root.display()
    );
    assert_eq!(local_root(&raw), expected);
    assert_eq!(project_root(&f.storage, &f.project).unwrap(), f.root);
}
fn plan() -> CaptureRoutePlan {
    CaptureRoutePlan {
        policy_version: 1,
        routes: vec![routing::CaptureRoute {
            source_id: Uuid::new_v4().to_string(),
            label: "source".into(),
            endpoint_id: "opaque-endpoint".into(),
            application: routing::ApplicationIdentity {
                pid: 1,
                parent_pid: 0,
                creation_filetime: "1".into(),
                image_path: "C:\\owned.exe".into(),
                image_volume_serial: 1,
                image_file_id: "file".into(),
            },
            allowed_children: vec![],
        }],
        microphone: None,
    }
}
#[test]
fn plan_rejects_nil_duplicate_and_noncanonical_source_uuids() {
    let mut p = plan();
    assert!(validate_plan(&p).is_ok());
    p.routes[0].source_id = Uuid::nil().to_string();
    assert!(validate_plan(&p).is_err());
    let mut p = plan();
    p.routes[0].source_id = "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA".into();
    assert!(validate_plan(&p).is_err());
    let mut p = plan();
    let mut second = p.routes[0].clone();
    second.endpoint_id = "other".into();
    p.routes.push(second);
    assert!(validate_plan(&p).is_err());
}
#[test]
fn invalid_storage_root_releases_capture_reservation_before_native_admission() {
    let f = fixture();
    set_project_path(&f, Path::new("relative-untrusted-root"));
    let guard = Arc::new(NativeCaptureGuard::default());
    assert!(start(
        f.storage.clone(),
        f.project.clone(),
        plan(),
        None,
        guard.clone()
    )
    .is_err());
    assert!(!guard.capture_is_active());
    assert!(ga::query(&f.storage, "recordings", &["id"], vec![], 10)
        .unwrap()
        .is_empty());
}
#[test]
fn unsupported_language_is_rejected_before_any_reservation_or_row() {
    let f = fixture();
    let guard = Arc::new(NativeCaptureGuard::default());
    let error = match start(
        f.storage.clone(),
        f.project.clone(),
        plan(),
        Some("ja"),
        guard.clone(),
    ) {
        Err(routing::RouteStartError::Message(message)) => message,
        Err(other) => panic!("unexpected rejection {other:?}"),
        Ok(_) => panic!("an unsupported language must be rejected"),
    };
    assert!(
        error.contains("unsupported transcription language"),
        "{error}"
    );
    assert!(!guard.capture_is_active());
    assert!(ga::query(&f.storage, "recordings", &["id"], vec![], 10)
        .unwrap()
        .is_empty());
}
fn set_project_path(f: &Fixture, path: &Path) {
    ga::commit_rows(&f.storage,vec![ga::upsert("projects",json!({"id":f.project,"name":"User project name","storage_path":path,"active_recording_id":null,"created_at":"t","updated_at":"t"}))]).unwrap();
}
#[test]
fn lazy_ledger_project_root_creates_exact_nested_directory_without_probe_residue() {
    let f = fixture();
    let root = f.base.join("lazy").join("nested").join("project");
    set_project_path(&f, &root);
    assert!(!root.parent().unwrap().exists());
    assert_eq!(project_root(&f.storage, &f.project).unwrap(), root);
    assert!(root.is_dir());
    assert_eq!(
        fs::read_dir(&root).unwrap().count(),
        0,
        "write probe must be removed"
    );
    let rows = ga::query(
        &f.storage,
        "projects",
        &["storage_path"],
        vec![ga::eq("projects", "id", json!(f.project))],
        1,
    )
    .unwrap();
    assert_eq!(rows[0]["projects.storage_path"], json!(root));
    assert!(ga::query(&f.storage, "recordings", &["id"], vec![], 10)
        .unwrap()
        .is_empty());
}
#[test]
fn missing_parent_traversal_is_rejected_before_creating_any_component() {
    let f = fixture();
    let missing = f.root.join("must-not-be-created");
    let escaped = f.root.join("escaped");
    let invalid = missing.join("..").join("escaped");
    assert!(checked_create_dir(&invalid).is_err());
    assert!(!missing.exists());
    assert!(!escaped.exists());
    set_project_path(&f, &invalid);
    assert!(project_root(&f.storage, &f.project).is_err());
    assert!(!missing.exists());
    assert!(!escaped.exists());
}
#[cfg(windows)]
#[test]
fn nonordinary_windows_paths_are_rejected_before_any_component_is_created() {
    let f = fixture();
    for path in [
        r"relative\project",
        r"C:drive-relative",
        r"\\server\share\project",
        r"\\?\C:\project",
        r"\\.\C:\project",
    ] {
        assert!(ordinary_local_path(Path::new(path)).is_err(), "{path}");
    }
    let prefix = f.root.join("must-not-be-created");
    for alias in ["..", ".", "trailing.", "trailing ", "NUL", "stream:alias"] {
        let path = prefix.join(alias).join("child");
        assert!(checked_create_dir(&path).is_err(), "{}", path.display());
        assert!(!prefix.exists(), "invalid suffix caused prefix creation");
    }
    assert_eq!(fs::read_dir(&f.root).unwrap().count(), 0);
}
#[cfg(windows)]
fn test_junction(link: &Path, target: &Path) {
    use std::{
        ffi::c_void,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    };
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(
            device: *mut c_void,
            code: u32,
            input: *const c_void,
            input_size: u32,
            output: *mut c_void,
            output_size: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }
    fs::create_dir(link).unwrap();
    let substitute = format!(r"\??\{}", target.display())
        .encode_utf16()
        .collect::<Vec<_>>();
    let print = target.to_str().unwrap().encode_utf16().collect::<Vec<_>>();
    let mut names = substitute.clone();
    names.push(0);
    let print_offset = names.len() * 2;
    names.extend(print.iter().copied());
    names.push(0);
    let data_len = 8 + names.len() * 2;
    let mut buffer = Vec::new();
    buffer.extend(0xA0000003u32.to_le_bytes()); // IO_REPARSE_TAG_MOUNT_POINT
    buffer.extend(u16::try_from(data_len).unwrap().to_le_bytes());
    buffer.extend(0u16.to_le_bytes());
    buffer.extend(0u16.to_le_bytes());
    buffer.extend(u16::try_from(substitute.len() * 2).unwrap().to_le_bytes());
    buffer.extend(u16::try_from(print_offset).unwrap().to_le_bytes());
    buffer.extend(u16::try_from(print.len() * 2).unwrap().to_le_bytes());
    for value in names {
        buffer.extend(value.to_le_bytes());
    }
    let handle = OpenOptions::new()
        .write(true)
        .custom_flags(0x02000000 | 0x00200000)
        .open(link)
        .unwrap();
    let mut returned = 0;
    // Filesystem-only fixture, confined to an owned temporary directory. No
    // shell, administrator privilege, audio device, or external path is used.
    let success = unsafe {
        DeviceIoControl(
            handle.as_raw_handle(),
            0x000900A4,
            buffer.as_ptr().cast(),
            buffer.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(
        success,
        0,
        "create owned test junction: {}",
        std::io::Error::last_os_error()
    );
}
#[cfg(windows)]
#[test]
fn lazy_ledger_root_under_reparse_ancestor_is_rejected_before_target_mutation() {
    let f = fixture();
    let outside = f.base.join("outside-project");
    fs::create_dir(&outside).unwrap();
    let junction = f.root.join("junction");
    test_junction(&junction, &outside);
    let requested = junction.join("must-not-be-created").join("project");
    set_project_path(&f, &requested);
    assert!(project_root(&f.storage, &f.project).is_err());
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    fs::remove_dir(&junction).unwrap();
}
/// #125: a routed recording stored no language, so every 2-second chunk of a
/// Thai microphone was auto-detected on its own and produced foreign-language
/// hallucinations. The start rows must carry the language the user picked,
/// and the terminal rewrite must keep it for the transcription job.
#[test]
fn startup_rows_keep_the_requested_transcription_language() {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(
        &f.storage,
        &f.project,
        &recording,
        &job,
        &f.root,
        Some("th"),
    )
    .unwrap();
    assert_eq!(
        ga::recording_language(&f.storage, &recording).as_deref(),
        Some("th")
    );
    recording_terminal(&f.storage, &recording, "completed").unwrap();
    assert_eq!(
        ga::recording_language(&f.storage, &recording).as_deref(),
        Some("th")
    );
}
#[test]
fn startup_rows_without_a_language_keep_auto_detect() {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    assert_eq!(ga::recording_language(&f.storage, &recording), None);
}
#[test]
fn routed_language_accepts_only_supported_codes() {
    assert_eq!(routed_language(None), Ok(None));
    assert_eq!(routed_language(Some("auto")), Ok(None));
    assert_eq!(routed_language(Some("")), Ok(None));
    assert_eq!(routed_language(Some("th")), Ok(Some("th")));
    assert_eq!(routed_language(Some("en")), Ok(Some("en")));
    for rejected in ["TH", "thai", "ja", "th --task translate", "../th"] {
        assert!(
            routed_language(Some(rejected)).is_err(),
            "{rejected} must be rejected"
        );
    }
}
#[test]
fn startup_rows_and_failed_finalization_preserve_project_and_source_marker() {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    assert_eq!(project_root(&f.storage, &f.project).unwrap(), f.root);
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    assert_eq!(
        ga::capture(&f.storage, &recording).unwrap().source,
        "routed_endpoint_pending"
    );
    recording_terminal(&f.storage, &recording, "partial").unwrap();
    let row = ga::capture(&f.storage, &recording).unwrap();
    assert_eq!(row.status, "partial");
    assert_eq!(row.source, "routed_endpoint_pending");
    assert_eq!(row.safe_offset_ms, 0);
    let project = ga::query(
        &f.storage,
        "projects",
        &["name"],
        vec![ga::eq("projects", "id", json!(f.project))],
        1,
    )
    .unwrap();
    assert_eq!(project[0]["projects.name"], "User project name");
    let jobs = ga::query(
        &f.storage,
        "jobs",
        &["provider_id", "input_refs_json"],
        vec![ga::eq("jobs", "id", json!(job))],
        1,
    )
    .unwrap();
    assert!(jobs[0]["jobs.provider_id"].is_null());
    assert_eq!(jobs[0]["jobs.input_refs_json"], json!([recording]));
}
#[test]
fn terminal_rewrite_keeps_the_stored_capture_scope() {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    let current = ga::capture(&f.storage, &recording).unwrap();
    ga::commit_rows(
        &f.storage,
        vec![ga::upsert(
            "recordings",
            json!({"id":current.recording_id,"project_id":current.project_id,"source":current.source,"input_path":current.input_path,"canonical_audio_path":current.canonical_audio_path,"status":current.status,"duration_ms":current.duration_ms,"created_at":current.created_at,"updated_at":"t2","language":current.language,"capture_scope":"application_process"}),
        )],
    )
    .unwrap();
    recording_terminal(&f.storage, &recording, "partial").unwrap();
    let row = ga::capture(&f.storage, &recording).unwrap();
    assert_eq!(row.status, "partial");
    assert_eq!(row.capture_scope.as_deref(), Some("application_process"));
}
#[test]
fn duplicate_endpoint_and_parent_alias_are_rejected_without_native_calls() {
    let mut p = plan();
    let mut second = p.routes[0].clone();
    second.source_id = Uuid::new_v4().to_string();
    p.routes.push(second);
    assert!(validate_plan(&p).is_err());
    let f = fixture();
    assert!(local_root(&f.root.join("..").join("project")).is_err());
}
#[test]
fn stop_joins_coordinator_before_releasing_exclusive_capture() {
    let guard = Arc::new(NativeCaptureGuard::default());
    NativeCaptureGuard::reserve_capture(guard.clone())
        .unwrap()
        .commit_active();
    let shared = Arc::new(Shared {
        status: Mutex::new(RoutedCaptureStatus {
            project_id: "p".into(),
            recording_id: "r".into(),
            phase: "recording".into(),
            duration_ms: 0,
            sources: vec![],
            first_failure: None,
            warnings: vec![],
        }),
        first: Mutex::new(state::FailureLedger::default()),
        armed: AtomicBool::new(true),
        cancel_requested: AtomicBool::new(false),
        stop: Arc::new(AtomicBool::new(false)),
        observer: Mutex::new(None),
    });
    let worker_shared = shared.clone();
    let worker_guard = guard.clone();
    let join = thread::spawn(move || {
        let _release = ReleaseGuard {
            guard: worker_guard,
            reservation: None,
        };
        while !worker_shared.stop.load(Ordering::SeqCst) {
            thread::yield_now();
        }
        lock(&worker_shared.status).phase = "partial".into();
    });
    let mut handle = RoutedCaptureHandle {
        shared,
        join: Some(join),
    };
    assert!(guard.capture_is_active());
    assert_eq!(handle.stop_and_join().phase, "partial");
    assert!(!guard.capture_is_active());
    // An old retained handle has no authority over a later capture.
    NativeCaptureGuard::reserve_capture(guard.clone())
        .unwrap()
        .commit_active();
    handle.request_stop();
    assert_eq!(
        guard.capture_phase(),
        crate::recording_review::CapturePhase::Active
    );
    drop(handle);
    assert_eq!(
        guard.capture_phase(),
        crate::recording_review::CapturePhase::Active
    );
    guard.release_capture();
}
fn recording_shared() -> Shared {
    Shared {
        status: Mutex::new(RoutedCaptureStatus {
            project_id: "p".into(),
            recording_id: "r".into(),
            phase: "recording".into(),
            duration_ms: 0,
            sources: vec![],
            first_failure: None,
            warnings: vec![],
        }),
        first: Mutex::new(state::FailureLedger::default()),
        armed: AtomicBool::new(true),
        cancel_requested: AtomicBool::new(false),
        stop: Arc::new(AtomicBool::new(false)),
        observer: Mutex::new(None),
    }
}
#[test]
fn a_filling_disk_warns_once_and_then_stops_without_a_failure() {
    use disk_guard::{test_override, LOW_DISK_WARN_BYTES, MIN_FREE_BYTES_TO_CONTINUE};
    let dir = tempfile::tempdir().unwrap();
    let shared = recording_shared();
    let mut disk = DiskWatch::default();
    let low = test_override::set(dir.path(), LOW_DISK_WARN_BYTES - 1);
    disk.check(&shared, dir.path());
    disk.last_check = None;
    disk.check(&shared, dir.path());
    assert_eq!(lock(&shared.status).warnings.len(), 1);
    assert!(!shared.stop.load(Ordering::SeqCst));
    drop(low);

    let _full = test_override::set(dir.path(), MIN_FREE_BYTES_TO_CONTINUE - 1);
    disk.check(&shared, dir.path());
    assert!(
        !shared.stop.load(Ordering::SeqCst),
        "not due before the next interval"
    );
    disk.last_check = None;
    disk.check(&shared, dir.path());
    assert!(shared.stop.load(Ordering::SeqCst));
    assert!(!shared.failed(), "the audio so far must stay usable");
    assert_eq!(lock(&shared.status).warnings.len(), 2);
}
#[test]
fn a_full_disk_refuses_the_start_before_any_recording_exists() {
    let f = fixture();
    let _full = disk_guard::test_override::set(&f.root, disk_guard::MIN_FREE_BYTES_TO_START - 1);
    let guard = Arc::new(NativeCaptureGuard::default());
    let error = match start(
        f.storage.clone(),
        f.project.clone(),
        plan(),
        None,
        guard.clone(),
    ) {
        Err(routing::RouteStartError::Message(message)) => message,
        Err(other) => panic!("unexpected rejection {other:?}"),
        Ok(_) => panic!("a full disk must refuse the start"),
    };
    assert!(error.contains("พื้นที่ดิสก์เหลือ"), "{error}");
    assert!(!guard.capture_is_active());
    assert!(ga::query_all(&f.storage, "recordings", &["id"], vec![])
        .unwrap()
        .is_empty());
    assert!(!f.root.join("live").exists());
}
#[test]
fn group_failure_is_monotonic_and_source_failure_remains_original() {
    let shared = Shared {
        status: Mutex::new(RoutedCaptureStatus {
            project_id: "p".into(),
            recording_id: "r".into(),
            phase: "recording".into(),
            duration_ms: 0,
            sources: vec![RoutedSourceStatus {
                source_id: "s".into(),
                epoch: 1,
                kind: RoutedSourceKind::Endpoint,
                ready: false,
                native_terminated: false,
                drained: false,
                durable_counts_known: false,
                durable_frames: 0,
                durable_chunks: 0,
                accepted_packets: 0,
                private_orphans: vec![],
                first_failure: None,
                timing_diagnostics: None,
            }],
            first_failure: None,
            warnings: vec![],
        }),
        first: Mutex::new(state::FailureLedger::default()),
        armed: AtomicBool::new(false),
        cancel_requested: AtomicBool::new(false),
        stop: Arc::new(AtomicBool::new(false)),
        observer: Mutex::new(None),
    };
    shared.fail(Some("s"), "route owner changed");
    shared.fail(Some("s"), "cleanup failed");
    assert_eq!(
        lock(&shared.status).first_failure.as_deref(),
        Some("route owner changed")
    );
    assert_eq!(
        lock(&shared.status).sources[0].first_failure.as_deref(),
        Some("route owner changed")
    );
    assert!(shared.stop.load(Ordering::SeqCst));
}

#[test]
fn private_pcm_spool_streams_exact_bytes_and_bounded_metadata_without_publication() {
    let temp = tempfile::tempdir().unwrap();
    let scope = Arc::new(
        sink::SourcePacketScope::new(Uuid::new_v4(), 1, "endpoint".into(), RATE, 10000000).unwrap(),
    );
    let samples = (0..9001)
        .map(|value| value as i16 - 4500)
        .collect::<Vec<_>>();
    let packet = EndpointPacket {
        scope,
        frames: sink::FrameSpan {
            start: 0,
            end: samples.len() as u64,
        },
        samples: samples.clone(),
        original_native_frames: sink::FrameSpan {
            start: 0,
            end: samples.len() as u64,
        },
        preroll_clipped_frames: 0,
        missing_before: None,
        known_idle_before: None,
        native_stamp: sink::PacketStamp {
            first_sample: 0,
            silence_before: None,
            native_index: 0,
            native_qpc_hns: 10000000,
            observed_qpc_hns: 10000000,
            native_flags: 0,
        },
    };
    let mut spool = PrivateSpool::new(temp.path()).unwrap();
    spool.append(&packet).unwrap();
    spool.sync().unwrap();
    let bytes = fs::read(&spool.pcm_path).unwrap();
    let actual = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]))
        .collect::<Vec<_>>();
    assert_eq!(actual, samples);
    let metadata: serde_json::Value =
        serde_json::from_str(fs::read_to_string(&spool.metadata_path).unwrap().trim()).unwrap();
    assert_eq!(metadata["byteLength"], 18002);
    assert_eq!(metadata["privateOnly"], true);
    spool.frames = MAX_SOURCE_FRAMES;
    assert!(spool.append(&packet).is_err());
    spool.frames = 0;
    assert!(
        spool.append(&packet).is_err(),
        "private spool offsets never reopen after failure"
    );
}

#[test]
fn durable_source_quarantine_uses_runtime_first_cause_instead_of_later_cleanup() {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    let reg = CaptureSourceRegistration {
        id: Uuid::new_v4().to_string(),
        epoch: 1,
        kind: "endpoint".into(),
        endpoint_id: Some("endpoint".into()),
        label: "source".into(),
        sample_rate: i64::from(RATE),
        clock_origin_qpc_hns: "1234".into(),
        metadata: json!({}),
    };
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        std::slice::from_ref(&reg),
    )
    .unwrap();
    let mut group =
        CaptureSourceWriterGroup::new(f.storage.clone(), f.project.clone(), recording.clone())
            .unwrap();
    let mut writer = group.spawn(SourceWriterOptions::new(reg.clone())).unwrap();
    let shared = Shared {
        status: Mutex::new(RoutedCaptureStatus {
            project_id: f.project.clone(),
            recording_id: "unused".into(),
            phase: "recording".into(),
            duration_ms: 0,
            sources: vec![],
            first_failure: None,
            warnings: vec![],
        }),
        first: Mutex::new(state::FailureLedger::default()),
        armed: AtomicBool::new(true),
        cancel_requested: AtomicBool::new(false),
        stop: Arc::new(AtomicBool::new(false)),
        observer: Mutex::new(None),
    };
    shared.fail(Some(&reg.id), "source route became foreign");
    poison(&mut writer, &shared, &reg.id, "later cleanup failed");
    let report = writer.finish();
    assert_eq!(
        report.first_failure.unwrap().detail,
        "source route became foreign"
    );
    assert!(report.quarantine_persisted);
    let rows = ga::query(
        &f.storage,
        "capture_sources",
        &["quarantine_json"],
        vec![ga::eq("capture_sources", "id", json!(reg.id))],
        1,
    )
    .unwrap();
    let reason = rows[0]["capture_sources.quarantine_json"]["reason"]
        .as_str()
        .unwrap();
    assert!(reason.contains("source route became foreign"));
    assert!(!reason.contains("later cleanup"));
    // A successful close transaction is not healthy completion evidence.
    let recording = ga::query(
        &f.storage,
        "capture_sources",
        &["recording_id"],
        vec![ga::eq("capture_sources", "id", json!(reg.id))],
        1,
    )
    .unwrap();
    let recording = recording[0]["capture_sources.recording_id"]
        .as_str()
        .unwrap();
    custody::complete_capture_sources(&f.storage, &attempt(&f.storage).unwrap(), recording)
        .unwrap();
    assert_eq!(
        ga::capture(&f.storage, recording).unwrap().status,
        "partial"
    );
    assert!(custody::require_capture_source_access(&f.storage, recording).is_err());
}

fn recovery_shared(source: &str) -> Arc<Shared> {
    Arc::new(Shared {
        status: Mutex::new(RoutedCaptureStatus {
            project_id: "p".into(),
            recording_id: "r".into(),
            phase: "recording".into(),
            duration_ms: 0,
            sources: vec![RoutedSourceStatus {
                source_id: source.into(),
                epoch: 1,
                kind: RoutedSourceKind::Endpoint,
                ready: true,
                native_terminated: true,
                drained: true,
                durable_counts_known: true,
                durable_frames: 10,
                durable_chunks: 1,
                accepted_packets: 3,
                private_orphans: vec![],
                first_failure: None,
                timing_diagnostics: None,
            }],
            first_failure: None,
            warnings: vec![],
        }),
        first: Mutex::new(state::FailureLedger::default()),
        armed: AtomicBool::new(true),
        cancel_requested: AtomicBool::new(false),
        stop: Arc::new(AtomicBool::new(true)),
        observer: Mutex::new(None),
    })
}
fn complete_report() -> SourceWriterReport {
    SourceWriterReport {
        source_id: "s".into(),
        epoch: 1,
        durable_chunks: 1,
        durable_frames: 10,
        first_failure: None,
        quarantine_persisted: false,
        drained: true,
        private_orphans: vec![PathBuf::from("private-tail.pcm")],
        durable_counts_known: true,
        persistence_error: None,
        quarantine_error: None,
        timing: Default::default(),
    }
}
#[test]
fn coalescer_preserves_contiguous_pcm_and_flushes_residual() {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    let reg = CaptureSourceRegistration {
        id: Uuid::new_v4().to_string(),
        epoch: 1,
        kind: "endpoint".into(),
        endpoint_id: Some("endpoint".into()),
        label: "source".into(),
        sample_rate: i64::from(RATE),
        clock_origin_qpc_hns: "1234".into(),
        metadata: json!({}),
    };
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        std::slice::from_ref(&reg),
    )
    .unwrap();
    let mut group =
        CaptureSourceWriterGroup::new(f.storage.clone(), f.project.clone(), recording.clone())
            .unwrap();
    let mut writer = group.spawn(SourceWriterOptions::new(reg.clone())).unwrap();
    let shared = recovery_shared(&reg.id);
    let mut coalescer = Coalescer::new();
    let mut syncs = 0;
    let mut expected = Vec::new();
    let mut start = 0;
    for packet in 0..26 {
        let length = if packet % 2 == 0 { 479 } else { 481 };
        expected.extend(std::iter::repeat_n(packet as i16, length));
        assert!(coalescer.append(
            start,
            &vec![packet as i16; length],
            &mut writer,
            &shared,
            &reg.id,
            reg.epoch,
            &mut || {
                syncs += 1;
                Ok(())
            }
        ));
        start += length as u64;
    }
    assert_eq!(coalescer.pcm.len(), 480);
    assert_eq!(syncs, 1);
    assert!(
        coalescer.flush(&mut writer, &shared, &reg.id, reg.epoch, &mut || {
            syncs += 1;
            Ok(())
        })
    );
    assert_eq!(syncs, 2);
    let report = writer.finish();
    assert!(report.first_failure.is_none());
    assert_eq!(report.durable_frames, 26 * 480);
    assert_eq!(report.timing.chunk_attempts, 1);
    let dir = f
        .root
        .join("live")
        .join(recording)
        .join("sources")
        .join(&reg.id)
        .join("epoch-1");
    let wav = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "wav"))
        .unwrap();
    let actual: Vec<i16> = hound::WavReader::open(wav)
        .unwrap()
        .samples::<i16>()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(actual, expected);
}
#[test]
fn coalescer_never_publishes_residual_after_global_failure() {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    let reg = CaptureSourceRegistration {
        id: Uuid::new_v4().to_string(),
        epoch: 1,
        kind: "endpoint".into(),
        endpoint_id: Some("endpoint".into()),
        label: "source".into(),
        sample_rate: i64::from(RATE),
        clock_origin_qpc_hns: "1234".into(),
        metadata: json!({}),
    };
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        std::slice::from_ref(&reg),
    )
    .unwrap();
    let mut group =
        CaptureSourceWriterGroup::new(f.storage.clone(), f.project.clone(), recording).unwrap();
    let mut writer = group.spawn(SourceWriterOptions::new(reg.clone())).unwrap();
    let shared = recovery_shared(&reg.id);
    let mut coalescer = Coalescer::new();
    assert!(coalescer.append(
        0,
        &[7; 480],
        &mut writer,
        &shared,
        &reg.id,
        reg.epoch,
        &mut || Ok(())
    ));
    shared.fail(None, "other source failed");
    assert!(!coalescer.flush(&mut writer, &shared, &reg.id, reg.epoch, &mut || Ok(())));
    poison(&mut writer, &shared, &reg.id, "group stopped");
    let report = writer.finish();
    assert_eq!(report.durable_frames, 0);
    assert!(report.first_failure.is_some());
    assert_eq!(coalescer.pcm, vec![7; 480]);
}
#[test]
fn coalescer_rechecks_fault_after_sync_before_admission() {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    let reg = CaptureSourceRegistration {
        id: Uuid::new_v4().to_string(),
        epoch: 1,
        kind: "endpoint".into(),
        endpoint_id: Some("endpoint".into()),
        label: "source".into(),
        sample_rate: i64::from(RATE),
        clock_origin_qpc_hns: "1234".into(),
        metadata: json!({}),
    };
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        std::slice::from_ref(&reg),
    )
    .unwrap();
    let mut group =
        CaptureSourceWriterGroup::new(f.storage.clone(), f.project.clone(), recording).unwrap();
    let mut writer = group.spawn(SourceWriterOptions::new(reg.clone())).unwrap();
    let shared = recovery_shared(&reg.id);
    let mut coalescer = Coalescer::new();
    assert!(coalescer.append(
        0,
        &[7; 480],
        &mut writer,
        &shared,
        &reg.id,
        reg.epoch,
        &mut || Ok(())
    ));
    assert!(
        !coalescer.flush(&mut writer, &shared, &reg.id, reg.epoch, &mut || {
            shared.fail(None, "fault during sync");
            Ok(())
        })
    );
    poison(&mut writer, &shared, &reg.id, "group stopped");
    let report = writer.finish();
    assert_eq!(report.durable_frames, 0);
    assert!(report.first_failure.is_some());
    assert_eq!(coalescer.pcm, vec![7; 480]);
}
#[test]
fn coalescer_sync_failure_never_transfers_residual() {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    let reg = CaptureSourceRegistration {
        id: Uuid::new_v4().to_string(),
        epoch: 1,
        kind: "endpoint".into(),
        endpoint_id: Some("endpoint".into()),
        label: "source".into(),
        sample_rate: i64::from(RATE),
        clock_origin_qpc_hns: "1234".into(),
        metadata: json!({}),
    };
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        std::slice::from_ref(&reg),
    )
    .unwrap();
    let mut group =
        CaptureSourceWriterGroup::new(f.storage.clone(), f.project.clone(), recording).unwrap();
    let mut writer = group.spawn(SourceWriterOptions::new(reg.clone())).unwrap();
    let shared = recovery_shared(&reg.id);
    let mut coalescer = Coalescer::new();
    let private = f.root.join("sync-failure-test");
    fs::create_dir(&private).unwrap();
    let mut spool = PrivateSpool::new(&private).unwrap();
    spool.fail_next_sync = true;
    let (mut count, mut total, mut maximum) = (0, 0, 0);
    assert!(coalescer.append(
        0,
        &[7; 480],
        &mut writer,
        &shared,
        &reg.id,
        reg.epoch,
        &mut || Ok(())
    ));
    assert!(!coalescer.flush(
        &mut writer,
        &shared,
        &reg.id,
        reg.epoch,
        &mut || sync_batch(&mut spool, &mut count, &mut total, &mut maximum)
    ));
    assert!(spool.failed);
    assert_eq!(count, 1);
    poison(&mut writer, &shared, &reg.id, "group stopped");
    let report = writer.finish();
    assert_eq!(report.durable_frames, 0);
    assert!(report.first_failure.is_some());
    assert_eq!(coalescer.pcm, vec![7; 480]);
}
#[test]
fn coalescer_bounded_queue_overflow_retains_terminal_packet() {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    let reg = CaptureSourceRegistration {
        id: Uuid::new_v4().to_string(),
        epoch: 1,
        kind: "endpoint".into(),
        endpoint_id: Some("endpoint".into()),
        label: "source".into(),
        sample_rate: i64::from(RATE),
        clock_origin_qpc_hns: "1234".into(),
        metadata: json!({}),
    };
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        std::slice::from_ref(&reg),
    )
    .unwrap();
    let mut group =
        CaptureSourceWriterGroup::new(f.storage.clone(), f.project.clone(), recording.clone())
            .unwrap();
    let gate = Arc::new(crate::capture_source_writer::TestGate::default());
    let mut options = SourceWriterOptions::new(reg.clone());
    options.queue_capacity = 2;
    options.gate = Some(gate.clone());
    let mut writer = group.spawn(options).unwrap();
    let shared = recovery_shared(&reg.id);
    let mut coalescer = Coalescer::new();
    assert!(coalescer.append(
        0,
        &vec![1; COALESCE_FRAMES],
        &mut writer,
        &shared,
        &reg.id,
        reg.epoch,
        &mut || Ok(())
    ));
    assert!(coalescer.append(
        COALESCE_FRAMES as u64,
        &vec![2; COALESCE_FRAMES],
        &mut writer,
        &shared,
        &reg.id,
        reg.epoch,
        &mut || Ok(())
    ));
    assert!(!coalescer.append(
        (COALESCE_FRAMES * 2) as u64,
        &vec![3; COALESCE_FRAMES],
        &mut writer,
        &shared,
        &reg.id,
        reg.epoch,
        &mut || Ok(())
    ));
    gate.release();
    let report = writer.finish();
    let failure = report
        .first_failure
        .as_ref()
        .expect("overflow must be reported");
    assert_eq!(
        failure.kind,
        crate::capture_source_writer::SourceWriterFailureKind::QueueOverflow
    );
    assert_eq!(failure.packet_frames, Some(COALESCE_FRAMES));
    assert!(report.quarantine_persisted);
    assert!(custody::require_capture_source_access(&f.storage, &recording).is_err());
    let dir = f
        .root
        .join("live")
        .join(recording)
        .join("sources")
        .join(&reg.id)
        .join("epoch-1");
    let wavs: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "wav"))
        .collect();
    assert_eq!(
        wavs.len(),
        1,
        "all three packets fit one bounded source chunk"
    );
    let samples: Vec<i16> = hound::WavReader::open(&wavs[0])
        .unwrap()
        .samples::<i16>()
        .collect::<Result<_, _>>()
        .unwrap();
    let expected: Vec<i16> = [1, 2, 3]
        .into_iter()
        .flat_map(|n| std::iter::repeat_n(n, COALESCE_FRAMES))
        .collect();
    assert_eq!(
        samples, expected,
        "accepted and terminal PCM must survive under quarantine"
    );
}
#[test]
fn final_guard_failure_retains_reports_counts_and_private_tail_paths() {
    let mut reports = vec![];
    let shared = recovery_shared("s");
    let guard = Arc::new(NativeCaptureGuard::default());
    let error = {
        let _lease = ReleaseGuard {
            guard: guard.clone(),
            reservation: Some(NativeCaptureGuard::reserve_capture(guard.clone()).unwrap()),
        };
        let mut workers = Workers {
            shared: shared.clone(),
            joins: vec![thread::spawn(complete_report)],
        };
        let error = join_then_snapshot(&mut workers.joins, &mut reports, &shared, 1, || {
            Err("final route changed".into())
        })
        .unwrap_err();
        assert!(workers.joins.is_empty());
        assert!(
            guard.capture_is_active(),
            "admission remains held through final failure handling"
        );
        error
    };
    assert!(
        !guard.capture_is_active(),
        "cleanup releases admission only after worker joins"
    );
    assert_eq!(error, "final route changed");
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].durable_frames, 10);
    assert_eq!(
        reports[0].private_orphans,
        [PathBuf::from("private-tail.pcm")]
    );
}

#[test]
fn final_snapshot_never_runs_when_any_native_termination_is_unproven() {
    let reports = vec![complete_report()];
    let shared = recovery_shared("s");
    lock(&shared.status).sources[0].native_terminated = false;
    let called = std::cell::Cell::new(false);
    assert!(
        final_snapshot(&reports, &lock(&shared.status).sources, 1, || {
            called.set(true);
            Ok(())
        })
        .is_err()
    );
    assert!(!called.get());
    lock(&shared.status).sources[0].native_terminated = true;
    assert!(final_snapshot(&[], &lock(&shared.status).sources, 1, || {
        called.set(true);
        Ok(())
    })
    .is_err());
    assert!(!called.get());
}
#[test]
fn routed_packet_queue_has_headroom_and_reports_overflow() {
    let origin = 10_010_000u64;
    let native_origin = 10_000_000u64;
    let (mut producer, mut receiver) = sink::packet_channel(
        sink::SourcePacketScope::new(Uuid::new_v4(), 1, "endpoint".into(), RATE, origin).unwrap(),
        QUEUE_CAPACITY,
    )
    .unwrap();
    producer.bind_native_clock(native_origin, RATE).unwrap();
    producer
        .confirm_native_ready(native_origin + 1_000)
        .unwrap();
    let stamp = |index: usize| {
        let first = index as u64 * 480;
        sink::PacketStamp {
            first_sample: first,
            silence_before: None,
            native_index: first,
            native_qpc_hns: native_origin + first * 10_000_000 / u64::from(RATE),
            observed_qpc_hns: if index == 0 {
                origin - 1
            } else {
                origin + first * 10_000_000 / u64::from(RATE)
            },
            native_flags: 0,
        }
    };
    let mut accepted = 0;
    for index in 0..QUEUE_CAPACITY {
        producer.push_native(stamp(index), vec![7; 480]).unwrap();
        accepted += 1;
    }
    assert!(accepted >= 500);
    assert!(matches!(
        producer.push_native(stamp(QUEUE_CAPACITY), vec![7; 480]),
        Err(sink::SinkFault::QueueFull { .. })
    ));
    assert!(matches!(
        receiver.recv_timeout(Duration::ZERO).unwrap(),
        SinkRead::Fault {
            fault: sink::SinkFault::QueueFull { .. },
            ..
        }
    ));
    for _ in 0..accepted {
        assert!(matches!(
            receiver.recv_timeout(Duration::ZERO).unwrap(),
            SinkRead::Packet(_)
        ));
    }
}

#[derive(Clone, Copy)]
enum ReadinessCase {
    Preroll,
    NoWitness,
    UnarmedPacket,
}

fn exercise_real_sink_readiness(kind: &str, case: ReadinessCase) {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    let id = Uuid::new_v4();
    let origin = 10_010_000u64;
    let reg = CaptureSourceRegistration {
        id: id.to_string(),
        epoch: 1,
        kind: kind.into(),
        endpoint_id: Some("endpoint".into()),
        label: "source".into(),
        sample_rate: i64::from(RATE),
        clock_origin_qpc_hns: origin.to_string(),
        metadata: json!({}),
    };
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        std::slice::from_ref(&reg),
    )
    .unwrap();
    let mut group =
        CaptureSourceWriterGroup::new(f.storage.clone(), f.project.clone(), recording).unwrap();
    let mut writer = group.spawn(SourceWriterOptions::new(reg.clone())).unwrap();
    let private = f.root.join("readiness-evidence");
    fs::create_dir(&private).unwrap();
    let mut spool = PrivateSpool::new(&private).unwrap();
    let pcm_path = spool.pcm_path.clone();
    let (mut producer, mut receiver) = sink::packet_channel(
        sink::SourcePacketScope::new(id, 1, "endpoint".into(), RATE, origin).unwrap(),
        QUEUE_CAPACITY,
    )
    .unwrap();
    producer.bind_native_clock(10_000_000, RATE).unwrap();
    producer.confirm_native_ready(10_001_000).unwrap();
    let shared = recovery_shared(&reg.id);
    shared.armed.store(false, Ordering::SeqCst);
    shared.stop.store(false, Ordering::SeqCst);
    {
        let mut status = lock(&shared.status);
        status.sources[0].ready = false;
        status.sources[0].accepted_packets = 0;
        status.sources[0].kind = if kind == "microphone" {
            RoutedSourceKind::Microphone
        } else {
            RoutedSourceKind::Endpoint
        };
    }
    let (events_tx, events_rx) = mpsc::sync_channel(2);
    drop(events_tx);
    let native = NativeExit {
        events: events_rx,
        shared: shared.clone(),
    };
    let worker_shared = shared.clone();
    let worker = thread::spawn(move || {
        let drained = drain_source(
            &reg,
            &mut writer,
            &mut receiver,
            &native,
            &mut spool,
            &worker_shared,
        );
        let packets = drained.packets;
        let report = finish_source(&reg, writer, spool, drained, &worker_shared);
        (packets, report)
    });
    let stamp = |first: u64, observed: u64| sink::PacketStamp {
        first_sample: first,
        silence_before: None,
        native_index: first + 777,
        native_qpc_hns: 10_000_000 + first * 10_000_000 / u64::from(RATE),
        observed_qpc_hns: observed,
        native_flags: 0,
    };
    let mut ready_before_packet = false;
    if matches!(case, ReadinessCase::NoWitness) {
        thread::sleep(Duration::from_millis(30));
        ready_before_packet = lock(&shared.status).sources[0].ready;
        producer
            .push_native(stamp(48, origin + 1), vec![9; 48])
            .unwrap();
    } else {
        // 24 frames end before the cut at frame 48: the sink drops them.
        producer
            .push_native(stamp(0, origin - 1), vec![7; 24])
            .unwrap();
        if matches!(case, ReadinessCase::UnarmedPacket) {
            producer
                .push_native(stamp(24, origin + 1), vec![9; 72])
                .unwrap();
        }
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let ready = lock(&shared.status).sources[0].ready;
        if (matches!(case, ReadinessCase::Preroll) && ready)
            || (!matches!(case, ReadinessCase::Preroll) && shared.failed())
        {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let ready = lock(&shared.status).sources[0].ready;
    let failure = shared.source_failure(&id.to_string());
    let armed = shared.armed.load(Ordering::SeqCst);
    shared.cancel();
    producer.finish(Ok(()));
    let (packets, report) = worker.join().unwrap();
    let pcm = fs::read(pcm_path).unwrap();
    assert!(!armed);
    match case {
        ReadinessCase::Preroll => {
            assert!(ready, "{kind} did not become ready from preroll");
            assert_eq!(failure, None);
            assert_eq!(packets, 0);
            assert!(pcm.is_empty());
        }
        ReadinessCase::NoWitness => {
            assert!(!ready_before_packet);
            assert!(!ready);
            assert!(failure.as_deref().unwrap().contains("StartupUnverified"));
            assert_eq!(packets, 1);
            assert_eq!(pcm, [9i16.to_le_bytes(); 48].concat());
            assert!(report.first_failure.is_some());
        }
        ReadinessCase::UnarmedPacket => {
            assert_eq!(
                failure.as_deref(),
                Some("accepted PCM retained privately after stopped/unarmed admission")
            );
            assert_eq!(packets, 1);
            assert_eq!(pcm, [9i16.to_le_bytes(); 48].concat());
            assert!(report.first_failure.is_some());
        }
    }
}

#[test]
fn microphone_is_ready_from_dropped_preroll_before_arming() {
    exercise_real_sink_readiness("microphone", ReadinessCase::Preroll);
}

#[test]
fn endpoint_is_ready_from_dropped_preroll_before_arming() {
    exercise_real_sink_readiness("endpoint", ReadinessCase::Preroll);
}

#[test]
fn microphone_without_prebarrier_witness_stays_unready_and_fails() {
    exercise_real_sink_readiness("microphone", ReadinessCase::NoWitness);
}

#[test]
fn microphone_accepted_packet_before_arming_is_retained_and_poisoned() {
    exercise_real_sink_readiness("microphone", ReadinessCase::UnarmedPacket);
}

fn exercise_packet_panic(stage: &'static str, expect_complete: bool) {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    let id = Uuid::new_v4();
    let origin = 10010000u64;
    let reg = CaptureSourceRegistration {
        id: id.to_string(),
        epoch: 1,
        kind: "endpoint".into(),
        endpoint_id: Some("endpoint".into()),
        label: "source".into(),
        sample_rate: i64::from(RATE),
        clock_origin_qpc_hns: origin.to_string(),
        metadata: json!({}),
    };
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        std::slice::from_ref(&reg),
    )
    .unwrap();
    let mut group =
        CaptureSourceWriterGroup::new(f.storage.clone(), f.project.clone(), recording).unwrap();
    let mut writer = group.spawn(SourceWriterOptions::new(reg.clone())).unwrap();
    let private = f.root.join("panic-evidence");
    fs::create_dir(&private).unwrap();
    let mut spool = PrivateSpool::new(&private).unwrap();
    let (mut producer, mut receiver) = sink::packet_channel(
        sink::SourcePacketScope::new(id, 1, "endpoint".into(), RATE, origin).unwrap(),
        QUEUE_CAPACITY,
    )
    .unwrap();
    producer.bind_native_clock(10000000, RATE).unwrap();
    producer.confirm_native_ready(10001000).unwrap();
    let stamp = |first: u64, observed: u64| sink::PacketStamp {
        first_sample: first,
        silence_before: None,
        native_index: first + 777,
        native_qpc_hns: 10000000 + first * 10000000 / u64::from(RATE),
        observed_qpc_hns: observed,
        native_flags: 0,
    };
    producer
        .push_native(stamp(0, origin - 1), vec![7; 48])
        .unwrap();
    for (index, value) in [11i16, 22, 33].into_iter().enumerate() {
        let first = 48 + index as u64 * 480;
        producer
            .push_native(
                stamp(first, origin + index as u64 * 100000 + 1000),
                vec![value; 480],
            )
            .unwrap();
    }
    producer.finish(Ok(()));
    let shared = recovery_shared(&reg.id);
    let (events_tx, events_rx) = mpsc::sync_channel(2);
    drop(events_tx);
    let native = NativeExit {
        events: events_rx,
        shared: shared.clone(),
    };
    if stage == "healthy_peer" {
        shared.fail(
            Some("unrelated-source-A"),
            "A endpoint contains foreign renderer",
        );
        PACKET_PANIC_STAGE.with(|inject| inject.set(None));
    } else {
        PACKET_PANIC_STAGE.with(|inject| inject.set(Some(stage)));
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        drain_source(
            &reg,
            &mut writer,
            &mut receiver,
            &native,
            &mut spool,
            &shared,
        )
    }));
    assert!(
        result.is_ok(),
        "processing panic must be recovered without losing accepted PCM ownership"
    );
    let drained = result.unwrap();
    assert_eq!(drained.packets, 3);
    assert!(drained.native_terminated);
    assert!(drained.summary.is_some());
    let pcm_path = spool.pcm_path.clone();
    let metadata_path = spool.metadata_path.clone();
    let expected_sync_count = drained.spool_sync_count;
    let expected_sync_total = drained.spool_sync_total_us;
    let report = finish_source(&reg, writer, spool, drained, &shared);
    {
        let status = lock(&shared.status);
        let timing = status.sources[0].timing_diagnostics.as_ref().unwrap();
        assert_eq!(timing.spool_sync_count, expected_sync_count);
        assert_eq!(timing.spool_sync_total_us, expected_sync_total);
        assert!(!status
            .warnings
            .iter()
            .any(|warning| warning.contains("spool_sync")
                || warning.contains("write_finalize")
                || warning.contains("fsync_max")));
        let serialized = serde_json::to_value(&*status).unwrap();
        assert!(serialized["sources"][0]["timingDiagnostics"].is_object());
    }
    let bytes = fs::read(&pcm_path).unwrap();
    let pcm = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect::<Vec<_>>();
    if expect_complete {
        assert_eq!(pcm, [vec![11; 480], vec![22; 480], vec![33; 480]].concat());
        assert_eq!(
            fs::read_to_string(&metadata_path).unwrap().lines().count(),
            3
        );
        assert!(report.durable_counts_known);
    } else {
        assert!(
            !report.durable_counts_known,
            "interrupted private persistence must be explicitly unknown"
        );
        assert!(report
            .persistence_error
            .as_deref()
            .unwrap()
            .contains("incomplete/unknown"));
        assert!(lock(&shared.status)
            .warnings
            .iter()
            .any(|warning| warning.contains("incomplete/unknown")));
        assert_ne!(pcm, [vec![11; 480], vec![22; 480], vec![33; 480]].concat());
    }
    if stage == "healthy_peer" {
        assert!(!report.quarantine_persisted);
        assert!(report.first_failure.is_none());
        assert_eq!(report.durable_frames, 1440);
        assert!(shared.source_failure(&reg.id).is_none());
    } else {
        assert!(report.quarantine_persisted);
        assert!(report.first_failure.is_some());
    }
    assert!(shared.failed());
    assert_eq!(lock(&shared.status).sources[0].accepted_packets, 3);
}
#[test]
fn packet_processing_panic_preserves_inflight_and_every_accepted_queued_packet() {
    exercise_packet_panic("before_private_spool", true);
}
#[test]
fn panic_after_durable_private_spool_does_not_duplicate_inflight_pcm() {
    exercise_packet_panic("after_private_spool", true);
}
#[test]
fn interrupted_private_spool_remains_incomplete_unknown_after_queue_drain() {
    exercise_packet_panic("during_private_spool", false);
}
#[test]
fn healthy_peer_drains_every_accepted_packet_authoritatively_after_another_source_fails() {
    exercise_packet_panic("healthy_peer", true);
}

#[test]
fn concurrent_delayed_failure_publication_always_exports_canonical_first_reason() {
    let shared = recovery_shared("A");
    {
        let mut status = lock(&shared.status);
        let mut b = status.sources[0].clone();
        b.source_id = "B".into();
        status.sources.push(b);
    }
    let (recorded_tx, recorded_rx) = mpsc::channel();
    let (published_tx, published_rx) = mpsc::channel();
    let a_shared = shared.clone();
    let a = thread::spawn(move || {
        let publication = a_shared.record_failure(Some("A"), "canonical A");
        recorded_tx.send(()).unwrap();
        published_rx.recv().unwrap();
        a_shared.publish_failure(publication);
        a_shared.cancel();
    });
    recorded_rx.recv().unwrap();
    let b_shared = shared.clone();
    let b = thread::spawn(move || {
        b_shared.fail(Some("B"), "later B");
        assert_eq!(
            lock(&b_shared.status).first_failure.as_deref(),
            Some("canonical A")
        );
        published_tx.send(()).unwrap();
    });
    a.join().unwrap();
    b.join().unwrap();
    assert_eq!(lock(&shared.first).get(), Some("canonical A"));
    assert_eq!(
        lock(&shared.status).first_failure.as_deref(),
        Some("canonical A")
    );
    assert_eq!(shared.source_failure("A").as_deref(), Some("canonical A"));
    assert_eq!(shared.source_failure("B").as_deref(), Some("later B"));
    assert_eq!(
        lock(&shared.status).sources[1].first_failure.as_deref(),
        Some("later B")
    );
    assert_eq!(shared.source_failure("healthy"), None);
    shared.fail(None, "explicit global uncertainty");
    assert_eq!(
        shared.source_failure("healthy").as_deref(),
        Some("explicit global uncertainty")
    );
    assert_eq!(
        lock(&shared.status).first_failure.as_deref(),
        Some("canonical A")
    );
}
fn completed_transport_fixture(reg: &CaptureSourceRegistration) -> SourceDrainState {
    let origin = reg.clock_origin_qpc_hns.parse::<u64>().unwrap();
    let (mut producer, mut receiver) = sink::packet_channel(
        sink::SourcePacketScope::new(
            Uuid::parse_str(&reg.id).unwrap(),
            1,
            reg.endpoint_id.clone().unwrap(),
            RATE,
            origin,
        )
        .unwrap(),
        2,
    )
    .unwrap();
    producer.bind_native_clock(origin - 10000, RATE).unwrap();
    producer.confirm_native_ready(origin - 9000).unwrap();
    producer
        .push_native(
            sink::PacketStamp {
                first_sample: 0,
                silence_before: None,
                native_index: 0,
                native_qpc_hns: origin - 10000,
                observed_qpc_hns: origin - 1,
                native_flags: 0,
            },
            vec![7; 48],
        )
        .unwrap();
    producer
        .push_native(
            sink::PacketStamp {
                first_sample: 48,
                silence_before: None,
                native_index: 48,
                native_qpc_hns: origin,
                observed_qpc_hns: origin + 1000,
                native_flags: 0,
            },
            vec![9],
        )
        .unwrap();
    producer.finish(Ok(()));
    assert!(matches!(
        receiver.recv_timeout(Duration::from_millis(100)).unwrap(),
        SinkRead::Packet(_)
    ));
    let SinkRead::Drained(summary) = receiver.recv_timeout(Duration::from_millis(100)).unwrap()
    else {
        panic!("pure transport fixture did not drain");
    };
    SourceDrainState {
        packets: 1,
        summary: Some(summary),
        native_terminated: true,
        spool_sync_max_us: 0,
        spool_sync_count: 0,
        spool_sync_total_us: 0,
    }
}
fn exercise_source_custody_scope(global: bool) {
    use sha2::{Digest, Sha256};
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    let job = Uuid::new_v4().to_string();
    start_rows(&f.storage, &f.project, &recording, &job, &f.root, None).unwrap();
    let regs = (0..2)
        .map(|index| CaptureSourceRegistration {
            id: Uuid::new_v4().to_string(),
            epoch: 1,
            kind: "endpoint".into(),
            endpoint_id: Some(format!("endpoint-{index}")),
            label: format!("source-{index}"),
            sample_rate: i64::from(RATE),
            clock_origin_qpc_hns: "10010000".into(),
            metadata: json!({"fixture":"source-custody-only"}),
        })
        .collect::<Vec<_>>();
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        &regs,
    )
    .unwrap();
    let mut group =
        CaptureSourceWriterGroup::new(f.storage.clone(), f.project.clone(), recording.clone())
            .unwrap();
    let mut a = group
        .spawn(SourceWriterOptions::new(regs[0].clone()))
        .unwrap();
    let mut b = group
        .spawn(SourceWriterOptions::new(regs[1].clone()))
        .unwrap();
    a.try_push(SourcePcmPacket {
        source_id: regs[0].id.clone(),
        epoch: 1,
        first_frame: 0,
        pcm: vec![111; 96000],
    })
    .unwrap();
    b.try_push(SourcePcmPacket {
        source_id: regs[1].id.clone(),
        epoch: 1,
        first_frame: 0,
        pcm: vec![222; 96000],
    })
    .unwrap();
    let a_report = a.finish();
    assert_eq!(a_report.durable_frames, 96000);
    let deadline = Instant::now() + Duration::from_secs(5);
    let b_chunk = loop {
        let rows = ga::query(
            &f.storage,
            "capture_source_chunks",
            &["chunk_json"],
            vec![ga::eq(
                "capture_source_chunks",
                "source_id",
                json!(regs[1].id),
            )],
            1,
        )
        .unwrap();
        if let Some(row) = rows.first() {
            break serde_json::from_value::<custody::CaptureSourceChunk>(
                row["capture_source_chunks.chunk_json"].clone(),
            )
            .unwrap();
        }
        assert!(
            Instant::now() < deadline,
            "first valid B PCM chunk was not persisted"
        );
        thread::sleep(Duration::from_millis(5));
    };
    let before_hash = format!("{:x}", Sha256::digest(fs::read(&b_chunk.path).unwrap()));
    let shared = recovery_shared(&regs[0].id);
    {
        let mut status = lock(&shared.status);
        let mut peer = status.sources[0].clone();
        peer.source_id = regs[1].id.clone();
        status.sources.push(peer);
    }
    if global {
        shared.fail(None, "global provenance uncertainty");
    } else {
        shared.fail(Some(&regs[0].id), "A endpoint contains foreign renderer");
    }
    assert!(shared.stop.load(Ordering::SeqCst));
    if !global {
        assert!(shared.source_failure(&regs[1].id).is_none());
    }
    // This packet was already accepted from B before the group stop. B keeps
    // its own custody admission while A is quarantined.
    b.try_push(SourcePcmPacket {
        source_id: regs[1].id.clone(),
        epoch: 1,
        first_frame: 96000,
        pcm: vec![333; 480],
    })
    .unwrap();
    let private = f.root.join("healthy-peer-private");
    fs::create_dir(&private).unwrap();
    let b_report = finish_source(
        &regs[1],
        b,
        PrivateSpool::new(&private).unwrap(),
        completed_transport_fixture(&regs[1]),
        &shared,
    );
    if global {
        assert!(b_report.first_failure.is_some());
    } else {
        assert!(b_report.first_failure.is_none());
        assert_eq!(b_report.durable_frames, 96480);
    }
    let sources = regs.iter().map(|reg| reg.id.clone()).collect::<Vec<_>>();
    close_registered_sources(&f.storage, &f.project, &recording, &sources, &shared);
    let rows = ga::query(
        &f.storage,
        "capture_sources",
        &[
            "id",
            "state",
            "closed_at",
            "registration_json",
            "quarantine_json",
        ],
        vec![ga::eq("capture_sources", "recording_id", json!(recording))],
        10,
    )
    .unwrap();
    let a_row = rows
        .iter()
        .find(|row| row["capture_sources.id"] == regs[0].id)
        .unwrap();
    let b_row = rows
        .iter()
        .find(|row| row["capture_sources.id"] == regs[1].id)
        .unwrap();
    assert_eq!(a_row["capture_sources.state"], "quarantined");
    assert_eq!(
        b_row["capture_sources.state"],
        if global { "quarantined" } else { "completed" }
    );
    assert!(!a_row["capture_sources.closed_at"].is_null());
    assert!(!b_row["capture_sources.closed_at"].is_null());
    assert_eq!(b_row["capture_sources.registration_json"], json!(regs[1]));
    if !global {
        assert!(b_row["capture_sources.quarantine_json"].is_null());
        assert!(shared.global_failure().is_none());
    }
    assert_eq!(
        before_hash,
        format!("{:x}", Sha256::digest(fs::read(&b_chunk.path).unwrap()))
    );
    assert_eq!(
        ga::capture(&f.storage, &recording).unwrap().status,
        "partial"
    );
    assert!(custody::require_capture_source_access(&f.storage, &recording).is_err());
}

#[test]
fn playback_quarantine_coordinator_lookup_error_revokes_its_trusted_recording() {
    use crate::source_playback_lease::SourcePlaybackLease;
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    start_rows(
        &f.storage,
        &f.project,
        &recording,
        &Uuid::new_v4().to_string(),
        &f.root,
        None,
    )
    .unwrap();
    let missing_source = Uuid::new_v4().to_string();
    let shared = recovery_shared(&missing_source);
    shared.fail(Some(&missing_source), "trusted-source-disappeared");
    let lease = SourcePlaybackLease::register(f.storage.clone(), &recording).unwrap();
    let unrelated =
        SourcePlaybackLease::register(f.storage.clone(), &Uuid::new_v4().to_string()).unwrap();
    let frontier = f.storage.txn_frontier();
    quarantine_affected_sources(
        &f.storage,
        &f.project,
        &recording,
        &[missing_source],
        &shared,
    );
    assert_eq!(f.storage.txn_frontier(), frontier);
    assert!(!lease.is_available());
    assert!(SourcePlaybackLease::register(f.storage.clone(), &recording).is_err());
    assert!(unrelated.is_available());
    assert!(shared.global_failure().is_some());
}
#[test]
fn one_source_failure_quarantines_only_its_epoch_and_completes_healthy_peer() {
    exercise_source_custody_scope(false);
}
#[test]
fn explicit_global_provenance_failure_quarantines_all_source_epochs() {
    exercise_source_custody_scope(true);
}

fn runtime_cancellation_race(
    code: routing::Rejection,
) -> (Arc<Shared>, String, Result<(), String>) {
    let p = plan();
    let b = p.routes[0].source_id.clone();
    let shared = recovery_shared(&b);
    shared.stop.store(false, Ordering::SeqCst);
    let a = Uuid::new_v4().to_string();
    let (started_tx, started_rx) = mpsc::channel();
    let (cancelled_tx, cancelled_rx) = mpsc::channel();
    let worker_shared = shared.clone();
    let worker_a = a.clone();
    let worker = thread::spawn(move || {
        started_rx.recv().unwrap();
        worker_shared.fail(Some(&worker_a), "A foreign renderer observed");
        cancelled_tx.send(()).unwrap();
    });
    let result = validate_runtime_decisions(
        &p,
        &shared,
        || true,
        |source| {
            assert_eq!(source, b);
            started_tx.send(()).unwrap();
            cancelled_rx.recv().unwrap();
            Err(routing::RouteError {
                code: code.clone(),
                message: "controlled observer decision".into(),
            })
        },
        |_| None,
    );
    worker.join().unwrap();
    (shared, b, result)
}
#[test]
fn runtime_observer_revocation_caused_by_peer_cancellation_does_not_fault_healthy_peer() {
    let (shared, b, result) = runtime_cancellation_race(routing::Rejection::InventoryError);
    assert!(
        result.is_ok(),
        "known cancellation must discard induced observer revocation"
    );
    assert!(shared.source_failure(&b).is_none());
    assert_eq!(
        lock(&shared.status).first_failure.as_deref(),
        Some("A foreign renderer observed")
    );
    assert!(shared.stop.load(Ordering::SeqCst));
    assert!(shared.global_failure().is_none());
}
#[test]
fn runtime_independent_policy_rejection_is_retained_despite_peer_cancellation() {
    let (shared, b, result) = runtime_cancellation_race(routing::Rejection::UnknownSession);
    assert!(result.is_err());
    assert!(shared
        .source_failure(&b)
        .unwrap()
        .contains("controlled observer decision"));
    assert_eq!(
        lock(&shared.status).first_failure.as_deref(),
        Some("A foreign renderer observed")
    );
}

fn guard_rejection_with_sink_fault(
    sink_fault: Option<String>,
) -> (Arc<Shared>, String, Result<(), String>) {
    let p = plan();
    let a = p.routes[0].source_id.clone();
    let shared = recovery_shared(&a);
    shared.stop.store(false, Ordering::SeqCst);
    let result = validate_runtime_decisions(
        &p,
        &shared,
        || true,
        |_| {
            Err(routing::RouteError {
                code: routing::Rejection::InventoryError,
                message: "live native capture instance absent/inactive/ambiguous (endpoint=found; sessions=known:2; proofMatches=active:0,inactive:1,expired:0,unknownState:0; exactActive=0)".into(),
            })
        },
        |source| {
            assert_eq!(source, a);
            sink_fault.clone()
        },
    );
    (shared, a, result)
}
#[test]
fn runtime_guard_attributes_own_stream_stop_to_the_earlier_sink_fault() {
    // #112: a private-spool stall filled the queue, the native worker failed
    // QueueFull and stopped its own stream, and the 100 ms guard then saw that
    // session Inactive before the stalled writer could publish the sink fault.
    let queue_full = "native capture: source packet sink failed: QueueFull { dropped: FrameSpan { start: 1662653, end: 1663133 } }";
    let (shared, a, result) = guard_rejection_with_sink_fault(Some(queue_full.into()));
    assert_eq!(result.unwrap_err(), queue_full);
    assert_eq!(shared.source_failure(&a).as_deref(), Some(queue_full));
    assert_eq!(
        lock(&shared.status).first_failure.as_deref(),
        Some(queue_full)
    );
    assert!(
        shared.stop.load(Ordering::SeqCst),
        "the source still fails closed"
    );
}
#[test]
fn issue_112_stalled_writer_overflow_is_reported_as_queue_full_not_guard() {
    // Replays E5 candidate 8df7468: the writer stalls (never drains), the
    // routed queue fills at production capacity, the native producer faults
    // QueueFull and stops its stream, and the guard then sees it Inactive.
    let p = plan();
    let a = p.routes[0].source_id.clone();
    let b = Uuid::new_v4().to_string();
    let origin = 10_010_000u64;
    let native_origin = 10_000_000u64;
    let (mut producer, receiver) = sink::packet_channel(
        sink::SourcePacketScope::new(
            Uuid::parse_str(&a).unwrap(),
            1,
            "endpoint".into(),
            RATE,
            origin,
        )
        .unwrap(),
        QUEUE_CAPACITY,
    )
    .unwrap();
    let healthy = sink::packet_channel(
        sink::SourcePacketScope::new(
            Uuid::parse_str(&b).unwrap(),
            1,
            "endpoint-b".into(),
            RATE,
            origin,
        )
        .unwrap(),
        QUEUE_CAPACITY,
    )
    .unwrap();
    let probes = vec![
        (b.clone(), healthy.1.fault_probe()),
        (a.clone(), receiver.fault_probe()),
    ];
    producer.bind_native_clock(native_origin, RATE).unwrap();
    producer
        .confirm_native_ready(native_origin + 1_000)
        .unwrap();
    let stamp = |index: usize| {
        let first = index as u64 * 480;
        sink::PacketStamp {
            first_sample: first,
            silence_before: None,
            native_index: first,
            native_qpc_hns: native_origin + first * 10_000_000 / u64::from(RATE),
            observed_qpc_hns: if index == 0 {
                origin - 1
            } else {
                origin + first * 10_000_000 / u64::from(RATE)
            },
            native_flags: 0,
        }
    };
    // Before the overflow the guard rejection keeps its own reason path.
    assert_eq!(recorded_sink_failure(&probes, &a), None);
    for index in 0..QUEUE_CAPACITY {
        producer.push_native(stamp(index), vec![7; 480]).unwrap();
    }
    let fault = producer
        .push_native(stamp(QUEUE_CAPACITY), vec![7; 480])
        .unwrap_err();
    assert!(matches!(fault, sink::SinkFault::QueueFull { .. }));
    // What the native worker sends as StreamFailed and the stalled source
    // worker would publish much later.
    let worker_text = format!(
        "native capture: {}",
        crate::live_system_audio::packet_sink_failure(&fault)
    );
    assert!(worker_text.starts_with("native capture: source packet sink failed: QueueFull"));
    assert_eq!(recorded_sink_failure(&probes, &b), None);

    let shared = recovery_shared(&a);
    shared.stop.store(false, Ordering::SeqCst);
    let result = validate_runtime_decisions(
        &p,
        &shared,
        || true,
        |source| {
            assert_eq!(source, a);
            Err(routing::RouteError {
                code: routing::Rejection::InventoryError,
                message: "live native capture instance absent/inactive/ambiguous (endpoint=found; sessions=known:3; proofMatches=active:0,inactive:1,expired:0,unknownState:0; exactActive=0)".into(),
            })
        },
        |source| recorded_sink_failure(&probes, source),
    );
    assert_eq!(result.unwrap_err(), worker_text);
    assert_eq!(
        shared.source_failure(&a).as_deref(),
        Some(worker_text.as_str())
    );
    assert_eq!(
        lock(&shared.status).first_failure.as_deref(),
        Some(worker_text.as_str())
    );
    assert!(
        shared.stop.load(Ordering::SeqCst),
        "the group still fails closed"
    );
    // The stalled worker wakes and publishes its StreamFailed: one cause stays.
    shared.fail(Some(&a), &worker_text);
    assert_eq!(
        shared.source_failure(&a).as_deref(),
        Some(worker_text.as_str())
    );
    drop(receiver);
}
#[test]
fn group_not_ready_after_own_sink_fault_reports_that_source_fault() {
    // The faulted producer revokes its lease when it stops its stream, so the
    // group observer can report not-ready before any per-source decision.
    let p = plan();
    let a = p.routes[0].source_id.clone();
    let shared = recovery_shared(&a);
    shared.stop.store(false, Ordering::SeqCst);
    let queue_full = "native capture: source packet sink failed: QueueFull { dropped: FrameSpan { start: 973257, end: 973737 } }";
    let result = validate_runtime_decisions(
        &p,
        &shared,
        || false,
        |_| panic!("revoked group must not read per-source decisions"),
        |source| (source == a).then(|| queue_full.to_owned()),
    );
    assert_eq!(result.unwrap_err(), queue_full);
    assert_eq!(shared.source_failure(&a).as_deref(), Some(queue_full));
    assert_eq!(shared.global_failure(), None);
    assert_eq!(
        lock(&shared.status).first_failure.as_deref(),
        Some(queue_full)
    );
    assert!(shared.stop.load(Ordering::SeqCst));
}
#[test]
fn group_not_ready_without_sink_fault_stays_a_global_failure() {
    let p = plan();
    let shared = recovery_shared(&p.routes[0].source_id);
    shared.stop.store(false, Ordering::SeqCst);
    let result = validate_runtime_decisions(&p, &shared, || false, |_| panic!("no read"), |_| None);
    assert_eq!(
        result.unwrap_err(),
        "native owner group revoked or not ready"
    );
    assert_eq!(
        shared.global_failure().as_deref(),
        Some("native owner group revoked or not ready")
    );
}
#[test]
fn runtime_guard_rejection_without_sink_fault_keeps_guard_reason() {
    let (shared, a, result) = guard_rejection_with_sink_fault(None);
    let reason = result.unwrap_err();
    assert!(reason.starts_with(&format!(
        "source {a} runtime route: live native capture instance"
    )));
    assert_eq!(shared.source_failure(&a).as_deref(), Some(reason.as_str()));
    assert!(shared.stop.load(Ordering::SeqCst));
}
#[test]
fn cancellation_intent_blocks_observer_reads_before_native_stop_flag_is_set() {
    let p = plan();
    let shared = recovery_shared(&p.routes[0].source_id);
    shared.stop.store(false, Ordering::SeqCst);
    shared.cancel_requested.store(true, Ordering::SeqCst);
    assert!(validate_runtime_decisions(
        &p,
        &shared,
        || panic!("observer readiness read after cancellation intent"),
        |_| panic!("source read after cancellation intent"),
        |_| panic!("sink fault read after cancellation intent")
    )
    .is_ok());
    assert!(!shared.stop.load(Ordering::SeqCst));
    assert!(!shared.failed());
}
#[test]
fn group_cancellation_during_readiness_does_not_create_global_uncertainty() {
    let p = plan();
    let shared = recovery_shared(&p.routes[0].source_id);
    shared.stop.store(false, Ordering::SeqCst);
    let a = Uuid::new_v4().to_string();
    assert!(validate_runtime_decisions(
        &p,
        &shared,
        || {
            shared.fail(Some(&a), "A native source failed");
            false
        },
        |_| panic!("revoked source read"),
        |_| panic!("sink fault read for revoked group")
    )
    .is_ok());
    assert!(shared.global_failure().is_none());
    assert!(shared.source_failure(&p.routes[0].source_id).is_none());
}
/// #126: a default role that Windows moved onto a routed endpoint during
/// capture is reported at Stop, but it does not fail or quarantine the source.
#[test]
fn final_default_role_move_keeps_the_source_and_records_a_warning() {
    let p = plan();
    let source = p.routes[0].source_id.clone();
    let shared = recovery_shared(&source);
    let passed = check_final_sources(&p, &shared, |_| {
        Ok(Some(
            "Windows assigned a default role to this routed endpoint".into(),
        ))
    });
    assert!(passed);
    assert!(shared.source_failure(&source).is_none());
    assert!(lock(&shared.status).first_failure.is_none());
    let warnings = lock(&shared.status).warnings.clone();
    assert!(
        warnings
            .iter()
            .any(|w| w.contains(&source) && w.contains("default role")),
        "{warnings:?}"
    );
}
fn exercise_post_runtime_finalization(reject_b: bool, global_error: bool) {
    let mut p = plan();
    let a = p.routes[0].source_id.clone();
    let mut b_route = p.routes[0].clone();
    b_route.source_id = Uuid::new_v4().to_string();
    b_route.endpoint_id = "second-endpoint".into();
    let b = b_route.source_id.clone();
    p.routes.push(b_route);
    let shared = recovery_shared(&a);
    {
        let mut status = lock(&shared.status);
        let mut peer = status.sources[0].clone();
        peer.source_id = b.clone();
        status.sources.push(peer);
    }
    shared.fail(Some(&a), "A writer-local failure");
    // These synthetic joins exercise coordinator control only, not native proof.
    let joined = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut joins = p
        .routes
        .iter()
        .map(|route| {
            let mut report = complete_report();
            report.source_id = route.source_id.clone();
            let joined = joined.clone();
            thread::spawn(move || {
                joined.fetch_add(1, Ordering::SeqCst);
                report
            })
        })
        .collect::<Vec<_>>();
    let mut reports = vec![];
    let mut checked = vec![];
    let execution = if global_error {
        Err(ExecutionFailure::Global(
            "late global clock uncertainty".into(),
        ))
    } else {
        Err(ExecutionFailure::Recorded)
    };
    let passed = drain_and_finalize(
        execution,
        &mut joins,
        &mut reports,
        &p,
        &shared,
        |selected| {
            assert_eq!(
                joined.load(Ordering::SeqCst),
                2,
                "final native checks precede no owned join"
            );
            assert_eq!(selected.routes.len(), 1);
            checked.push(selected.routes[0].source_id.clone());
            if reject_b {
                Err("B final foreign renderer".into())
            } else {
                Ok(None)
            }
        },
    );
    assert!(joins.is_empty());
    assert_eq!(reports.len(), 2);
    assert_eq!(
        lock(&shared.status).first_failure.as_deref(),
        Some("A writer-local failure")
    );
    if global_error {
        assert!(checked.is_empty());
        assert_eq!(
            shared.source_failure(&b).as_deref(),
            Some("late global clock uncertainty")
        );
        assert_eq!(
            shared.global_failure().as_deref(),
            Some("late global clock uncertainty")
        );
    } else {
        assert_eq!(checked.as_slice(), std::slice::from_ref(&b));
        assert_eq!(passed, !reject_b);
        if reject_b {
            assert!(shared
                .source_failure(&b)
                .unwrap()
                .contains("B final foreign renderer"));
        } else {
            assert!(shared.source_failure(&b).is_none());
        }
        assert!(shared.global_failure().is_none());
    }
}
#[test]
fn runtime_error_still_requires_fresh_final_admission_for_healthy_peer_after_all_joins() {
    exercise_post_runtime_finalization(false, false);
}
#[test]
fn late_final_peer_rejection_is_scoped_and_not_masked_by_earlier_writer_failure() {
    exercise_post_runtime_finalization(true, false);
}
#[test]
fn later_global_execution_error_is_recorded_despite_prior_source_cause() {
    exercise_post_runtime_finalization(false, true);
}

fn exercise_three_source_closure(fault: bool) {
    let f = fixture();
    let recording = Uuid::new_v4().to_string();
    start_rows(
        &f.storage,
        &f.project,
        &recording,
        &Uuid::new_v4().to_string(),
        &f.root,
        None,
    )
    .unwrap();
    let regs = (0..3)
        .map(|i| CaptureSourceRegistration {
            id: Uuid::new_v4().to_string(),
            epoch: 1,
            kind: if i == 2 { "microphone" } else { "endpoint" }.into(),
            endpoint_id: Some(format!("device-{i}")),
            label: format!("source-{i}"),
            sample_rate: i64::from(RATE),
            clock_origin_qpc_hns: "10010000".into(),
            metadata: json!({}),
        })
        .collect::<Vec<_>>();
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        &regs,
    )
    .unwrap();
    let mut writers =
        CaptureSourceWriterGroup::new(f.storage.clone(), f.project.clone(), recording.clone())
            .unwrap();
    for reg in &regs {
        let mut writer = writers
            .spawn(SourceWriterOptions::new(reg.clone()))
            .unwrap();
        writer
            .try_push(SourcePcmPacket {
                source_id: reg.id.clone(),
                epoch: 1,
                first_frame: 0,
                pcm: vec![7; 96000],
            })
            .unwrap();
        let report = writer.finish();
        assert!(report.first_failure.is_none());
        assert!(report.durable_frames > 0);
    }
    let shared = recovery_shared(&regs[2].id);
    if fault {
        shared.fail(Some(&regs[2].id), "microphone fault");
    }
    let ids = regs.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    close_registered_sources(&f.storage, &f.project, &recording, &ids, &shared);
    let rows = ga::query(
        &f.storage,
        "capture_sources",
        &["id", "state"],
        vec![ga::eq("capture_sources", "recording_id", json!(recording))],
        10,
    )
    .unwrap();
    assert_eq!(rows.len(), 3);
    for reg in &regs {
        let row = rows
            .iter()
            .find(|row| row["capture_sources.id"] == reg.id)
            .unwrap();
        assert_eq!(
            row["capture_sources.state"],
            if fault && reg.kind == "microphone" {
                "quarantined"
            } else {
                "completed"
            }
        );
    }
    assert_eq!(
        ga::capture(&f.storage, &recording).unwrap().status,
        if fault { "partial" } else { "completed" }
    );
}

#[test]
fn three_source_closure_completes_two_routes_and_microphone() {
    exercise_three_source_closure(false);
}
#[test]
fn microphone_fault_quarantines_it_and_makes_three_source_recording_partial() {
    exercise_three_source_closure(true);
}

const CUSTODY_COLUMNS: [&str; 10] = [
    "project_id",
    "recording_id",
    "capture_epoch",
    "registration_attempt",
    "state",
    "closed_at",
    "last_sequence",
    "checkpoint_revision",
    "quarantine_json",
    "updated_at",
];
fn custody_row(f: &Fixture, source: &str) -> serde_json::Value {
    let rows = ga::query(
        &f.storage,
        "capture_sources",
        &CUSTODY_COLUMNS,
        vec![ga::eq("capture_sources", "id", json!(source))],
        2,
    )
    .unwrap();
    assert_eq!(rows.len(), 1);
    rows[0].clone()
}
/// A finished routed recording whose source ids the UI may resend unchanged.
fn finished_recording_with_source(f: &Fixture, kind: &str) -> (String, String) {
    let recording = Uuid::new_v4().to_string();
    start_rows(
        &f.storage,
        &f.project,
        &recording,
        &Uuid::new_v4().to_string(),
        &f.root,
        None,
    )
    .unwrap();
    let source = Uuid::new_v4().to_string();
    custody::register_capture_sources(
        &f.storage,
        &attempt(&f.storage).unwrap(),
        &f.project,
        &recording,
        &[CaptureSourceRegistration {
            id: source.clone(),
            epoch: 1,
            kind: kind.into(),
            endpoint_id: Some(format!("{kind}-endpoint")),
            label: "source".into(),
            sample_rate: i64::from(RATE),
            clock_origin_qpc_hns: "1234".into(),
            metadata: json!({}),
        }],
    )
    .unwrap();
    recording_terminal(&f.storage, &recording, "completed").unwrap();
    (recording, source)
}
fn count(f: &Fixture, table: &str) -> usize {
    ga::query(&f.storage, table, &["id"], vec![], 100)
        .unwrap()
        .len()
}
#[test]
fn reused_source_id_is_rejected_before_any_row_and_leaves_prior_custody_intact() {
    for kind in ["endpoint", "microphone"] {
        let f = fixture();
        let (prior, source) = finished_recording_with_source(&f, kind);
        let before = custody_row(&f, &source);
        let (recordings, jobs, events) = (
            count(&f, "recordings"),
            count(&f, "jobs"),
            count(&f, "audit_events"),
        );
        let mut p = plan();
        if kind == "endpoint" {
            p.routes[0].source_id = source.clone();
        } else {
            p.microphone = Some(routing::CaptureMicrophone {
                source_id: source.clone(),
                label: "mic".into(),
                endpoint_id: "mic-endpoint".into(),
            });
        }
        let guard = Arc::new(NativeCaptureGuard::default());
        let error = match start(f.storage.clone(), f.project.clone(), p, None, guard.clone()) {
            Err(routing::RouteStartError::Message(message)) => message,
            Err(other) => panic!("unexpected rejection {other:?}"),
            Ok(_) => panic!("reused {kind} source id must be rejected"),
        };
        assert!(
            error.contains("already belongs to another recording"),
            "{error}"
        );
        assert!(!guard.capture_is_active());
        // A rejected start creates no recording, job or audit row of its own.
        assert_eq!(count(&f, "recordings"), recordings);
        assert_eq!(count(&f, "jobs"), jobs);
        assert_eq!(count(&f, "audit_events"), events);
        assert_eq!(custody_row(&f, &source), before);
        assert_eq!(before["capture_sources.recording_id"], json!(prior));
        assert!(before["capture_sources.quarantine_json"].is_null());
        assert_eq!(ga::capture(&f.storage, &prior).unwrap().status, "completed");
    }
}
#[test]
fn failed_registration_cleanup_never_quarantines_another_recordings_source() {
    let f = fixture();
    let (prior, source) = finished_recording_with_source(&f, "endpoint");
    let before = custody_row(&f, &source);
    let mut p = plan();
    p.routes[0].source_id = source.clone();
    // A run whose registration was rejected owns no source custody.
    assert!(registered_source_ids(false, &p).is_empty());
    assert_eq!(registered_source_ids(true, &p), source_ids(&p));
    // Defense in depth: even if cleanup were handed a foreign id, the scope
    // check refuses before any custody write.
    let next = Uuid::new_v4().to_string();
    let shared = recovery_shared(&source);
    shared.fail(Some(&source), "registration rejected");
    quarantine_affected_sources(
        &f.storage,
        &f.project,
        &next,
        std::slice::from_ref(&source),
        &shared,
    );
    assert!(lock(&shared.status)
        .warnings
        .iter()
        .any(|warning| warning.contains("quarantine source scope changed")));
    assert_eq!(custody_row(&f, &source), before);
    assert_eq!(before["capture_sources.recording_id"], json!(prior));
    assert!(before["capture_sources.quarantine_json"].is_null());
}
