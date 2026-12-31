use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::zfs::build_test_zfs;
use crate::{
    LayeredVfs, LocalDirProvider, MemoryOverlayProvider, VfsEntryInfo, VfsError, VfsIndex,
    VfsProvider, WhereConfig, ZFS3_MAGIC, ZfsArchive, decompress_lzb, encode_lzb_stored,
    sha256_hex,
};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("i82-vfs-test-{prefix}-{pid}-{id}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn game_data_root() -> Option<PathBuf> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.join("../../.game-data/i82");
    if root.is_dir() { Some(root) } else { None }
}

fn make_lzb_compressed_terrain(pattern: &[u8]) -> Vec<u8> {
    let mut payload = Vec::new();
    let len = pattern.len();
    assert!((1..=64).contains(&len));
    payload.push((len - 1) as u8);
    payload.extend_from_slice(pattern);
    let copy_len = len * 2;
    assert!((3..=18).contains(&copy_len));
    payload.push(((copy_len + 13) as u8) << 3);
    payload.push((len - 1) as u8);

    let mut stream = Vec::new();
    let block_size = (payload.len() + 3) as i16;
    stream.push(0x01);
    stream.extend_from_slice(&block_size.to_le_bytes());
    stream.extend_from_slice(&payload);
    stream.push(0x80);
    stream
}

#[test]
fn local_dir_provider_priority_overlay_and_mr_tilde() {
    let temp = TempDir::new("local-dir");
    let root = temp.path();

    fs::write(
        root.join("where"),
        "mrm = .\\data;.\\addon\r\nmr~ = .\\data;.\\addon\r\ntga = .\\data;.\\paint;.\\addon\r\n",
    )
    .unwrap();

    let mrm_zfs = build_test_zfs(
        ZFS3_MAGIC,
        2,
        &[
            ("a01.mrm", b"base-zfs-a01"),
            ("a02.mrm", b"base-zfs-a02"),
            ("onlyzfs.tga", b"zfs-tga"),
        ],
    );
    fs::write(root.join("mrm.zfs"), &mrm_zfs).unwrap();

    fs::create_dir_all(root.join("Data")).unwrap();
    fs::create_dir_all(root.join("paint")).unwrap();
    fs::create_dir_all(root.join("addon")).unwrap();
    fs::create_dir_all(root.join("MUSIC")).unwrap();

    fs::write(root.join("Data/a02.mrm"), b"loose-data-a02").unwrap();
    fs::write(root.join("paint/car01.tga"), b"paint-tga").unwrap();
    fs::write(root.join("MUSIC/Track02.ogg"), b"OggS-fake").unwrap();

    let compressed_a01 = encode_lzb_stored(b"addon-compressed-a01");
    fs::write(root.join("addon/a01.mr~"), &compressed_a01).unwrap();
    let compressed_custom = make_lzb_compressed_terrain(b"MAP!");
    fs::write(root.join("addon/custom.mr~"), &compressed_custom).unwrap();
    fs::write(root.join("addon/car01.tga"), b"addon-car01-override").unwrap();

    let vfs = LocalDirProvider::open(root).unwrap();

    assert_eq!(vfs.read_bytes("A01.MRM").unwrap(), b"addon-compressed-a01");
    assert_eq!(vfs.read_bytes("a01.mr~").unwrap(), compressed_a01);
    assert_eq!(vfs.read_bytes("a02.mrm").unwrap(), b"loose-data-a02");
    assert_eq!(vfs.read_bytes("custom.mrm").unwrap(), b"MAP!MAP!MAP!");
    assert!(vfs.exists("CUSTOM.MRM"));
    assert_eq!(
        vfs.read_bytes("car01.tga").unwrap(),
        b"addon-car01-override"
    );
    assert_eq!(vfs.read_bytes("paint/car01.tga").unwrap(), b"paint-tga");
    assert_eq!(vfs.read_bytes("onlyzfs.tga").unwrap(), b"zfs-tga");
    assert_eq!(vfs.read_bytes("track02.ogg").unwrap(), b"OggS-fake");

    let zfs_entry = vfs.archives()[0].get("a01.mrm").unwrap();
    assert_eq!(
        vfs.read_zfs_member_bytes(0, zfs_entry).unwrap(),
        b"base-zfs-a01"
    );

    let index = vfs.build_index(true).unwrap();
    let car_info = index.find("car01.tga").unwrap();
    assert_eq!(
        car_info.sha256.as_deref(),
        Some(sha256_hex(b"addon-car01-override").as_str())
    );
    let json = serde_json::to_string(&index).unwrap();
    let parsed: VfsIndex = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, index);
}

#[test]
fn local_dir_rejects_missing_or_file_root() {
    let temp = TempDir::new("bad-root");
    let file_path = temp.path().join("setup.exe");
    fs::write(&file_path, b"MZ").unwrap();

    assert!(matches!(
        LocalDirProvider::open(&file_path),
        Err(VfsError::InvalidRoot(_))
    ));
    assert!(matches!(
        LocalDirProvider::open(temp.path().join("does-not-exist")),
        Err(VfsError::InvalidRoot(_))
    ));
}

#[test]
fn memory_overlay_and_layered_vfs_shadowing() {
    let base = Arc::new(MemoryOverlayProvider::new());
    base.insert("a01.mrm", b"base-terrain".to_vec());
    base.insert("shared.vdf", b"base-vdf".to_vec());
    base.insert("only_base.cfg", b"cfg".to_vec());

    let server = Arc::new(MemoryOverlayProvider::new());
    server.insert("shared.vdf", b"server-vdf".to_vec());
    server.insert("server_only.tga", b"tga".to_vec());

    let user = Arc::new(MemoryOverlayProvider::new());
    let compressed = make_lzb_compressed_terrain(b"USR");
    user.insert("a01.mr~", compressed.clone());

    let manifest = user.manifest_sha256();
    assert_eq!(
        manifest.get("a01.mr~").map(String::as_str),
        Some(sha256_hex(&compressed).as_str())
    );

    let layered = LayeredVfs::new(vec![user.clone(), server.clone(), base.clone()]);

    assert_eq!(layered.read_bytes("A01.MRM").unwrap(), b"USRUSRUSR");
    assert_eq!(layered.read_bytes("a01.mr~").unwrap(), compressed);
    assert_eq!(layered.read_bytes("shared.vdf").unwrap(), b"server-vdf");
    assert_eq!(layered.read_bytes("only_base.cfg").unwrap(), b"cfg");
    assert!(layered.exists("a01.mrm"));
    assert!(layered.exists("server_only.tga"));
    assert!(!layered.exists("missing.bin"));

    let info = layered.entry_info("a01.mrm").unwrap();
    assert_eq!(info.name, "a01.mr~");
    assert_eq!(info.source, "memory");

    let vdfs = layered.list_by_ext(".VDF");
    assert_eq!(vdfs, vec!["shared.vdf"]);

    user.remove("a01.mr~");
    assert_eq!(layered.read_bytes("a01.mrm").unwrap(), b"base-terrain");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn real_fixture_archives_where_and_vfs() {
    let Some(root) = game_data_root() else {
        return;
    };

    let expected_counts = [
        ("i82.zfs", 1547usize),
        ("mrm.zfs", 35),
        ("bmp.zfs", 795),
        ("tga.zfs", 487),
        ("wav.zfs", 141),
        ("Data/Shell/ui565.zfs", 374),
        ("Data/Shell/ui555.zfs", 374),
    ];

    for (rel, expected_len) in expected_counts {
        let archive = ZfsArchive::open(root.join(rel)).unwrap();
        assert_eq!(
            archive.directory().len(),
            expected_len,
            "unexpected member count for {rel}"
        );
    }

    let where_cfg = WhereConfig::from_file(root.join("where")).unwrap();
    assert_eq!(
        where_cfg.dirs_for_ext("msa"),
        Some(&["data".to_string(), "addon".to_string()][..])
    );
    assert_eq!(
        where_cfg.dirs_for_ext("mr~"),
        Some(&["data".to_string(), "addon".to_string()][..])
    );

    let vfs = Arc::new(LocalDirProvider::open(&root).unwrap());
    assert_eq!(vfs.archives().len(), 7);
    assert_eq!(vfs.list_by_ext("mrm").len(), 35);

    let bmp = vfs.read_bytes("A49AGENV.BMP").unwrap();
    assert_eq!(&bmp[..2], b"BM");

    let wav = vfs.read_bytes("a49under.wav").unwrap();
    assert_eq!(&wav[..4], b"RIFF");

    let rim_info = vfs.entry_info("bbut0.rim").unwrap();
    assert_eq!(rim_info.source, "Data/Shell/ui565.zfs");
    let rim = vfs.read_bytes("bbut0.rim").unwrap();
    assert_eq!(rim.len() as u64, rim_info.size);

    let chart = vfs.read_bytes("chart.txt").unwrap();
    assert!(!chart.is_empty());

    let ogg = vfs.read_bytes("Track02.ogg").unwrap();
    assert_eq!(&ogg[..4], b"OggS");

    let vo = vfs.read_bytes("an001v00.wav").unwrap();
    assert_eq!(&vo[..4], b"RIFF");

    let a01_orig = vfs.read_bytes("a01.mrm").unwrap();
    assert_eq!(a01_orig.len(), 3_006_395);

    let overlay = Arc::new(MemoryOverlayProvider::new());
    let sample_terrain = b"custom-shadow-terrain-block";
    overlay.insert("a01.mr~", encode_lzb_stored(sample_terrain));
    let layered = LayeredVfs::new(vec![overlay, vfs.clone()]);
    assert_eq!(layered.read_bytes("a01.mrm").unwrap(), sample_terrain);

    let index = vfs.build_index(false).unwrap();
    assert!(index.entries.len() > 3500);
    assert!(index.find("a01.mrm").is_some());
    assert!(index.find("Track02.ogg").is_some());
    let serialized = serde_json::to_string(&index).unwrap();
    assert!(!serialized.is_empty());
}

#[cfg(all(feature = "http", not(target_arch = "wasm32")))]
mod http_tests {
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    use super::*;
    use crate::HttpRangeProvider;

    type RecordedRequests = Arc<Mutex<Vec<(String, Option<String>)>>>;

    fn spawn_test_server(
        routes: HashMap<String, Vec<u8>>,
        expected_requests: usize,
    ) -> (String, RecordedRequests, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let recorded_bg = recorded.clone();

        let handle = thread::spawn(move || {
            for _ in 0..expected_requests {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                let path = request_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .to_string();

                let mut range_header = None;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line == "\n" || line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("range")
                    {
                        range_header = Some(v.trim().to_string());
                    }
                }

                recorded_bg
                    .lock()
                    .unwrap()
                    .push((path.clone(), range_header.clone()));

                if let Some(body) = routes.get(&path) {
                    if let Some(range) = range_header
                        && let Some(spec) = range.strip_prefix("bytes=")
                        && let Some((s, e)) = spec.split_once('-')
                    {
                        let start: usize = s.parse().unwrap();
                        let end_inclusive: usize = e.parse::<usize>().unwrap().min(body.len() - 1);
                        let slice = &body[start..=end_inclusive];
                        let header = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end_inclusive}/{}\r\nConnection: close\r\n\r\n",
                            slice.len(),
                            body.len()
                        );
                        stream.write_all(header.as_bytes()).unwrap();
                        stream.write_all(slice).unwrap();
                    } else {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        stream.write_all(header.as_bytes()).unwrap();
                        stream.write_all(body).unwrap();
                    }
                } else {
                    let header =
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    stream.write_all(header.as_bytes()).unwrap();
                }
            }
        });

        (format!("http://{addr}"), recorded, handle)
    }

    #[test]
    fn http_server_index_mode_and_mr_tilde() {
        let compressed_map = encode_lzb_stored(b"remote-terrain-data");
        let index = VfsIndex::new(vec![
            VfsEntryInfo {
                name: "hello.txt".into(),
                source: "i82.zfs".into(),
                size: 5,
                sha256: Some(sha256_hex(b"world")),
            },
            VfsEntryInfo {
                name: "arena.mr~".into(),
                source: "addon/arena.mr~".into(),
                size: compressed_map.len() as u64,
                sha256: None,
            },
        ]);

        let mut routes = HashMap::new();
        routes.insert(
            "/assets/index.json".into(),
            serde_json::to_vec(&index).unwrap(),
        );
        routes.insert("/assets/file/hello.txt".into(), b"world".to_vec());
        routes.insert("/assets/file/arena.mr~".into(), compressed_map);

        let (base_url, recorded, handle) = spawn_test_server(routes, 3);
        let provider = HttpRangeProvider::connect_server_index(&base_url).unwrap();

        assert!(provider.exists("HELLO.TXT"));
        assert!(provider.exists("arena.mrm"));
        assert_eq!(provider.read_bytes("hello.txt").unwrap(), b"world");
        assert_eq!(
            provider.read_bytes("ARENA.MRM").unwrap(),
            b"remote-terrain-data"
        );

        handle.join().unwrap();
        let log = recorded.lock().unwrap();
        assert_eq!(log.len(), 3);
        assert_eq!(log[0].0, "/assets/index.json");
        assert_eq!(log[1].0, "/assets/file/hello.txt");
        assert_eq!(log[2].0, "/assets/file/arena.mr~");
    }

    #[test]
    fn http_static_dir_zfs_range_requests() {
        let compressed = make_lzb_compressed_terrain(b"ZFS!");
        let zfs_bytes = build_test_zfs(
            ZFS3_MAGIC,
            2,
            &[
                ("one.bin", b"first-payload"),
                ("two.bin", b"second-payload"),
                ("map01.mr~", &compressed),
            ],
        );

        let mut routes = HashMap::new();
        routes.insert("/i82.zfs".into(), zfs_bytes.clone());

        let (base_url, recorded, handle) = spawn_test_server(routes, 6);
        let provider = HttpRangeProvider::connect_static_dir_with_archives(
            &base_url,
            &["i82.zfs", "missing.zfs"],
        )
        .unwrap();

        assert!(provider.exists("one.bin"));
        assert!(provider.exists("map01.mrm"));
        assert_eq!(provider.read_bytes("TWO.BIN").unwrap(), b"second-payload");
        assert_eq!(provider.read_bytes("map01.mrm").unwrap(), b"ZFS!ZFS!ZFS!");

        handle.join().unwrap();
        let log = recorded.lock().unwrap();
        assert_eq!(log.len(), 6);
        for (_, range) in log.iter() {
            assert!(
                range.as_deref().is_some_and(|r| r.starts_with("bytes=")),
                "every static ZFS request must use HTTP Range header"
            );
        }
    }

    #[test]
    fn decompress_lzb_round_trip_sanity() {
        let compressed = make_lzb_compressed_terrain(b"TEST");
        assert_eq!(decompress_lzb(&compressed).unwrap(), b"TESTTESTTEST");
    }

    #[test]
    fn wave189_memory_overlay_mounts_zfs_archive_members() {
        let zfs_bytes = crate::zfs::build_test_zfs(
            ZFS3_MAGIC,
            4,
            &[
                (
                    "custom01.msa",
                    b"World_Data { Mission_Description: \"Custom\" }",
                ),
                ("custom01.mrm", b"MRM_PAYLOAD_1234"),
            ],
        );
        let overlay = MemoryOverlayProvider::new();
        let count = overlay.insert_or_mount_zfs("my_map_pack.zfs", zfs_bytes);
        assert_eq!(
            count, 2,
            "must unpack every member inside .zfs into overlay"
        );
        assert!(overlay.exists("CUSTOM01.MSA"));
        assert_eq!(
            overlay.read_bytes("custom01.mrm").unwrap(),
            b"MRM_PAYLOAD_1234"
        );
    }

    #[test]
    fn evict_other_terrains_keeps_mr_tilde_sibling() {
        let overlay = MemoryOverlayProvider::new();
        overlay.insert("custom01.mr~", encode_lzb_stored(b"TERRAIN_DATA"));
        overlay.insert("other.mrm", b"OLD_MRM".to_vec());
        overlay.insert("stale.mr~", encode_lzb_stored(b"OLD_MRT"));
        let evicted = overlay.evict_other_terrains("custom01.mrm");
        assert_eq!(evicted, 2);
        assert_eq!(overlay.read_bytes("custom01.mrm").unwrap(), b"TERRAIN_DATA");
        assert!(!overlay.exists("other.mrm"));
        assert!(!overlay.exists("stale.mrm"));
    }
}
