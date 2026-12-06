use std::path::Path;

use tas_shared::TAS_MAX_TICKS;

pub const BLOB_BYTES_PER_TICK: usize = 1 + 3 * 4;
pub const MAX_TASREC_METADATA_BYTES: usize = 1024 * 1024;

pub const MAX_TASREC_BYTES: u64 =
    (4 + MAX_TASREC_METADATA_BYTES + TAS_MAX_TICKS * BLOB_BYTES_PER_TICK) as u64;

pub struct Decoded {
    pub input_log: Vec<u8>,
    pub rec_coords: Vec<[f32; 3]>,
}

pub fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let reported = std::fs::metadata(path).map_err(|e| format!("{}", e))?.len();
    if reported > MAX_TASREC_BYTES {
        return Err(format!(
            "Recording file too large: {} bytes (maximum {})",
            reported, MAX_TASREC_BYTES
        ));
    }
    let mut data = Vec::with_capacity(reported as usize);
    use std::io::Read;
    std::fs::File::open(path)
        .map_err(|e| format!("{}", e))?
        .take(MAX_TASREC_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|e| format!("{}", e))?;
    if data.len() as u64 > MAX_TASREC_BYTES {
        return Err(format!(
            "Recording file too large: more than {} bytes",
            MAX_TASREC_BYTES
        ));
    }
    Ok(data)
}

pub fn header_meta_len(bytes: &[u8]) -> Result<usize, String> {
    if bytes.len() < 4 {
        return Err("File too small".into());
    }
    let meta_len = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    if meta_len > MAX_TASREC_METADATA_BYTES {
        return Err(format!("Recording metadata too large: {} bytes", meta_len));
    }
    if bytes.len() < 4 + meta_len {
        return Err("Truncated metadata".into());
    }
    Ok(meta_len)
}

pub fn decode_body(
    bytes: &[u8],
    meta_len: usize,
    count: usize,
    require_coords: bool,
) -> Result<Decoded, String> {
    if count > TAS_MAX_TICKS {
        return Err(format!("Recording too long: {} ticks", count));
    }
    if meta_len > MAX_TASREC_METADATA_BYTES {
        return Err("Recording metadata too large".into());
    }
    let input_start = 4 + meta_len;
    let input_end = input_start
        .checked_add(count)
        .ok_or_else(|| "Recording input length overflow".to_string())?;
    if bytes.len() < input_end {
        return Err("Truncated input log".into());
    }
    let input_log = bytes[input_start..input_end].to_vec();

    let coords_start = input_end;
    let coords_size = count * 3 * 4;
    let coords_end = coords_start
        .checked_add(coords_size)
        .ok_or_else(|| "Recording coordinate length overflow".to_string())?;
    let mut rec_coords = vec![[0.0f32; 3]; count];
    let has_coords = if bytes.len() == coords_end {
        count > 0
    } else if bytes.len() == input_end {
        false
    } else if bytes.len() > coords_end {
        return Err("Unexpected trailing bytes in recording".into());
    } else {
        return Err("Truncated rec_coords".into());
    };
    if has_coords {
        let (raw, _) = bytes[coords_start..coords_end].as_chunks::<4>();
        for (val, b) in rec_coords.iter_mut().flatten().zip(raw) {
            *val = f32::from_le_bytes(*b);
            if !val.is_finite() {
                return Err("Non-finite recording coordinate".into());
            }
        }
    } else if require_coords && count > 0 {
        return Err("Truncated rec_coords".into());
    }
    Ok(Decoded {
        input_log,
        rec_coords,
    })
}

pub fn encode(
    meta_json: &[u8],
    input_log: &[u8],
    rec_coords: &[[f32; 3]],
) -> Result<Vec<u8>, String> {
    if input_log.len() != rec_coords.len() {
        return Err(format!(
            "input/coord length mismatch: {} inputs vs {} coords",
            input_log.len(),
            rec_coords.len()
        ));
    }
    if meta_json.len() > MAX_TASREC_METADATA_BYTES || input_log.len() > TAS_MAX_TICKS {
        return Err("Recording exceeds format limits".into());
    }
    if rec_coords.iter().flatten().any(|v| !v.is_finite()) {
        return Err("Non-finite recording coordinate".into());
    }
    let mut data =
        Vec::with_capacity(4 + meta_json.len() + input_log.len() + rec_coords.len() * 12);
    data.extend_from_slice(&(meta_json.len() as u32).to_le_bytes());
    data.extend_from_slice(meta_json);
    data.extend_from_slice(input_log);
    for coord in rec_coords {
        for value in coord {
            data.extend_from_slice(&value.to_le_bytes());
        }
    }
    Ok(data)
}
fn unique_temp_path(path: &Path, counter: u64) -> std::path::PathBuf {
    path.with_file_name(format!(".tas.{}.{}.tmp", std::process::id(), counter))
}

fn is_transient_rename_error(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(5) | Some(32))
}

pub fn save_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    let (tmp, mut file) = {
        let mut created = None;
        let mut last_err = None;
        for _ in 0..16 {
            let candidate = unique_temp_path(path, TMP_COUNTER.fetch_add(1, Ordering::Relaxed));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(f) => {
                    created = Some((candidate, f));
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    last_err = Some(format!("failed to create {}: {}", candidate.display(), e));
                    continue;
                }
                Err(e) => {
                    return Err(format!("failed to create {}: {}", candidate.display(), e));
                }
            }
        }
        match created {
            Some(pair) => pair,
            None => {
                return Err(last_err.unwrap_or_else(|| {
                    format!("failed to create temp file for {}", path.display())
                }));
            }
        }
    };

    let written = file
        .write_all(data)
        .map_err(|e| format!("failed to write {}: {}", tmp.display(), e))
        .and_then(|()| {
            file.sync_all()
                .map_err(|e| format!("failed to flush {}: {}", tmp.display(), e))
        });
    drop(file);
    let result = written.and_then(|()| {
        let mut delay_ms = 10u64;
        for attempt in 0..6 {
            match std::fs::rename(&tmp, path) {
                Ok(()) => return Ok(()),
                Err(e) if attempt < 5 && is_transient_rename_error(&e) => {
                    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                    delay_ms *= 2;
                }
                Err(e) => return Err(format!("failed to publish {}: {}", path.display(), e)),
            }
        }
        unreachable!()
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn concurrent_saves_publish_one_complete_file() {
        let dir = temp_dir("codec_concurrent");
        let path = dir.join("run.tasrec");
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            for byte in [1, 2] {
                let path = &path;
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    save_atomic(path, &vec![byte; 100_000]).unwrap();
                });
            }
        });
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(bytes.len(), 100_000);
        assert!(bytes.iter().all(|b| *b == bytes[0]));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn non_finite_coordinates_are_rejected_on_both_load_paths() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for axis in 0..3 {
                let mut coord = [0.0; 3];
                coord[axis] = bad;
                assert!(encode(b"{}", &[0], &[coord]).is_err());
                let mut bytes = encode(b"{}", &[0], &[[0.0; 3]]).unwrap();
                let offset = 4 + 2 + 1 + axis * 4;
                bytes[offset..offset + 4].copy_from_slice(&bad.to_le_bytes());
                for required in [false, true] {
                    assert!(decode_body(&bytes, 2, 1, required).is_err());
                }
            }
        }
    }

    #[test]
    fn rejects_every_partial_coordinate_block() {
        let bytes = file_for(2, true);
        let header = header_meta_len(&bytes).unwrap();
        let input_end = 4 + header + 2;
        assert!(decode_body(&bytes[..input_end], header, 2, false).is_ok());
        for end in input_end + 1..bytes.len() {
            assert!(
                decode_body(&bytes[..end], header, 2, false).is_err(),
                "length {end}"
            );
        }
    }

    fn file_for(count: usize, with_coords: bool) -> Vec<u8> {
        let meta = b"{\"recorded_count\":0}";
        let mut v = (meta.len() as u32).to_le_bytes().to_vec();
        v.extend_from_slice(meta);
        v.extend((0..count).map(|i| i as u8));
        if with_coords {
            for i in 0..count {
                for c in [i as f32, 0.0, 1.0] {
                    v.extend_from_slice(&c.to_le_bytes());
                }
            }
        }
        v
    }

    #[test]
    fn rejects_short_and_oversized_headers() {
        assert!(header_meta_len(&[0, 1, 2]).is_err());
        let mut huge = (MAX_TASREC_METADATA_BYTES as u32 + 1)
            .to_le_bytes()
            .to_vec();
        huge.extend_from_slice(b"{}");
        assert!(header_meta_len(&huge).is_err());
        let mut truncated = (8u32).to_le_bytes().to_vec();
        truncated.extend_from_slice(b"{\"a\"");
        assert!(header_meta_len(&truncated).is_err());
        assert!(header_meta_len(&file_for(1, true)).is_ok());
    }

    #[test]
    fn body_round_trips_and_requires_coords_explicitly() {
        let full = file_for(4, true);
        let len = header_meta_len(&full).unwrap();
        let body = decode_body(&full, len, 4, true).unwrap();
        assert_eq!(body.input_log, vec![0, 1, 2, 3]);
        assert_eq!(body.rec_coords[3], [3.0, 0.0, 1.0]);

        let legacy = file_for(4, false);
        let len = header_meta_len(&legacy).unwrap();
        assert!(decode_body(&legacy, len, 4, true).is_err());
        let body = decode_body(&legacy, len, 4, false).unwrap();
        assert_eq!(body.rec_coords, vec![[0.0; 3]; 4]);
        assert_eq!(body.input_log, vec![0, 1, 2, 3]);
    }

    #[test]
    fn pre_existing_temp_is_neither_used_nor_removed() {
        let dir = temp_dir("tas_codec_tmp");
        let path = dir.join("run.tasrec");
        std::fs::write(path.with_extension("tasrec.tmp"), b"stale").unwrap();
        let bytes = encode(b"{\"recorded_count\":1}", &[3], &[[0.0; 3]]).unwrap();
        save_atomic(&path, &bytes).unwrap();
        assert_eq!(
            std::fs::read(path.with_extension("tasrec.tmp")).unwrap(),
            b"stale"
        );
        assert_eq!(read_bounded(&path).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn consecutive_saves_do_not_share_temps() {
        let dir = temp_dir("tas_codec_twice");
        let path = dir.join("run.tasrec");
        for byte in [1u8, 2u8] {
            let bytes = encode(b"{}", &[byte], &[[0.0; 3]]).unwrap();
            save_atomic(&path, &bytes).unwrap();
            assert_eq!(read_bounded(&path).unwrap(), bytes);
        }
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n != "run.tasrec")
            .collect();
        assert!(leftovers.is_empty(), "leaked temps: {:?}", leftovers);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn encode_rejects_mismatched_lengths() {
        assert!(encode(b"{}", &[0, 1], &[[0.0; 3]]).is_err());
        let bytes = encode(b"{}", &[0, 1], &[[0.0; 3], [1.0; 3]]).unwrap();
        let len = header_meta_len(&bytes).unwrap();
        let body = decode_body(&bytes, len, 2, true).unwrap();
        assert_eq!(body.input_log, vec![0, 1]);
    }

    #[test]
    fn count_bounds_are_checked() {
        use tas_shared::TAS_MAX_TICKS;
        let bytes = file_for(2, true);
        let len = header_meta_len(&bytes).unwrap();
        assert!(decode_body(&bytes, len, TAS_MAX_TICKS + 1, true).is_err());
        assert!(decode_body(&bytes, len, 999_999_999, true).is_err());
    }

    #[test]
    fn trailing_bytes_are_rejected_including_shrunk_legacy_count() {
        let mut full = file_for(2, true);
        let len = header_meta_len(&full).unwrap();
        full.push(0);
        assert!(decode_body(&full, len, 2, true).is_err());
        assert!(decode_body(&full, len, 2, false).is_err());

        let legacy = file_for(30, false);
        let len = header_meta_len(&legacy).unwrap();
        assert!(decode_body(&legacy, len, 2, false).is_err());

        let zero_with_junk = file_for(1, false);
        let len = header_meta_len(&zero_with_junk).unwrap();
        assert!(decode_body(&zero_with_junk, len, 0, true).is_err());
    }

    #[test]
    fn temp_names_are_short_and_distinct_per_counter() {
        let long_name = format!("{}.tasrec", "a".repeat(240));
        let a = unique_temp_path(Path::new(&long_name), 1);
        let b = unique_temp_path(Path::new(&long_name), 2);
        assert_ne!(a, b);
        assert!(a.file_name().unwrap().len() < 40);
    }
}
