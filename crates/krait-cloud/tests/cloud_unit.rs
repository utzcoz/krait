// SPDX-License-Identifier: GPL-3.0-only

use krait_cloud::achievements::{
    sync_achievements_with_backend, AchievementRecord, AchievementRule, AchievementState,
    AchievementStore, XboxAchievementsClient,
};
use krait_cloud::notify::{
    notify_achievement_unlocked, notify_achievements_summary, NotificationConfig,
};
use krait_cloud::spool::{append_spool_event, SpoolEvent, SpoolReader};
use krait_cloud::sync::{
    compute_sync_status, sync_saves, CloudSaveBackend, ConflictPolicy, LocalDirBackend, RemoteSpec,
    SyncDirection, WebDavBackend, XboxConnectedStorageBackend,
};
use krait_cloud::XboxAuthContext;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("krait_cloud_{tag}_{}_{stamp}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct MockReq {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn spawn_mock_server<F>(handler: F) -> (String, thread::JoinHandle<()>)
where
    F: Fn(&MockReq) -> (u16, Vec<(String, String)>, Vec<u8>) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);
    let handle = thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut sock) = stream else {
                break;
            };
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let header_end = loop {
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos;
                }
                match sock.read(&mut tmp) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => buf.extend_from_slice(&tmp[..n]),
                }
            };
            let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
            let mut lines = head.split("\r\n");
            let req_line = lines.next().unwrap_or("");
            let mut parts = req_line.split_whitespace();
            let method = parts.next().unwrap_or("GET").to_owned();
            let path = parts.next().unwrap_or("/").to_owned();
            if method == "STOP" {
                let _ = sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                break;
            }
            let mut headers = HashMap::new();
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                }
            }
            let content_len = headers
                .get("content-length")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let mut body = buf[header_end + 4..].to_vec();
            while body.len() < content_len {
                match sock.read(&mut tmp) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => body.extend_from_slice(&tmp[..n]),
                }
            }
            body.truncate(content_len);

            let (status, resp_headers, resp_body) = handler(&MockReq {
                method,
                path,
                headers,
                body,
            });
            let mut out = format!(
                "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n",
                resp_body.len()
            );
            for (k, v) in resp_headers {
                out.push_str(&format!("{k}: {v}\r\n"));
            }
            out.push_str("\r\n");
            let _ = sock.write_all(out.as_bytes());
            if !resp_body.is_empty() && status != 204 && status != 304 {
                let _ = sock.write_all(&resp_body);
            }
            let _ = sock.flush();
        }
    });
    (format!("http://{addr}"), handle)
}

fn stop_server(base_url: &str, handle: thread::JoinHandle<()>) {
    let _ = krait_cloud::http::send(&krait_cloud::HttpRequest::new("STOP", base_url));
    let _ = handle.join();
}

#[test]
fn local_dir_three_way_sync_and_conflict_policies() {
    let root = temp_dir("local_sync");
    let save_a = root.join("client_a");
    let save_b = root.join("client_b");
    let remote_dir = root.join("remote");
    let backend = LocalDirBackend::new(remote_dir);
    let tid = "12345678";
    let scid = "00000000-0000-0000-0000-000012345678";

    fs::create_dir_all(save_a.join("slot1")).unwrap();
    fs::write(save_a.join("slot1/save.dat"), b"v1").unwrap();

    let st = compute_sync_status(&save_a, tid, scid, &backend).unwrap();
    assert_eq!(st.to_upload, vec!["slot1/save.dat"]);

    let r1 = sync_saves(
        &save_a,
        tid,
        scid,
        &backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::Newest,
    )
    .unwrap();
    assert_eq!(r1.uploaded, vec!["slot1/save.dat"]);

    let r2 = sync_saves(
        &save_b,
        tid,
        scid,
        &backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::Newest,
    )
    .unwrap();
    assert_eq!(r2.downloaded, vec!["slot1/save.dat"]);
    assert_eq!(fs::read(save_b.join("slot1/save.dat")).unwrap(), b"v1");

    // Concurrent edit -> conflict with KeepBoth.
    fs::write(save_a.join("slot1/save.dat"), b"from_a").unwrap();
    sync_saves(
        &save_a,
        tid,
        scid,
        &backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();

    fs::write(save_b.join("slot1/save.dat"), b"from_b").unwrap();
    let r_both = sync_saves(
        &save_b,
        tid,
        scid,
        &backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::KeepBoth,
    )
    .unwrap();
    assert_eq!(r_both.conflicts.len(), 1);
    assert_eq!(r_both.conflicts[0].resolution, "keep_both");
    assert!(r_both.conflicts[0].backup_path.is_some());
    assert_eq!(fs::read(save_b.join("slot1/save.dat")).unwrap(), b"from_a");
    let conflict_copy = save_b.join(&r_both.uploaded[0]);
    assert_eq!(fs::read(conflict_copy).unwrap(), b"from_b");

    // Conflict with KeepLocal vs KeepRemote.
    fs::write(save_a.join("slot1/save.dat"), b"a_wins").unwrap();
    sync_saves(
        &save_a,
        tid,
        scid,
        &backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    fs::write(save_b.join("slot1/save.dat"), b"b_loses").unwrap();
    let r_remote = sync_saves(
        &save_b,
        tid,
        scid,
        &backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert_eq!(r_remote.conflicts[0].resolution, "keep_remote");
    assert_eq!(fs::read(save_b.join("slot1/save.dat")).unwrap(), b"a_wins");

    fs::write(save_a.join("slot1/save.dat"), b"a_loses").unwrap();
    sync_saves(
        &save_a,
        tid,
        scid,
        &backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    fs::write(save_b.join("slot1/save.dat"), b"b_wins").unwrap();
    let r_local = sync_saves(
        &save_b,
        tid,
        scid,
        &backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    assert_eq!(r_local.conflicts[0].resolution, "keep_local");

    // Deletion propagation.
    fs::remove_file(save_b.join("slot1/save.dat")).unwrap();
    let r_del = sync_saves(
        &save_b,
        tid,
        scid,
        &backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::Newest,
    )
    .unwrap();
    assert_eq!(r_del.deleted_remote, vec!["slot1/save.dat"]);

    let r_pull_del = sync_saves(
        &save_a,
        tid,
        scid,
        &backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::Newest,
    )
    .unwrap();
    assert_eq!(r_pull_del.deleted_local, vec!["slot1/save.dat"]);
    assert!(!save_a.join("slot1/save.dat").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn webdav_backend_roundtrip_over_loopback() {
    let store: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
    let seen_auth = Arc::new(Mutex::new(false));
    let store_c = Arc::clone(&store);
    let auth_c = Arc::clone(&seen_auth);

    let (base_url, server) = spawn_mock_server(move |req| {
        if req.headers.get("authorization").map(String::as_str) == Some("Basic dXNlcjpwYXNz") {
            *auth_c.lock().unwrap() = true;
        }
        match req.method.as_str() {
            "MKCOL" => (201, vec![], vec![]),
            "PUT" => {
                store_c
                    .lock()
                    .unwrap()
                    .insert(req.path.clone(), req.body.clone());
                (201, vec![("ETag".to_owned(), "\"e1\"".to_owned())], vec![])
            }
            "GET" => match store_c.lock().unwrap().get(&req.path) {
                Some(bytes) => (200, vec![], bytes.clone()),
                None => (404, vec![], vec![]),
            },
            "DELETE" => {
                store_c.lock().unwrap().remove(&req.path);
                (204, vec![], vec![])
            }
            _ => (405, vec![], vec![]),
        }
    });

    let root = temp_dir("webdav");
    let save_a = root.join("a");
    let save_b = root.join("b");
    fs::create_dir_all(&save_a).unwrap();
    fs::write(save_a.join("progress.bin"), b"webdav-payload").unwrap();

    let spec = RemoteSpec::parse(&format!(
        "dav://{}",
        base_url.strip_prefix("http://").unwrap()
    ))
    .unwrap();
    assert!(matches!(spec, RemoteSpec::WebDav { .. }));

    let backend = WebDavBackend::new(
        base_url.clone(),
        Some("user".to_owned()),
        Some("pass".to_owned()),
        None,
    );
    let r_up = sync_saves(
        &save_a,
        "1234ABCD",
        "scid-1",
        &backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    assert_eq!(r_up.uploaded, vec!["progress.bin"]);

    let r_down = sync_saves(
        &save_b,
        "1234ABCD",
        "scid-1",
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert_eq!(r_down.downloaded, vec!["progress.bin"]);
    assert_eq!(
        fs::read(save_b.join("progress.bin")).unwrap(),
        b"webdav-payload"
    );
    assert!(*seen_auth.lock().unwrap());

    stop_server(&base_url, server);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn xbox_connected_storage_mock_protocol() {
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let blobs: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
    blobs
        .lock()
        .unwrap()
        .insert("slot1/data.bin".to_owned(), b"cloud-save".to_vec());

    let seen_c = Arc::clone(&seen);
    let blobs_c = Arc::clone(&blobs);
    let (base_url, server) = spawn_mock_server(move |req| {
        assert_eq!(
            req.headers.get("authorization").map(String::as_str),
            Some("XBL3.0 x=uhs;tok")
        );
        assert_eq!(
            req.headers
                .get("x-xbl-contract-version")
                .map(String::as_str),
            Some("107")
        );
        seen_c
            .lock()
            .unwrap()
            .push(format!("{} {}", req.method, req.path));

        if req.path.ends_with("/lock") {
            return (200, vec![], vec![]);
        }
        if req.path.contains("?maxItems=100") {
            let body = br#"{"blobs":[{"name":"slot1"}]}"#.to_vec();
            return (200, vec![], body);
        }
        if req.path.ends_with("/slot1") && req.method == "GET" {
            let body = br#"{"blobs":[{"name":"data.bin","size":10,"etag":"\"h1\""}]}"#.to_vec();
            return (200, vec![], body);
        }
        if req.path.ends_with("/slot1/data.bin") && req.method == "GET" {
            return (
                200,
                vec![],
                blobs_c.lock().unwrap()["slot1/data.bin"].clone(),
            );
        }
        if req.path.ends_with("/slot2/new.bin") && req.method == "PUT" {
            blobs_c
                .lock()
                .unwrap()
                .insert("slot2/new.bin".to_owned(), req.body.clone());
            return (200, vec![("ETag".to_owned(), "\"h2\"".to_owned())], vec![]);
        }
        (404, vec![], vec![])
    });

    let root = temp_dir("xbl_cs");
    fs::create_dir_all(root.join("slot2")).unwrap();
    fs::write(root.join("slot2/new.bin"), b"upload-me").unwrap();

    let auth = XboxAuthContext {
        xuid: "2533276054864201".to_owned(),
        gamertag: "KraitPlayer".to_owned(),
        authorization: "XBL3.0 x=uhs;tok".to_owned(),
        scid: "scid-x".to_owned(),
        title_id: "12345678".to_owned(),
        not_after_epoch: None,
        pfn: None,
    };
    let backend = XboxConnectedStorageBackend::new(auth, Some(base_url.clone()));
    let report = sync_saves(
        &root,
        "12345678",
        "scid-x",
        &backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::Newest,
    )
    .unwrap();
    assert_eq!(report.downloaded, vec!["slot1/data.bin"]);
    assert_eq!(report.uploaded, vec!["slot2/new.bin"]);
    assert_eq!(
        fs::read(root.join("slot1/data.bin")).unwrap(),
        b"cloud-save"
    );

    let log = seen.lock().unwrap();
    assert!(log
        .iter()
        .any(|l| l.starts_with("POST ") && l.ends_with("/lock")));
    assert!(log
        .iter()
        .any(|l| l.starts_with("DELETE ") && l.ends_with("/lock")));

    stop_server(&base_url, server);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn xbox_connected_storage_real_atoms_pfn_pagination_and_etag_skip() {
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_c = Arc::clone(&seen);
    let (base_url, server) = spawn_mock_server(move |req| {
        assert_eq!(
            req.headers.get("authorization").map(String::as_str),
            Some("XBL3.0 x=uhs;devtok")
        );
        assert_eq!(
            req.headers
                .get("x-xbl-contract-version")
                .map(String::as_str),
            Some("107")
        );
        assert_eq!(
            req.headers.get("x-xbl-pfn").map(String::as_str),
            Some("SamplePub.SampleTitle_abc123def4567")
        );
        seen_c
            .lock()
            .unwrap()
            .push(format!("{} {}", req.method, req.path));

        if req.path.ends_with("?maxItems=100") && req.path.contains("/scids/scid-real?") {
            let body = br#"{"blobs":[{"fileName":"World1,savedgame","displayName":"World1","etag":"\"e1\"","clientFileTime":"2026-12-01T12:00:00Z","size":11}],"pagingInfo":{"totalItems":2,"continuationToken":"tok2"}}"#.to_vec();
            return (200, vec![], body);
        }
        if req.path.contains("continuationToken=tok2") {
            let body = br#"{"blobs":[{"fileName":"UserOption,savedgame","displayName":"UserOption","etag":"\"e2\"","clientFileTime":"2026-12-02T12:00:00Z","size":10}],"pagingInfo":{"totalItems":2,"continuationToken":null}}"#.to_vec();
            return (200, vec![], body);
        }
        if req.path.contains("/World1%2Csavedgame?maxItems=100") {
            let body =
                br#"{"atoms":{"Data":"11111111-2222-3333-4444-555555555555,binary"}}"#.to_vec();
            return (200, vec![], body);
        }
        if req.path.contains("/UserOption%2Csavedgame?maxItems=100") {
            let body =
                br#"{"atoms":{"Data":"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee,binary"}}"#.to_vec();
            return (200, vec![], body);
        }
        if req
            .path
            .ends_with("/scids/scid-real/11111111-2222-3333-4444-555555555555,binary")
        {
            assert_eq!(req.headers.get("accept").map(String::as_str), Some("*/*"));
            return (200, vec![], b"world-bytes".to_vec());
        }
        if req
            .path
            .ends_with("/scids/scid-real/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee,binary")
        {
            assert_eq!(req.headers.get("accept").map(String::as_str), Some("*/*"));
            return (200, vec![], b"opts-bytes".to_vec());
        }
        (404, vec![], vec![])
    });

    let root = temp_dir("xbl_cs_atoms");
    let auth = XboxAuthContext {
        xuid: "2533276054864201".to_owned(),
        gamertag: "SamplePlayer".to_owned(),
        authorization: "XBL3.0 x=uhs;devtok".to_owned(),
        scid: "scid-real".to_owned(),
        title_id: "12345678".to_owned(),
        not_after_epoch: None,
        pfn: Some("SamplePub.SampleTitle_abc123def4567".to_owned()),
    };
    let backend = XboxConnectedStorageBackend::new(auth, Some(base_url.clone()));

    let r1 = sync_saves(
        &root,
        "12345678",
        "scid-real",
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert_eq!(r1.downloaded, vec!["UserOption/Data", "World1/Data"]);
    assert_eq!(fs::read(root.join("World1/Data")).unwrap(), b"world-bytes");
    assert_eq!(
        fs::read(root.join("UserOption/Data")).unwrap(),
        b"opts-bytes"
    );

    let container_gets_after_pull1 = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.contains("%2Csavedgame"))
        .count();
    assert_eq!(container_gets_after_pull1, 2);
    let downloads_after_pull1 = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.ends_with(",binary"))
        .count();
    assert_eq!(downloads_after_pull1, 2);
    assert!(!seen.lock().unwrap().iter().any(|l| l.contains("/lock")));

    // Second pull with identical container ETags must skip per-container GETs and atom downloads.
    let r2 = sync_saves(
        &root,
        "12345678",
        "scid-real",
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert!(r2.downloaded.is_empty());
    assert_eq!(r2.unchanged, 2);
    let container_gets_after_pull2 = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.contains("%2Csavedgame"))
        .count();
    assert_eq!(container_gets_after_pull2, 2);
    let downloads_after_pull2 = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.ends_with(",binary"))
        .count();
    assert_eq!(downloads_after_pull2, 2);

    // Third pull confirms ETags remain preserved across unchanged sync passes.
    let r3 = sync_saves(
        &root,
        "12345678",
        "scid-real",
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert!(r3.downloaded.is_empty());
    assert_eq!(r3.unchanged, 2);
    let container_gets_after_pull3 = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.contains("%2Csavedgame"))
        .count();
    assert_eq!(container_gets_after_pull3, 2);
    let downloads_after_pull3 = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.ends_with(",binary"))
        .count();
    assert_eq!(downloads_after_pull3, 2);

    // Safe read-only mode refuses upload/delete on atom-protocol backends.
    assert!(krait_cloud::CloudSaveBackend::upload_blob(
        &backend,
        "12345678",
        "scid-real",
        "World1/Data",
        b"x"
    )
    .is_err());
    assert!(krait_cloud::CloudSaveBackend::delete_blob(
        &backend,
        "12345678",
        "scid-real",
        "World1/Data"
    )
    .is_err());

    stop_server(&base_url, server);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn xbox_connected_storage_opt_in_atom_push_commit_and_412_conflict() {
    #[derive(Default)]
    struct MockState {
        containers: std::collections::BTreeMap<
            String,
            (String, std::collections::BTreeMap<String, String>),
        >,
        atoms: std::collections::HashMap<String, Vec<u8>>,
        last_put_query: Option<String>,
        last_if_match: Option<String>,
        deleted_containers: Vec<String>,
        container_gets: usize,
    }

    let state = Arc::new(Mutex::new(MockState::default()));
    {
        let mut st = state.lock().unwrap();
        let mut atoms = std::collections::BTreeMap::new();
        atoms.insert(
            "Data".to_owned(),
            "11111111-2222-3333-4444-555555555555,binary".to_owned(),
        );
        st.containers
            .insert("World1".to_owned(), ("\"e1\"".to_owned(), atoms));
        st.atoms.insert(
            "11111111-2222-3333-4444-555555555555,binary".to_owned(),
            b"v1".to_vec(),
        );
    }

    let state_c = Arc::clone(&state);
    let (base_url, server) = spawn_mock_server(move |req| {
        let mut st = state_c.lock().unwrap();
        if req.method == "GET" && req.path.contains("/scids/scid-w?maxItems=100") {
            let blobs: Vec<serde_json::Value> = st
                .containers
                .iter()
                .map(|(name, (etag, _))| {
                    serde_json::json!({
                        "fileName": format!("{name},savedgame"),
                        "displayName": name,
                        "etag": etag,
                        "clientFileTime": "2026-12-30T12:00:00Z",
                        "size": 2
                    })
                })
                .collect();
            let body =
                serde_json::json!({ "blobs": blobs, "pagingInfo": { "continuationToken": null } });
            return (200, vec![], serde_json::to_vec(&body).unwrap());
        }
        if req.method == "GET" && req.path.contains("/World1%2Csavedgame?maxItems=100") {
            st.container_gets += 1;
            if let Some((_, atoms)) = st.containers.get("World1") {
                let body = serde_json::json!({ "atoms": atoms });
                return (200, vec![], serde_json::to_vec(&body).unwrap());
            }
            return (404, vec![], vec![]);
        }
        if req.method == "GET" && req.path.ends_with(",binary") {
            let spec = req.path.rsplit('/').next().unwrap_or("");
            if let Some(bytes) = st.atoms.get(spec) {
                return (200, vec![], bytes.clone());
            }
            return (404, vec![], vec![]);
        }
        if req.method == "PUT" && req.path.ends_with(",binary") {
            let spec = req.path.rsplit('/').next().unwrap_or("").to_owned();
            st.atoms.insert(spec, req.body.clone());
            return (201, vec![], vec![]);
        }
        if req.method == "PUT" && req.path.contains("/World1%2Csavedgame") {
            let if_match = req.headers.get("if-match").cloned();
            st.last_put_query = req.path.split_once('?').map(|(_, q)| q.to_owned());
            st.last_if_match = if_match.clone();
            let Some((cur_etag, _)) = st.containers.get("World1").cloned() else {
                return (404, vec![], vec![]);
            };
            if if_match.as_deref() != Some(cur_etag.as_str()) {
                return (412, vec![], b"precondition failed".to_vec());
            }
            let val: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
            let mut next_atoms = std::collections::BTreeMap::new();
            for (k, v) in val["atoms"].as_object().unwrap() {
                next_atoms.insert(k.clone(), v.as_str().unwrap().to_owned());
            }
            let next_etag = "\"e2\"".to_owned();
            st.containers
                .insert("World1".to_owned(), (next_etag.clone(), next_atoms));
            return (200, vec![("ETag".to_owned(), next_etag)], vec![]);
        }
        if req.method == "DELETE" && req.path.contains("/World1%2Csavedgame") {
            let if_match = req.headers.get("if-match").cloned();
            let cur_etag = st.containers.get("World1").map(|(e, _)| e.clone());
            if cur_etag.as_deref() != if_match.as_deref() {
                return (412, vec![], b"precondition failed".to_vec());
            }
            st.containers.remove("World1");
            st.deleted_containers.push("World1".to_owned());
            return (204, vec![], vec![]);
        }
        (404, vec![], vec![])
    });

    let root = temp_dir("xbl_cs_write");
    let make_auth = || XboxAuthContext {
        xuid: "2533276054864201".to_owned(),
        gamertag: "SamplePlayer".to_owned(),
        authorization: "XBL3.0 x=uhs;devtok".to_owned(),
        scid: "scid-w".to_owned(),
        title_id: "12345678".to_owned(),
        not_after_epoch: None,
        pfn: Some("SamplePub.SampleTitle_abc123def4567".to_owned()),
    };

    // 1. Initial read-only pull downloads World1/Data.
    let ro_backend = XboxConnectedStorageBackend::new(make_auth(), Some(base_url.clone()));
    let r_pull = sync_saves(
        &root,
        "12345678",
        "scid-w",
        &ro_backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert_eq!(r_pull.downloaded, vec!["World1/Data"]);
    assert_eq!(fs::read(root.join("World1/Data")).unwrap(), b"v1");

    // 2. Mutate locally; default backend refuses push.
    fs::write(root.join("World1/Data"), b"v2-linux").unwrap();
    let err = sync_saves(
        &root,
        "12345678",
        "scid-w",
        &ro_backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap_err();
    assert!(err.contains("--allow-cloud-write"), "unexpected err: {err}");

    // 3. Opt-in backend uploads atom, commits container with If-Match, and backs up locally.
    let rw_backend = XboxConnectedStorageBackend::new(make_auth(), Some(base_url.clone()))
        .with_retail_write(true);
    let r_push = sync_saves(
        &root,
        "12345678",
        "scid-w",
        &rw_backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    assert_eq!(r_push.uploaded, vec!["World1/Data"]);

    let backup_dir = root.join(".krait_backups");
    let backup_entry = fs::read_dir(&backup_dir).unwrap().next().unwrap().unwrap();
    assert_eq!(
        fs::read(backup_entry.path().join("World1/Data")).unwrap(),
        b"v2-linux"
    );

    let new_spec = {
        let st = state.lock().unwrap();
        assert_eq!(st.last_if_match.as_deref(), Some("\"e1\""));
        let q = st.last_put_query.as_deref().unwrap_or("");
        assert!(q.contains("clientFileTime="), "missing clientFileTime: {q}");
        assert!(q.contains("displayName=World1"), "missing displayName: {q}");
        let spec = st.containers["World1"].1["Data"].clone();
        assert_ne!(spec, "11111111-2222-3333-4444-555555555555,binary");
        assert_eq!(st.atoms[&spec], b"v2-linux");
        spec
    };

    // 4. Status immediately after push matches new ETag fast path without extra container GET.
    let gets_before = state.lock().unwrap().container_gets;
    let status = compute_sync_status(&root, "12345678", "scid-w", &rw_backend).unwrap();
    assert!(status.to_upload.is_empty());
    assert!(status.to_download.is_empty());
    assert_eq!(status.unchanged, 1);
    assert_eq!(state.lock().unwrap().container_gets, gets_before);

    // 5. Simulate concurrent remote edit causing HTTP 412 on push.
    {
        let mut st = state.lock().unwrap();
        let mut atoms = std::collections::BTreeMap::new();
        atoms.insert("Data".to_owned(), new_spec.clone());
        st.containers
            .insert("World1".to_owned(), ("\"e3\"".to_owned(), atoms));
    }
    let stale_backend = XboxConnectedStorageBackend::new(make_auth(), Some(base_url.clone()))
        .with_retail_write(true);
    krait_cloud::CloudSaveBackend::fetch_manifest(&stale_backend, "12345678", "scid-w").unwrap();
    // Bump server ETag behind the backend's back while preserving stale baseline ETag.
    {
        let mut st = state.lock().unwrap();
        let mut atoms = std::collections::BTreeMap::new();
        atoms.insert("Data".to_owned(), new_spec);
        st.containers
            .insert("World1".to_owned(), ("\"e4\"".to_owned(), atoms));
    }
    // Use direct commit with stale ETag against server returning 412.
    let upload_err = krait_cloud::CloudSaveBackend::upload_blob(
        &stale_backend,
        "12345678",
        "scid-w",
        "World1/Data",
        b"v3-conflict",
    )
    .unwrap();
    assert_eq!(upload_err.rel_path, "World1/Data");
    let commit_err = krait_cloud::CloudSaveBackend::commit_manifest(
        &stale_backend,
        "12345678",
        "scid-w",
        &krait_cloud::SaveManifest::empty("12345678", "scid-w"),
    )
    .unwrap_err();
    assert!(
        commit_err.contains("HTTP 412 Precondition Failed"),
        "unexpected 412 error: {commit_err}"
    );

    // 6. Pull fresh ETag "e4", remove local save, and verify bidirectional sync deletes container.
    let fresh_backend = XboxConnectedStorageBackend::new(make_auth(), Some(base_url.clone()))
        .with_retail_write(true);
    let _ = sync_saves(
        &root,
        "12345678",
        "scid-w",
        &fresh_backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    fs::remove_file(root.join("World1/Data")).unwrap();
    let r_del = sync_saves(
        &root,
        "12345678",
        "scid-w",
        &fresh_backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    assert_eq!(r_del.deleted_remote, vec!["World1/Data"]);
    assert_eq!(state.lock().unwrap().deleted_containers, vec!["World1"]);

    stop_server(&base_url, server);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn xbox_connected_storage_parallel_batch_pull_multi_container() {
    let count = 12usize;
    let (base_url, server) = spawn_mock_server(move |req| {
        if req.method == "GET" && req.path.contains("/scids/scid-par?maxItems=100") {
            let blobs: Vec<serde_json::Value> = (0..count)
                .map(|i| {
                    serde_json::json!({
                        "fileName": format!("Slot{i:02},savedgame"),
                        "displayName": format!("Slot{i:02}"),
                        "etag": format!("\"e{i:02}\""),
                        "clientFileTime": "2026-12-30T12:00:00Z",
                        "size": 10
                    })
                })
                .collect();
            let body = serde_json::json!({
                "blobs": blobs,
                "pagingInfo": { "continuationToken": null }
            });
            return (200, vec![], serde_json::to_vec(&body).unwrap());
        }
        for i in 0..count {
            let marker = format!("/Slot{i:02}%2Csavedgame?maxItems=100");
            if req.method == "GET" && req.path.contains(&marker) {
                let body = serde_json::json!({
                    "atoms": { "Data": format!("00000000-0000-4000-8000-{i:012},binary") }
                });
                return (200, vec![], serde_json::to_vec(&body).unwrap());
            }
            let spec = format!("/scids/scid-par/00000000-0000-4000-8000-{i:012},binary");
            if req.method == "GET" && req.path.ends_with(&spec) {
                return (200, vec![], format!("payload-{i:02}").into_bytes());
            }
        }
        (404, vec![], vec![])
    });

    let root = temp_dir("xbl_cs_par_pull");
    let auth = XboxAuthContext {
        xuid: "2533276054864201".to_owned(),
        gamertag: "SamplePlayer".to_owned(),
        authorization: "XBL3.0 x=uhs;devtok".to_owned(),
        scid: "scid-par".to_owned(),
        title_id: "12345678".to_owned(),
        not_after_epoch: None,
        pfn: Some("SamplePub.SampleTitle_abc123def4567".to_owned()),
    };
    let backend = XboxConnectedStorageBackend::new(auth, Some(base_url.clone()));

    let r1 = sync_saves(
        &root,
        "12345678",
        "scid-par",
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert_eq!(r1.downloaded.len(), count);
    for i in 0..count {
        let got = fs::read(root.join(format!("Slot{i:02}/Data"))).unwrap();
        assert_eq!(got, format!("payload-{i:02}").into_bytes());
    }

    let r2 = sync_saves(
        &root,
        "12345678",
        "scid-par",
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert!(r2.downloaded.is_empty());
    assert_eq!(r2.unchanged, count);

    stop_server(&base_url, server);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn xbox_connected_storage_keys_by_filename_and_preserves_display_name() {
    let put_paths: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let put_paths_c = Arc::clone(&put_paths);
    let (base_url, server) = spawn_mock_server(move |req| {
        if req.method == "GET" && req.path.contains("/scids/scid-dn?maxItems=100") {
            let body = serde_json::json!({
                "blobs": [{
                    "fileName": "GameSlot,savedgame",
                    "displayName": "CustomDisplayLabel",
                    "etag": "\"e-dn-1\"",
                    "clientFileTime": "2026-12-30T12:00:00Z",
                    "size": 10
                }],
                "pagingInfo": { "continuationToken": null }
            });
            return (200, vec![], serde_json::to_vec(&body).unwrap());
        }
        if req.method == "GET" && req.path.contains("/GameSlot%2Csavedgame?maxItems=100") {
            let body = serde_json::json!({
                "atoms": { "PlayerData": "11111111-2222-4333-8444-555555555555,binary" }
            });
            return (200, vec![], serde_json::to_vec(&body).unwrap());
        }
        if req.method == "GET" && req.path.ends_with(",binary") {
            return (200, vec![], b"cloud-save".to_vec());
        }
        if req.method == "PUT" && req.path.ends_with(",binary") {
            return (201, vec![], vec![]);
        }
        if req.method == "PUT" && req.path.contains("/GameSlot%2Csavedgame?") {
            put_paths_c.lock().unwrap().push(req.path.clone());
            return (
                200,
                vec![("etag".to_owned(), "\"e-dn-2\"".to_owned())],
                vec![],
            );
        }
        (404, vec![], vec![])
    });

    let root = temp_dir("xbl_cs_disp_name");
    let auth = XboxAuthContext {
        xuid: "2533276054864201".to_owned(),
        gamertag: "SamplePlayer".to_owned(),
        authorization: "XBL3.0 x=uhs;devtok".to_owned(),
        scid: "scid-dn".to_owned(),
        title_id: "12345678".to_owned(),
        not_after_epoch: None,
        pfn: Some("SamplePub.SampleTitle_abc123def4567".to_owned()),
    };
    let backend =
        XboxConnectedStorageBackend::new(auth, Some(base_url.clone())).with_retail_write(true);

    let r1 = sync_saves(
        &root,
        "12345678",
        "scid-dn",
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert_eq!(r1.downloaded, vec!["GameSlot/PlayerData"]);
    assert_eq!(
        fs::read(root.join("GameSlot/PlayerData")).unwrap(),
        b"cloud-save"
    );
    assert!(!root.join("CustomDisplayLabel").exists());

    // Second pull hits etag baseline cache cleanly.
    let r2 = sync_saves(
        &root,
        "12345678",
        "scid-dn",
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert!(r2.downloaded.is_empty());
    assert_eq!(r2.unchanged, 1);

    // Updating and committing must preserve displayName=CustomDisplayLabel.
    fs::write(root.join("GameSlot/PlayerData"), b"cloud-save-v2").unwrap();
    let r3 = sync_saves(
        &root,
        "12345678",
        "scid-dn",
        &backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    assert_eq!(r3.uploaded, vec!["GameSlot/PlayerData"]);
    let puts = put_paths.lock().unwrap();
    assert_eq!(puts.len(), 1);
    assert!(
        puts[0].contains("displayName=CustomDisplayLabel"),
        "expected preserved displayName in {}",
        puts[0]
    );

    stop_server(&base_url, server);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn achievement_store_rules_and_cross_machine_sync() {
    let root = temp_dir("ach_store");
    let dir_a = root.join("a");
    let dir_b = root.join("b");
    let sync_root = root.join("sync");
    let backend = LocalDirBackend::new(sync_root);

    let mut store =
        AchievementStore::load_or_create(&dir_a, "12345678", "scid-1", "SampleTitle").unwrap();
    store.add_rule(AchievementRule {
        event_name: "WaveCleared".to_owned(),
        achievement_id: "ach_wave_10".to_owned(),
        target_count: 2,
        progress_per_event: None,
        name: "Wave Survivor".to_owned(),
        description: "Clear 2 waves".to_owned(),
        gamerscore: 50,
    });

    let first = store.record_game_event("WaveCleared", 1);
    assert_eq!(first.len(), 1);
    assert!(!first[0].newly_unlocked);
    assert_eq!(first[0].record.progress_percent, 50);

    let second = store.record_game_event("WaveCleared", 1);
    assert_eq!(second.len(), 1);
    assert!(second[0].newly_unlocked);
    assert_eq!(second[0].record.state, AchievementState::Achieved);

    // Monotonic progress guard.
    let regressed = store.update_progress("ach_wave_10", 20);
    assert!(!regressed.progress_changed);
    assert_eq!(regressed.record.progress_percent, 100);
    store.save().unwrap();

    let summary = store.summary();
    assert_eq!(summary.unlocked_count, 1);
    assert_eq!(summary.earned_gamerscore, 50);
    assert_eq!(summary.pending_sync_count, 1);

    let sync_a =
        sync_achievements_with_backend(&mut store, &backend, "12345678", "scid-1").unwrap();
    assert_eq!(sync_a.pushed_count, 1);
    assert_eq!(store.summary().pending_sync_count, 0);

    let mut store_b =
        AchievementStore::load_or_create(&dir_b, "12345678", "scid-1", "SampleTitle").unwrap();
    let sync_b =
        sync_achievements_with_backend(&mut store_b, &backend, "12345678", "scid-1").unwrap();
    assert_eq!(sync_b.pulled_count, 1);
    assert_eq!(sync_b.newly_unlocked, vec!["ach_wave_10"]);
    assert_eq!(store_b.summary().earned_gamerscore, 50);

    store_b.reset().unwrap();
    assert_eq!(store_b.summary().total_count, 0);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn xbox_achievements_v2_mock_pagination_and_push() {
    let pushed = Arc::new(Mutex::new(Vec::<String>::new()));
    let pushed_c = Arc::clone(&pushed);

    let (base_url, server) = spawn_mock_server(move |req| {
        assert_eq!(
            req.headers
                .get("x-xbl-contract-version")
                .map(String::as_str),
            Some("2")
        );
        if req.method == "GET" && !req.path.contains("continuationToken=") {
            let body = serde_json::json!({
                "achievements": [{
                    "id": "1",
                    "name": "First Win",
                    "description": "Win a match",
                    "lockedDescription": "Keep playing",
                    "progressState": "Achieved",
                    "isSecret": false,
                    "rewards": [{ "type": "Gamerscore", "value": "25" }],
                    "mediaAssets": [{ "type": "Icon", "url": "https://example.org/icon1.png" }]
                }],
                "pagingInfo": { "continuationToken": "page2" }
            });
            return (200, vec![], serde_json::to_vec(&body).unwrap());
        }
        if req.method == "GET" && req.path.contains("continuationToken=page2") {
            let body = serde_json::json!({
                "achievements": [{
                    "id": "2",
                    "name": "Veteran",
                    "description": "Reach level 10",
                    "progressState": "InProgress",
                    "rewards": [{ "type": "Gamerscore", "value": "75" }],
                    "progression": { "requirements": [{ "current": "5", "target": "10" }] }
                }],
                "pagingInfo": { "continuationToken": null }
            });
            return (200, vec![], serde_json::to_vec(&body).unwrap());
        }
        if req.method == "POST" && req.path.contains("/update/") {
            pushed_c
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&req.body).into_owned());
            return (304, vec![], vec![]);
        }
        (404, vec![], vec![])
    });

    let root = temp_dir("xbl_ach");
    let mut store =
        AchievementStore::load_or_create(&root, "12345678", "scid-ach", "SampleTitle").unwrap();
    let out = store.update_progress("2", 100);
    assert!(out.newly_unlocked);

    let auth = XboxAuthContext {
        xuid: "2533276054864201".to_owned(),
        gamertag: "KraitPlayer".to_owned(),
        authorization: "XBL3.0 x=uhs;tok".to_owned(),
        scid: "scid-ach".to_owned(),
        title_id: "12345678".to_owned(),
        not_after_epoch: None,
        pfn: None,
    };
    let client = XboxAchievementsClient::new(auth, Some(base_url.clone()));
    let report = client.sync_store(&mut store).unwrap();
    assert_eq!(report.pulled_count, 2);
    assert_eq!(report.pushed_count, 1);
    assert!(report.errors.is_empty());
    assert_eq!(report.newly_unlocked, vec!["1"]);
    assert_eq!(store.summary().earned_gamerscore, 100);
    assert_eq!(store.summary().pending_sync_count, 0);
    assert_eq!(pushed.lock().unwrap().len(), 1);
    assert!(pushed.lock().unwrap()[0].contains("\"percentComplete\":100"));

    stop_server(&base_url, server);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn spool_reader_and_disabled_notifications() {
    let root = temp_dir("spool");
    let spool_path = root.join("events.spool");
    let mut reader = SpoolReader::new(spool_path.clone());
    assert!(reader.poll().is_empty());

    append_spool_event(
        &spool_path,
        &SpoolEvent::AchievementUpdate {
            id: "ach_1".to_owned(),
            percent: 100,
        },
    )
    .unwrap();
    append_spool_event(&spool_path, &SpoolEvent::AchievementShowUi).unwrap();
    append_spool_event(
        &spool_path,
        &SpoolEvent::SaveDirty {
            container: "slot1".to_owned(),
        },
    )
    .unwrap();
    let events = reader.poll();
    assert_eq!(events.len(), 3);
    assert!(reader.poll().is_empty());

    let cfg = NotificationConfig::disabled();
    let rec = AchievementRecord {
        id: "ach_1".to_owned(),
        name: "First".to_owned(),
        gamerscore: 10,
        ..Default::default()
    };
    assert!(!notify_achievement_unlocked(&cfg, "SampleTitle", &rec));
    assert!(!notify_achievements_summary(
        &cfg,
        "SampleTitle",
        &Default::default()
    ));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn social_peoplehub_and_presence_clients_use_expected_headers() {
    let seen = Arc::new(Mutex::new(Vec::<(String, String, String, String)>::new()));
    let seen_cb = Arc::clone(&seen);
    let (base_url, server) = spawn_mock_server(move |req| {
        let cv = req
            .headers
            .get("x-xbl-contract-version")
            .cloned()
            .unwrap_or_default();
        let auth = req
            .headers
            .get("authorization")
            .cloned()
            .unwrap_or_default();
        seen_cb
            .lock()
            .unwrap()
            .push((req.method.clone(), req.path.clone(), cv, auth));

        if req.method == "GET" && req.path == "/users/xuid(10001)/summary" {
            return (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                br#"{"targetFollowingCount":5,"targetFollowerCount":9,"isCallerFollowingTarget":false,"isTargetFollowingCaller":false,"hasCallerMarkedTargetAsFavorite":false,"legacyFriendStatus":"None"}"#.to_vec(),
            );
        }
        if req.method == "GET"
            && req.path == "/users/xuid(10001)/people/social/decoration/presenceDetail"
        {
            return (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                br#"{"people":[{"xuid":"10002","gamertag":"FriendOne","isFavorite":true,"isFollowingCaller":true,"isFollowedByCaller":true,"presenceState":"Online","presenceText":"SampleTitle"}]}"#.to_vec(),
            );
        }
        if req.method == "GET" && req.path == "/users/xuid(10001)?level=all" {
            return (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                br#"{"xuid":"10001","state":"Online","cloaked":false}"#.to_vec(),
            );
        }
        if req.method == "POST" && req.path == "/users/batch" {
            let body = String::from_utf8_lossy(&req.body);
            assert!(body.contains("\"10002\"") && body.contains("\"10003\""));
            return (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                br#"[{"xuid":"10002","state":"Away"},{"xuid":"10003","state":"Offline"}]"#.to_vec(),
            );
        }
        (404, vec![], Vec::new())
    });

    let auth = "XBL3.0 x=test;token";
    let summary = krait_cloud::fetch_xbox_social_summary_with_base(10001, auth, &base_url).unwrap();
    assert_eq!(summary.following_count, 5);
    assert_eq!(summary.follower_count, 9);

    let friends = krait_cloud::fetch_xbox_friends_with_base(10001, auth, &base_url).unwrap();
    assert_eq!(friends.len(), 1);
    assert_eq!(friends[0].gamertag, "FriendOne");
    assert!(friends[0].is_favorite);

    let presence = krait_cloud::fetch_xbox_presence_with_base(10001, auth, &base_url).unwrap();
    assert_eq!(presence.user_state_code(), 1);

    let empty = krait_cloud::fetch_xbox_presence_batch_with_base(&[], auth, &base_url).unwrap();
    assert!(empty.is_empty());

    let batch =
        krait_cloud::fetch_xbox_presence_batch_with_base(&[10002, 10003], auth, &base_url).unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].user_state_code(), 2);
    assert_eq!(batch[1].user_state_code(), 3);

    let recorded = seen.lock().unwrap();
    assert_eq!(recorded.len(), 4);
    assert_eq!(
        recorded[0],
        (
            "GET".into(),
            "/users/xuid(10001)/summary".into(),
            "2".into(),
            auth.into()
        )
    );
    assert_eq!(
        recorded[1],
        (
            "GET".into(),
            "/users/xuid(10001)/people/social/decoration/presenceDetail".into(),
            "5".into(),
            auth.into()
        )
    );
    assert_eq!(
        recorded[2],
        (
            "GET".into(),
            "/users/xuid(10001)?level=all".into(),
            "3".into(),
            auth.into()
        )
    );
    assert_eq!(
        recorded[3],
        (
            "POST".into(),
            "/users/batch".into(),
            "3".into(),
            auth.into()
        )
    );

    stop_server(&base_url, server);
}

#[test]
fn http_chunked_binary_embedded_terminator_and_trailers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let payload = b"prefix0\r\n\r\nsuffix-binary\x00\xff";
    let handle = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = sock.read(&mut buf);
        let chunk_hex = format!("{:x};ext=val\r\n", payload.len());
        let mut raw = Vec::new();
        raw.extend_from_slice(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
        );
        raw.extend_from_slice(chunk_hex.as_bytes());
        raw.extend_from_slice(payload);
        raw.extend_from_slice(b"\r\n0\r\nX-Trailer: done\r\n\r\n");
        sock.write_all(&raw).unwrap();
        sock.flush().unwrap();
    });

    let req = krait_cloud::HttpRequest::new("GET", format!("http://{addr}/bin"));
    let resp = krait_cloud::send(&req).unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, payload);
    handle.join().unwrap();
}

#[test]
fn http_redirect_strips_auth_cross_origin_and_keeps_same_origin() {
    let target_seen = Arc::new(Mutex::new(
        Vec::<(String, Option<String>, Option<String>)>::new(),
    ));
    let target_cb = Arc::clone(&target_seen);
    let (s2_url, s2_handle) = spawn_mock_server(move |req| {
        target_cb.lock().unwrap().push((
            req.path.clone(),
            req.headers.get("authorization").cloned(),
            req.headers.get("signature").cloned(),
        ));
        (200, vec![], b"from-s2".to_vec())
    });

    let s2_url_clone = s2_url.clone();
    let s1_seen = Arc::new(Mutex::new(
        Vec::<(String, Option<String>, Option<String>)>::new(),
    ));
    let s1_cb = Arc::clone(&s1_seen);
    let (s1_url, s1_handle) = spawn_mock_server(move |req| {
        if req.path == "/redir-cross" {
            return (
                302,
                vec![("Location".into(), format!("{s2_url_clone}/dest"))],
                Vec::new(),
            );
        }
        if req.path == "/redir-same" {
            return (302, vec![("Location".into(), "/final".into())], Vec::new());
        }
        s1_cb.lock().unwrap().push((
            req.path.clone(),
            req.headers.get("authorization").cloned(),
            req.headers.get("signature").cloned(),
        ));
        (200, vec![], b"from-s1".to_vec())
    });

    let cross = krait_cloud::HttpRequest::new("GET", format!("{s1_url}/redir-cross"))
        .header("Authorization", "XBL3.0 x=u;secret")
        .header("Signature", "sig-val");
    let r_cross = krait_cloud::send(&cross).unwrap();
    assert_eq!(r_cross.body, b"from-s2");
    let s2_rec = target_seen.lock().unwrap();
    assert_eq!(s2_rec.len(), 1);
    assert_eq!(s2_rec[0].1, None);
    assert_eq!(s2_rec[0].2, None);

    let same = krait_cloud::HttpRequest::new("GET", format!("{s1_url}/redir-same"))
        .header("Authorization", "XBL3.0 x=u;secret")
        .header("Signature", "sig-val");
    let r_same = krait_cloud::send(&same).unwrap();
    assert_eq!(r_same.body, b"from-s1");
    let s1_rec = s1_seen.lock().unwrap();
    assert_eq!(s1_rec.len(), 1);
    assert_eq!(s1_rec[0].1.as_deref(), Some("XBL3.0 x=u;secret"));
    assert_eq!(s1_rec[0].2, None);

    stop_server(&s1_url, s1_handle);
    stop_server(&s2_url, s2_handle);
}

#[test]
fn http_skips_100_continue_and_retries_429() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        // 1st connection: PUT with 100 Continue + 200 OK.
        let (mut s1, _) = listener.accept().unwrap();
        let mut b = [0u8; 1024];
        let _ = s1.read(&mut b);
        s1.write_all(
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
        )
        .unwrap();
        s1.flush().unwrap();

        // 2nd connection: GET -> 429 Retry-After: 0.
        let (mut s2, _) = listener.accept().unwrap();
        let _ = s2.read(&mut b);
        s2.write_all(
            b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .unwrap();
        s2.flush().unwrap();

        // 3rd connection: GET retry -> 200 OK.
        let (mut s3, _) = listener.accept().unwrap();
        let _ = s3.read(&mut b);
        s3.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ndone")
            .unwrap();
        s3.flush().unwrap();
    });

    let put =
        krait_cloud::HttpRequest::new("PUT", format!("http://{addr}/up")).body(b"hi".to_vec());
    let put_resp = krait_cloud::send(&put).unwrap();
    assert_eq!(put_resp.status, 200);
    assert_eq!(put_resp.body, b"ok");

    let get = krait_cloud::HttpRequest::new("GET", format!("http://{addr}/poll"));
    let get_resp = krait_cloud::send(&get).unwrap();
    assert_eq!(get_resp.status, 200);
    assert_eq!(get_resp.body, b"done");

    handle.join().unwrap();
}

#[test]
fn sync_direction_invariants_prevent_cross_direction_mutations() {
    let root = temp_dir("dir_invariants");
    let save_a = root.join("client_a");
    let save_b = root.join("client_b");
    let remote = root.join("remote");
    let backend = LocalDirBackend::new(remote);
    let tid = "12345678";
    let scid = "00000000-0000-0000-0000-000012345678";

    // Seed common baseline on both clients.
    fs::create_dir_all(&save_a).unwrap();
    fs::write(save_a.join("both.dat"), b"base").unwrap();
    fs::write(save_a.join("del_rem.dat"), b"base").unwrap();
    fs::write(save_a.join("del_loc.dat"), b"base").unwrap();
    sync_saves(
        &save_a,
        tid,
        scid,
        &backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    sync_saves(
        &save_b,
        tid,
        scid,
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();

    // Mutate remote (A): edit both.dat, delete del_rem.dat, edit del_loc.dat.
    fs::write(save_a.join("both.dat"), b"remote-v2").unwrap();
    fs::remove_file(save_a.join("del_rem.dat")).unwrap();
    fs::write(save_a.join("del_loc.dat"), b"remote-v2").unwrap();
    sync_saves(
        &save_a,
        tid,
        scid,
        &backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();

    // Mutate local (B): edit both.dat, edit del_rem.dat, delete del_loc.dat.
    fs::write(save_b.join("both.dat"), b"local-v2").unwrap();
    fs::write(save_b.join("del_rem.dat"), b"local-v2").unwrap();
    fs::remove_file(save_b.join("del_loc.dat")).unwrap();

    // PullOnly + KeepLocal must NEVER delete local or mutate remote.
    let rep_pull = sync_saves(
        &save_b,
        tid,
        scid,
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    assert!(rep_pull.uploaded.is_empty());
    assert!(rep_pull.deleted_remote.is_empty());
    assert!(rep_pull.deleted_local.is_empty());
    assert_eq!(fs::read(save_b.join("both.dat")).unwrap(), b"local-v2");
    assert_eq!(fs::read(save_b.join("del_rem.dat")).unwrap(), b"local-v2");
    assert_eq!(
        backend.download_blob(tid, scid, "both.dat").unwrap(),
        b"remote-v2"
    );
    assert_eq!(
        backend.download_blob(tid, scid, "del_loc.dat").unwrap(),
        b"remote-v2"
    );

    // PushOnly + KeepRemote must NEVER overwrite/delete local or delete remote.
    let rep_push = sync_saves(
        &save_b,
        tid,
        scid,
        &backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert!(rep_push.downloaded.is_empty());
    assert!(rep_push.deleted_local.is_empty());
    assert!(rep_push.deleted_remote.is_empty());
    assert_eq!(fs::read(save_b.join("both.dat")).unwrap(), b"local-v2");
    assert_eq!(fs::read(save_b.join("del_rem.dat")).unwrap(), b"local-v2");
    assert_eq!(
        backend.download_blob(tid, scid, "both.dat").unwrap(),
        b"remote-v2"
    );
    assert_eq!(
        backend.download_blob(tid, scid, "del_loc.dat").unwrap(),
        b"remote-v2"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cloud_hardening_regressions() {
    use krait_cloud::{
        canonical_signing_buffer, parse_titlehub_metadata_json, BlobMeta, HttpRequest,
        SaveManifest, XBL_SIGNATURE_POLICY_VERSION,
    };

    // 1. NSAL rejects userinfo@, malformed ports, and normalizes dot segments.
    let ep = krait_cloud::NsalEndpoint {
        protocol: "https".to_owned(),
        host: "api.xboxlive.com".to_owned(),
        path: Some("/upsell".to_owned()),
        relying_party: Some("http://xboxlive.com".to_owned()),
        ..Default::default()
    };
    let table = krait_cloud::NsalTable::from_endpoints(vec![ep], vec![]);
    let spoofed = format!("https://api.xboxlive.com:{}{}evil.example/steal", "x", '@');
    assert!(table.resolve_relying_party(&spoofed).is_none());
    assert!(table
        .resolve_relying_party("https://api.xboxlive.com:notaport/upsell")
        .is_none());
    assert!(table
        .resolve_relying_party("https://api.xboxlive.com/upsell/../other")
        .is_none());
    assert_eq!(
        table.resolve_relying_party("https://api.xboxlive.com/upsell/check"),
        Some("http://xboxlive.com")
    );

    // 2. Truncated Content-Length response returns Err instead of silent partial body.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let trunc_srv = std::thread::spawn(move || {
        use std::io::{Read, Write};
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 512];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort");
        }
    });
    let trunc_req = HttpRequest::new("GET", format!("http://{addr}/file"));
    assert!(krait_cloud::send(&trunc_req).is_err());
    let _ = trunc_srv.join();

    // 3. CRLF header injection is rejected.
    let crlf_req =
        HttpRequest::new("GET", format!("http://{addr}/x")).header("X-Test", "ok\r\nInjected: bad");
    assert!(krait_cloud::send(&crlf_req).is_err());

    // 4. KeepBoth + PullOnly preserves local conflict copy across subsequent syncs.
    let root = temp_dir("keepboth_pull");
    let save_dir = root.join("save");
    let remote_dir = root.join("remote");
    fs::create_dir_all(&save_dir).unwrap();
    fs::create_dir_all(&remote_dir).unwrap();
    let backend = LocalDirBackend::new(remote_dir);
    let tid = "12345678";
    let scid = "00000000-0000-0000-0000-000012345678";
    fs::write(save_dir.join("slot.dat"), b"base").unwrap();
    sync_saves(
        &save_dir,
        tid,
        scid,
        &backend,
        SyncDirection::Bidirectional,
        ConflictPolicy::Newest,
    )
    .unwrap();
    fs::write(save_dir.join("slot.dat"), b"local-edit").unwrap();
    let up = backend
        .upload_blob(tid, scid, "slot.dat", b"remote-edit")
        .unwrap();
    let mut rm = backend.fetch_manifest(tid, scid).unwrap().unwrap();
    rm.blobs.insert("slot.dat".to_owned(), up);
    backend.commit_manifest(tid, scid, &rm).unwrap();

    let r1 = sync_saves(
        &save_dir,
        tid,
        scid,
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepBoth,
    )
    .unwrap();
    assert_eq!(r1.conflicts.len(), 1);
    let r2 = sync_saves(
        &save_dir,
        tid,
        scid,
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepBoth,
    )
    .unwrap();
    assert!(r2.deleted_local.is_empty());
    let conflict_files: Vec<_> = fs::read_dir(&save_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".conflict-"))
        .collect();
    assert_eq!(conflict_files.len(), 1);

    // 5. sync_achievements_with_backend keeps pending_cloud_sync=true on upload error.
    struct FailingUploadBackend;
    impl CloudSaveBackend for FailingUploadBackend {
        fn remote_id(&self) -> String {
            "fail".to_owned()
        }
        fn fetch_manifest(&self, _: &str, _: &str) -> Result<Option<SaveManifest>, String> {
            Ok(None)
        }
        fn download_blob(&self, _: &str, _: &str, _: &str) -> Result<Vec<u8>, String> {
            Err("unused".to_owned())
        }
        fn upload_blob(&self, _: &str, _: &str, _: &str, _: &[u8]) -> Result<BlobMeta, String> {
            Err("simulated upload failure".to_owned())
        }
        fn delete_blob(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn commit_manifest(&self, _: &str, _: &str, _: &SaveManifest) -> Result<(), String> {
            Ok(())
        }
    }
    let ach_dir = root.join("ach");
    let mut store = AchievementStore::load_or_create(&ach_dir, tid, scid, "SampleTitle").unwrap();
    store.upsert_metadata(AchievementRecord {
        id: "a1".to_owned(),
        title_id: tid.to_owned(),
        scid: scid.to_owned(),
        name: "One".to_owned(),
        description: "First".to_owned(),
        gamerscore: 10,
        ..Default::default()
    });
    store
        .data
        .achievements
        .get_mut("a1")
        .unwrap()
        .pending_cloud_sync = true;
    store.save().unwrap();
    assert!(sync_achievements_with_backend(&mut store, &FailingUploadBackend, tid, scid).is_err());
    let reloaded = AchievementStore::load_or_create(&ach_dir, tid, scid, "SampleTitle").unwrap();
    assert!(reloaded.data.achievements["a1"].pending_cloud_sync);

    // 6. LocalDirBackend rejects traversal title_id.
    assert!(backend.fetch_manifest("../escape", scid).is_err());

    // 7. Policy v1 body signing cap at 8192 bytes.
    let big_a = vec![b'A'; 9000];
    let mut big_b = big_a.clone();
    big_b[8500] = b'B';
    let buf_a =
        canonical_signing_buffer(XBL_SIGNATURE_POLICY_VERSION, 1, "POST", "/p", "a", &big_a);
    let buf_b =
        canonical_signing_buffer(XBL_SIGNATURE_POLICY_VERSION, 1, "POST", "/p", "a", &big_b);
    assert_eq!(buf_a, buf_b);

    // 8. parse_titlehub_metadata_json skips entries missing titleId.
    let json = r#"{"titles":[{"name":"NoId"},{"titleId":null},{"titleId":"305419896","serviceConfigId":"00000000-0000-0000-0000-000012345678","pfn":"Sample_abc"}]}"#;
    let meta = parse_titlehub_metadata_json(0x1234_5678, json).unwrap();
    assert_eq!(meta.pfn, "Sample_abc");

    // 9. Concurrent atomic_write succeeds cleanly.
    let aw_path = root.join("atomic.txt");
    std::thread::scope(|s| {
        for i in 0..8u8 {
            let p = aw_path.clone();
            s.spawn(move || {
                krait_cloud::atomic_write(&p, &[i; 64]).unwrap();
            });
        }
    });
    assert_eq!(fs::read(&aw_path).unwrap().len(), 64);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cloud_http_symlink_etag_and_root_save_regressions() {
    use krait_cloud::sync::{scan_local_saves, BlobMeta, SaveManifest, SyncState};
    let root = temp_dir("hardening");
    let local_dir = root.join("local");
    let remote_dir = root.join("remote");
    fs::create_dir_all(&local_dir).unwrap();
    fs::create_dir_all(&remote_dir).unwrap();

    // 1. Symlink skipped in scan_local_saves.
    let secret = root.join("secret.txt");
    fs::write(&secret, b"secret").unwrap();
    fs::write(local_dir.join("real.sav"), b"ok").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&secret, local_dir.join("link.sav")).unwrap();
    let scanned = scan_local_saves(&local_dir).unwrap();
    assert!(scanned.contains_key("real.sav"));
    assert!(!scanned.contains_key("link.sav"));

    // 2. First-sync PullOnly + KeepLocal does not poison baseline.
    let backend = LocalDirBackend::new(remote_dir.clone());
    let tid = "12345678";
    let scid = "00000000-0000-0000-0000-000012345678";
    let up = backend
        .upload_blob(tid, scid, "conflict.sav", b"remote-v1")
        .unwrap();
    let mut m = SaveManifest::empty(tid, scid);
    m.blobs.insert("conflict.sav".to_owned(), up);
    backend.commit_manifest(tid, scid, &m).unwrap();
    fs::write(local_dir.join("conflict.sav"), b"local-v1").unwrap();
    let rep = sync_saves(
        &local_dir,
        tid,
        scid,
        &backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    assert_eq!(rep.conflicts.len(), 1);
    let st = SyncState::load(&local_dir).unwrap();
    assert!(
        !st.baseline.contains_key("conflict.sav"),
        "unresolved first-sync conflict must not fabricate baseline"
    );

    // 3. First-sync PushOnly + KeepRemote also leaves baseline empty.
    let _ = fs::remove_file(local_dir.join(".krait_sync_state.json"));
    let rep2 = sync_saves(
        &local_dir,
        tid,
        scid,
        &backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert_eq!(rep2.conflicts.len(), 1);
    let st2 = SyncState::load(&local_dir).unwrap();
    assert!(!st2.baseline.contains_key("conflict.sav"));

    // 4. http::send enforces max_response_bytes incrementally.
    let (base_url, server) = spawn_mock_server(|_req| (200, vec![], vec![b'X'; 4096]));
    let req = krait_cloud::http::HttpRequest::new("GET", format!("{base_url}/big"))
        .max_response_bytes(128);
    assert!(krait_cloud::http::send(&req).is_err());
    stop_server(&base_url, server);

    // 5. sync_achievements_with_backend aborts on transient HTTP 500 instead of overwriting.
    struct Failing500Backend;
    impl CloudSaveBackend for Failing500Backend {
        fn remote_id(&self) -> String {
            "fail500".to_owned()
        }
        fn fetch_manifest(&self, _: &str, _: &str) -> Result<Option<SaveManifest>, String> {
            Ok(None)
        }
        fn download_blob(&self, _: &str, _: &str, _: &str) -> Result<Vec<u8>, String> {
            Err("HTTP 500 internal error".to_owned())
        }
        fn upload_blob(&self, _: &str, _: &str, _: &str, _: &[u8]) -> Result<BlobMeta, String> {
            panic!("must not overwrite remote after HTTP 500");
        }
        fn delete_blob(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn commit_manifest(&self, _: &str, _: &str, _: &SaveManifest) -> Result<(), String> {
            Ok(())
        }
    }
    let mut store =
        AchievementStore::load_or_create(&root.join("ach500"), tid, scid, "SampleTitle").unwrap();
    assert!(sync_achievements_with_backend(&mut store, &Failing500Backend, tid, scid).is_err());

    // 6. XboxConnectedStorageBackend root-level save symmetry and partial-baseline ETag guard.
    #[derive(Default)]
    struct MockAtomState {
        world_etag: String,
        world_atoms: std::collections::BTreeMap<String, String>,
        root_atoms: std::collections::BTreeMap<String, String>,
        blobs: std::collections::HashMap<String, Vec<u8>>,
        world_puts: usize,
        world_gets: usize,
    }
    let ms = Arc::new(Mutex::new(MockAtomState {
        world_etag: "\"e1\"".to_owned(),
        world_atoms: [
            (
                "a.bin".to_owned(),
                "11111111-1111-4111-8111-111111111111,binary".to_owned(),
            ),
            (
                "b.bin".to_owned(),
                "22222222-2222-4222-8222-222222222222,binary".to_owned(),
            ),
        ]
        .into_iter()
        .collect(),
        root_atoms: [(
            "root.sav".to_owned(),
            "33333333-3333-4333-8333-333333333333,binary".to_owned(),
        )]
        .into_iter()
        .collect(),
        blobs: [
            (
                "11111111-1111-4111-8111-111111111111,binary".to_owned(),
                b"atom-a".to_vec(),
            ),
            (
                "22222222-2222-4222-8222-222222222222,binary".to_owned(),
                b"atom-b".to_vec(),
            ),
            (
                "33333333-3333-4333-8333-333333333333,binary".to_owned(),
                b"root-data".to_vec(),
            ),
        ]
        .into_iter()
        .collect(),
        world_puts: 0,
        world_gets: 0,
    }));
    let ms_c = Arc::clone(&ms);
    let (xbl_url, xbl_srv) = spawn_mock_server(move |req| {
        let mut st = ms_c.lock().unwrap();
        if req.method == "GET" && req.path.contains("/scids/scid-h?") {
            let body = serde_json::json!({
                "blobs": [
                    { "fileName": "World1,savedgame", "displayName": "World1", "etag": st.world_etag, "size": 6 },
                    { "fileName": "__root__,savedgame", "displayName": "__root__", "etag": "\"r1\"", "size": 9 }
                ]
            });
            return (200, vec![], serde_json::to_vec(&body).unwrap());
        }
        if req.method == "GET" && req.path.contains("/World1%2Csavedgame") {
            st.world_gets += 1;
            let body = serde_json::json!({ "atoms": st.world_atoms });
            return (200, vec![], serde_json::to_vec(&body).unwrap());
        }
        if req.method == "GET" && req.path.contains("/__root__%2Csavedgame") {
            let body = serde_json::json!({ "atoms": st.root_atoms });
            return (200, vec![], serde_json::to_vec(&body).unwrap());
        }
        if req.method == "GET" && req.path.ends_with(",binary") {
            let spec = req.path.rsplit('/').next().unwrap_or("");
            if let Some(data) = st.blobs.get(spec) {
                return (200, vec![], data.clone());
            }
            return (404, vec![], vec![]);
        }
        if req.method == "PUT" && req.path.ends_with(",binary") {
            let spec = req.path.rsplit('/').next().unwrap_or("").to_owned();
            st.blobs.insert(spec, req.body.clone());
            return (200, vec![], vec![]);
        }
        if req.method == "PUT" && req.path.contains("/World1%2Csavedgame") {
            st.world_puts += 1;
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&req.body) {
                if let Some(atoms) = v.get("atoms").and_then(|x| x.as_object()) {
                    st.world_atoms = atoms
                        .iter()
                        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                        .collect();
                }
            }
            st.world_etag = "\"e2\"".to_owned();
            return (200, vec![("ETag".to_owned(), "\"e2\"".to_owned())], vec![]);
        }
        (200, vec![], vec![])
    });

    let auth = XboxAuthContext {
        xuid: "10001".to_owned(),
        gamertag: "Player".to_owned(),
        authorization: "XBL3.0 x=u;t".to_owned(),
        scid: "scid-h".to_owned(),
        title_id: tid.to_owned(),
        not_after_epoch: None,
        pfn: Some("Pub.Title_abc".to_owned()),
    };
    let xbl_save = root.join("xbl_save");
    fs::create_dir_all(xbl_save.join("World1")).unwrap();
    fs::write(xbl_save.join("World1/a.bin"), b"local-a").unwrap();
    let xbl_backend =
        XboxConnectedStorageBackend::new(auth, Some(xbl_url.clone())).with_retail_write(true);
    // PushOnly with only a.bin locally produces a partial baseline for World1.
    let _ = sync_saves(
        &xbl_save,
        tid,
        "scid-h",
        &xbl_backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap();
    // Next PullOnly must NOT skip World1 and MUST download b.bin and root.sav directly at root.
    let gets_before = ms.lock().unwrap().world_gets;
    let pull_rep = sync_saves(
        &xbl_save,
        tid,
        "scid-h",
        &xbl_backend,
        SyncDirection::PullOnly,
        ConflictPolicy::KeepRemote,
    )
    .unwrap();
    assert!(ms.lock().unwrap().world_gets > gets_before);
    assert!(pull_rep.downloaded.iter().any(|p| p == "World1/b.bin"));
    assert!(pull_rep.downloaded.iter().any(|p| p == "root.sav"));
    assert!(xbl_save.join("root.sav").is_file());
    assert!(!xbl_save.join("default/root.sav").exists());

    stop_server(&xbl_url, xbl_srv);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn http_keep_alive_reuses_single_tcp_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut buf = [0u8; 2048];
        for i in 0..2 {
            let n = sock.read(&mut buf).unwrap();
            assert!(n > 0);
            let body = if i == 0 { "first" } else { "second" };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(resp.as_bytes()).unwrap();
            sock.flush().unwrap();
        }
    });

    let base = format!("http://{addr}");
    let r1 =
        krait_cloud::send(&krait_cloud::HttpRequest::new("GET", format!("{base}/one"))).unwrap();
    let r2 =
        krait_cloud::send(&krait_cloud::HttpRequest::new("GET", format!("{base}/two"))).unwrap();
    assert_eq!(r1.body, b"first");
    assert_eq!(r2.body, b"second");
    srv.join().unwrap();
}

#[test]
fn xbox_connected_storage_partial_commit_persists_committed_etag() {
    use krait_cloud::sync::SyncState;

    let root = temp_dir("partial_commit");
    let save_dir = root.join("saves");
    fs::create_dir_all(save_dir.join("C1")).unwrap();
    fs::create_dir_all(save_dir.join("C2")).unwrap();
    fs::write(save_dir.join("C1/a.bin"), b"c1-data").unwrap();
    fs::write(save_dir.join("C2/b.bin"), b"c2-data").unwrap();

    let (url, srv) = spawn_mock_server(move |req| {
        if req.method == "GET" && req.path.contains("/scids/scid-p?maxItems=100") {
            return (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                br#"{"blobs":[],"pagingInfo":{"continuationToken":null}}"#.to_vec(),
            );
        }
        if req.method == "PUT" && req.path.contains(",binary") {
            return (201, vec![], Vec::new());
        }
        if req.method == "PUT" && req.path.contains("C1%2Csavedgame") {
            return (
                200,
                vec![("ETag".into(), "\"etag-c1-new\"".into())],
                Vec::new(),
            );
        }
        if req.method == "PUT" && req.path.contains("C2%2Csavedgame") {
            return (412, vec![], b"conflict".to_vec());
        }
        (404, vec![], Vec::new())
    });

    let auth = XboxAuthContext {
        xuid: "10001".to_owned(),
        gamertag: "Player".to_owned(),
        authorization: "XBL3.0 x=u;t".to_owned(),
        scid: "scid-p".to_owned(),
        title_id: "00001234".to_owned(),
        not_after_epoch: None,
        pfn: Some("Pub.Title_abc".to_owned()),
    };
    let backend = XboxConnectedStorageBackend::new(auth, Some(url.clone())).with_retail_write(true);
    let err = sync_saves(
        &save_dir,
        "00001234",
        "scid-p",
        &backend,
        SyncDirection::PushOnly,
        ConflictPolicy::KeepLocal,
    )
    .unwrap_err();
    assert!(err.contains("412"));

    let state = SyncState::load(&save_dir).expect("partial baseline should be persisted");
    let c1_etag = state
        .baseline
        .get("C1/a.bin")
        .and_then(|m| m.etag.as_deref())
        .unwrap_or("");
    assert!(c1_etag.starts_with("\"etag-c1-new\"#"));
    assert!(!state.baseline.contains_key("C2/b.bin"));

    stop_server(&url, srv);
    let _ = fs::remove_dir_all(&root);
}
