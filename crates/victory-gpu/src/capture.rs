//! Presented frames written to PNG files, to see what reaches the screen:
//! with `VICTORY_CAPTURE=<folder>`, every frame whose number is a power of
//! two (the frames the log reports) is saved as `frame-<n>.png`, at half
//! size. Only in builds with diagnostics.

use std::path::PathBuf;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// The folder frames go to, if capturing.
pub(crate) fn folder() -> Option<&'static PathBuf> {
    static FOLDER: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FOLDER
        .get_or_init(|| std::env::var_os("VICTORY_CAPTURE").map(PathBuf::from))
        .as_ref()
}

/// The file `<folder>\go` (what the clip key makes, `play-clip.sh`) lists the
/// next frames without their numbers being known beforehand: when it is
/// found (looked for once a frame, with `VICTORY_CAPTURE` set) it is removed,
/// and the 2nd frame after the one that found it and the
/// `VICTORY_CAPTURE_TRIGGER_FRAMES` (3) after that are listed, whole frames
/// from their first draw, as if named in `VICTORY_CAPTURE_FRAMES`. With
/// `VICTORY_DUMP_TARGETS=1` their targets are saved and their NaN and
/// infinite texels counted ("target values" lines).
fn triggered(n: u64) -> bool {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static POLLED: AtomicU64 = AtomicU64::new(0);
    static START: AtomicU64 = AtomicU64::new(u64::MAX);
    static COUNT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let Some(folder) = folder() else { return false };
    if POLLED.fetch_max(n, Relaxed) < n && START.load(Relaxed) == u64::MAX {
        let go = folder.join("go");
        if go.exists() {
            let _ = std::fs::remove_file(&go);
            let count = *COUNT.get_or_init(|| {
                std::env::var("VICTORY_CAPTURE_TRIGGER_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(3)
            });
            START.store(n + 2, Relaxed);
            tracing::info!(found_at = n, first = n + 2, count, "capture trigger: frames listed");
        }
    }
    let start = START.load(Relaxed);
    let count = *COUNT.get().unwrap_or(&3);
    // Past its frames the trigger is armed again: another `go` lists more
    // (one style of a shop item, then another, in one run).
    if start != u64::MAX && n >= start + count {
        let _ = START.compare_exchange(start, u64::MAX, Relaxed, Relaxed);
        return false;
    }
    start != u64::MAX && n >= start && n < start + count
}

/// Frames listed in `VICTORY_CAPTURE_FRAMES` (comma-separated): saved
/// too, and their draws traced at debug level.
pub(crate) fn listed(n: u64) -> bool {
    if triggered(n) {
        return true;
    }
    static LIST: std::sync::OnceLock<Vec<u64>> = std::sync::OnceLock::new();
    let named = LIST
        .get_or_init(|| {
            let list = std::env::var("VICTORY_CAPTURE_FRAMES").unwrap_or_default();
            list.split(',')
                .filter_map(|f| f.trim().parse().ok())
                .collect()
        })
        .contains(&n);
    // `VICTORY_CAPTURE_WORLD`: also the 2nd and the 6th frame after the first
    // one that ran 500 draws or more (a title's first 3D frames: their
    // numbers depend on how long the menus were shown), and the 30th and
    // the 80th (the title opens with a cutscene made in the
    // engine: later shots of it, in case the first is dark by design).
    //
    // `VICTORY_CAPTURE_WORLD_ALSO` (comma-separated): more frames counted
    // from that first one (the title's blue patches show from
    // about the 118th frame on, when the window's model has arrived and
    // the reflections hold values: none of the four above has them).
    static ALSO: std::sync::OnceLock<Vec<u64>> = std::sync::OnceLock::new();
    let also = ALSO.get_or_init(|| {
        let list = std::env::var("VICTORY_CAPTURE_WORLD_ALSO").unwrap_or_default();
        list.split(',')
            .filter_map(|f| f.trim().parse().ok())
            .collect()
    });
    let first = WORLD.load(std::sync::atomic::Ordering::Relaxed);
    let after = n.wrapping_sub(first);
    named || first != u64::MAX && ([2, 6, 30, 80].contains(&after) || also.contains(&after))
}

/// With a capture folder, for the frames [`listed`]: `what` is added to
/// the frame's `frame-<n>-ops.txt`, one line per draw, dispatch, copy or
/// drop in the order recorded (the title records on several threads, so
/// lines of different lists interleave; each names its list). The file
/// says which pass writes which target, to find the pass whose output
/// stays empty.
#[cfg(feature = "diagnostics")]
pub(crate) fn op(list: usize, what: impl FnOnce() -> String) {
    use std::io::Write;
    let frame = crate::queue::presented() + 1;
    if !listed(frame) {
        // Before the world: the last lines are kept, and written out when
        // it starts (`before-world-ops.txt`): what the title drew just
        // before (the title shows a title card there, whose text
        // did not show).
        if world_on() && WORLD.load(std::sync::atomic::Ordering::Relaxed) == u64::MAX {
            // At most 300 lines of a frame: the world's first frame alone
            // (thousands of operations, recorded before it is known to be
            // the world's) pushed everything before it out.
            static IN_FRAME: std::sync::Mutex<(u64, u32)> = std::sync::Mutex::new((0, 0));
            {
                let mut in_frame = IN_FRAME.lock().unwrap_or_else(|e| e.into_inner());
                if in_frame.0 != frame {
                    *in_frame = (frame, 0);
                }
                in_frame.1 += 1;
                if in_frame.1 > 300 {
                    return;
                }
            }
            let what = what();
            let mut ring = RING.lock().unwrap_or_else(|e| e.into_inner());
            if ring.len() >= RING_LINES {
                ring.pop_front();
            }
            ring.push_back(format!("frame {frame} list {list:#x} {what}"));
        }
        return;
    }
    let Some(folder) = folder() else {
        return;
    };
    // Lines of two frames interleave (lists of the next frame are recorded
    // on other threads while one is presented). The file is made empty
    // only the first time its frame is seen, and appended to after: making
    // it again at every switch threw away all but the last stretch (the
    // decoration bake's frame kept 5 lines of thousands).
    static FILE: std::sync::Mutex<(Option<(u64, std::fs::File)>, Vec<(u64, u64)>)> =
        std::sync::Mutex::new((None, Vec::new()));
    let what = what();
    let mut state = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let (file, counts) = &mut *state;
    if file.as_ref().is_none_or(|f| f.0 != frame) {
        let first = !counts.iter().any(|c| c.0 == frame);
        let path = folder.join(format!("frame-{frame}-ops.txt"));
        let opened = if first {
            std::fs::File::create(path)
        } else {
            std::fs::OpenOptions::new().append(true).open(path)
        };
        let Ok(opened) = opened else {
            return;
        };
        if first {
            counts.push((frame, 0));
        }
        *file = Some((frame, opened));
    }
    let Some(count) = counts.iter_mut().find(|c| c.0 == frame) else {
        return;
    };
    count.1 += 1;
    let n = count.1;
    if let Some((_, f)) = file.as_mut() {
        let _ = writeln!(f, "{n} list {list:#x} {what}");
    }
}

/// The last lines of [`op`] before the world.
#[cfg(feature = "diagnostics")]
static RING: std::sync::Mutex<std::collections::VecDeque<String>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
#[cfg(feature = "diagnostics")]
const RING_LINES: usize = 6000;

/// Whether `VICTORY_CAPTURE_WORLD` is set.
fn world_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CAPTURE_WORLD").is_some())
}

/// The first frame that ran 500 draws or more (`VICTORY_CAPTURE_WORLD`).
static WORLD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

/// At the present of `frame`: the draws run on the host so far.
pub(crate) fn frame_drew(frame: u64, drawn: u64) {
    use std::sync::atomic::Ordering::Relaxed;
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let before = LAST.swap(drawn, Relaxed);
    if world_on()
        && drawn.saturating_sub(before) >= 500
        && WORLD.compare_exchange(u64::MAX, frame, Relaxed, Relaxed).is_ok()
    {
        tracing::info!(frame, "the first frame of 500 draws or more: frames {} and {} are captured", frame + 2, frame + 6);
        #[cfg(feature = "diagnostics")]
        if let Some(folder) = folder() {
            let lines: Vec<String> = std::mem::take(&mut *RING.lock().unwrap_or_else(|e| e.into_inner())).into();
            let _ = std::fs::write(folder.join("before-world-ops.txt"), lines.join("
"));
        }
    }
}

/// Whether frame `n` is saved.
pub(crate) fn wanted(n: u64) -> bool {
    // Before the world, with `VICTORY_CAPTURE_WORLD`: every 16th frame too
    // (small pictures of menus, loading screens and title cards).
    let before_world = world_on() && n.is_multiple_of(16) && WORLD.load(std::sync::atomic::Ordering::Relaxed) == u64::MAX;
    // In the world: every 8th frame's picture, a timeline of the opening
    // cutscene (its shots do not fall on the same frame numbers from run to
    // run, so single frames cannot be compared between runs).
    let first = WORLD.load(std::sync::atomic::Ordering::Relaxed);
    let in_world = world_on() && first != u64::MAX && n > first && (n - first).is_multiple_of(8);
    folder().is_some() && (n.is_power_of_two() || listed(n) || before_world || in_world || shot_asked(n))
}

/// The file `<folder>\shot` asks for the next presented frame's picture
/// (`frame-<n>.png`, half size; `shot-frame.txt` then holds `n`), for a
/// script outside the game that looks while it drives it
/// (`VICTORY_PAD_FILE`), whatever window is in front. Looked for once a
/// frame; the answer is kept for the frame (asked twice at its present).
fn shot_asked(n: u64) -> bool {
    static LAST: std::sync::Mutex<(u64, bool)> = std::sync::Mutex::new((u64::MAX, false));
    let Some(folder) = folder() else { return false };
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.0 == n {
        return last.1;
    }
    let shot = folder.join("shot");
    let asked = shot.exists() && std::fs::remove_file(&shot).is_ok();
    if asked {
        let _ = std::fs::write(folder.join("shot-frame.txt"), n.to_string());
    }
    *last = (n, asked);
    asked
}

/// Saves 8-bit RGBA or BGRA rows (`pitch` bytes apart) as frame `n`.
pub(crate) fn save(n: u64, width: u32, height: u32, pitch: usize, bgra: bool, rows: &[u8]) {
    save_as(&format!("frame-{n}"), width, height, pitch, bgra, rows);
}

/// Saves 8-bit RGBA or BGRA rows as `<name>.png`, at half size.
fn save_as(name: &str, width: u32, height: u32, pitch: usize, bgra: bool, rows: &[u8]) {
    let Some(folder) = folder() else { return };
    let (w, h) = ((width / 2).max(1), (height / 2).max(1));
    // Filter byte 0 per row, then RGB of every other pixel of every other row.
    let mut raw = Vec::with_capacity((w as usize * 3 + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(0);
        let row = &rows[(2 * y).min(height as usize - 1) * pitch..];
        for x in 0..w as usize {
            let p = &row[(2 * x).min(width as usize - 1) * 4..][..3];
            if bgra {
                raw.extend([p[2], p[1], p[0]]);
            } else {
                raw.extend_from_slice(p);
            }
        }
    }
    let png = encode(w, h, &raw);
    let path = folder.join(format!("{name}.png"));
    match std::fs::write(&path, png) {
        Ok(()) => tracing::info!(path = %path.display(), "frame saved"),
        Err(e) => tracing::warn!(error = %e, path = %path.display(), "frame not saved"),
    }
}

/// A PNG of `width * height` pixels of 8-bit RGB.
pub(crate) fn png(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let row = width as usize * 3;
    let mut raw = Vec::with_capacity((row + 1) * height as usize);
    for line in rgb.chunks_exact(row.max(1)) {
        raw.push(0);
        raw.extend_from_slice(line);
    }
    encode(width, height, &raw)
}

/// A PNG of rows of RGB, each behind its filter byte.
fn encode(w: u32, h: u32, raw: &[u8]) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend(w.to_be_bytes());
    header.extend(h.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]); // 8-bit RGB
    chunk(&mut png, b"IHDR", &header);
    let mut compressed = vec![0u8; zlib_rs::compress_bound(raw.len())];
    let (idat, rc) = zlib_rs::compress_slice(&mut compressed, raw, zlib_rs::DeflateConfig::new(3));
    debug_assert_eq!(rc, zlib_rs::ReturnCode::Ok);
    chunk(&mut png, b"IDAT", idat);
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend((data.len() as u32).to_be_bytes());
    let start = png.len();
    png.extend(kind);
    png.extend(data);
    let crc = crc32(&png[start..]);
    png.extend(crc.to_be_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// Records a copy of `texture` (in the copy-source state) into a
/// readback buffer.
pub(crate) fn read_back(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    texture: &ID3D12Resource,
) -> Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)> {
    read_back_of(device, list, texture, 0)
}

/// As [`read_back`], of subresource `sub` (the stencil plane of a
/// one-level, one-slice depth-stencil texture is subresource 1).
fn read_back_of(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    texture: &ID3D12Resource,
    sub: u32,
) -> Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)> {
    let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
    let mut total = 0;
    // SAFETY: a live texture; outputs for one subresource.
    unsafe {
        let desc = texture.GetDesc();
        device.GetCopyableFootprints(
            &desc,
            sub,
            1,
            0,
            Some(&mut footprint),
            None,
            None,
            Some(&mut total),
        );
    }
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_READBACK,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: total,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: plain creation; an open list; locations naming live resources.
    unsafe {
        device
            .CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut buffer,
            )
            .ok()?;
        let buffer = buffer?;
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&buffer),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: footprint,
            },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(texture),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: sub,
            },
        };
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        Some((buffer, footprint))
    }
}

/// Saves a frame read back by [`read_back`] (8-bit color only).
pub(crate) fn save_read_back(
    frame: u64,
    buffer: &ID3D12Resource,
    footprint: &D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
) {
    let f = footprint.Footprint;
    let bgra = match f.Format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => false,
        DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => true,
        other => {
            tracing::warn!(format = other.0, "frame not saved: not 8-bit color");
            return;
        }
    };
    let mut data = std::ptr::null_mut();
    // SAFETY: the copy finished (every submission is waited for); the
    // mapping spans the footprint's rows.
    unsafe {
        if buffer.Map(0, None, Some(&mut data)).is_err() {
            return;
        }
        let len = f.RowPitch as usize * f.Height as usize;
        let rows = std::slice::from_raw_parts(data.cast::<u8>(), len);
        save(frame, f.Width, f.Height, f.RowPitch as usize, bgra, rows);
        buffer.Unmap(0, None);
    }
}

/// With `VICTORY_DUMP_TARGETS` set: title textures the frames listed in
/// `VICTORY_CAPTURE_FRAMES` render to or write, in first-use order, saved
/// at that frame's present as `frame-<n>-<i>-<resource>-<w>x<h>-f<format>.png`
/// (what each holds at the end of the frame; formats normalized to show
/// structure: floats scaled by their largest value, depth by its range).
/// The host copies are held: the title may release a target before the
/// frame is presented.
static TARGETS: std::sync::Mutex<Vec<(usize, std::sync::Arc<crate::resource::HostTexture>)>> =
    std::sync::Mutex::new(Vec::new());

fn dump_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| folder().is_some() && crate::switch::on("VICTORY_DUMP_TARGETS"))
}

/// Notes a title texture the frame being built renders to or writes.
pub(crate) fn note_target(resource: crate::object::This) {
    if resource.is_null() || !dump_on() || !listed(crate::queue::presented() + 1) {
        return;
    }
    let mut targets = TARGETS.lock().unwrap_or_else(|e| e.into_inner());
    if !targets.iter().any(|&(r, _)| r == resource as usize)
        && let Some(copy) = crate::resource::host_copy(resource)
        && dump_size_wanted(&copy.texture)
    {
        targets.push((resource as usize, copy));
    }
}

/// `VICTORY_LOG_BAKES=1` (with `VICTORY_CAPTURE`): every draw of the
/// title's decoration bake programs, in any frame, is written to
/// `bakes.txt` (its ops line: targets and the heap slots it picks from) and
/// its targets are saved at that frame's present as
/// `bake-<frame>-<i>-<resource>-<w>x<h>-f<format>.png`. A bake runs once per
/// selection change (shop tattoos, faces), which a clip-key trigger timed
/// by hand kept missing.
/// `VICTORY_LOG_BAKES=2`: light (diagnostics): bake draws get a short line
/// and their snapshots, without the ops text, slot states or memory reads,
/// which slowed recording enough that the bare tattoos stopped happening.
#[cfg(feature = "diagnostics")]
pub(crate) fn bakes_light() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("VICTORY_LOG_BAKES").is_ok_and(|v| v.trim() == "2"))
}

#[cfg(feature = "diagnostics")]
pub(crate) fn bakes_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| folder().is_some() && crate::switch::on("VICTORY_LOG_BAKES"))
}

/// Bake targets waiting for their frame's present ([`bakes_on`]).
#[cfg(feature = "diagnostics")]
static BAKE_TARGETS: std::sync::Mutex<Vec<(usize, std::sync::Arc<crate::resource::HostTexture>)>> =
    std::sync::Mutex::new(Vec::new());

/// A bake draw being recorded: its ops line, and its targets noted.
#[cfg(feature = "diagnostics")]
pub(crate) fn bake_draw(list: usize, text: String, targets: &[usize]) {
    use std::io::Write;
    let Some(folder) = folder() else { return };
    let frame = crate::queue::presented() + 1;
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("bakes.txt")) {
        let _ = writeln!(f, "bake {n} frame {frame} list {list:#x} {text}");
    }
    if n.is_power_of_two() {
        tracing::info!(n, frame, "bake draws written to bakes.txt (VICTORY_LOG_BAKES)");
    }
    {
        let mut lists = BAKE_LISTS.lock().unwrap_or_else(|e| e.into_inner());
        lists.retain(|&(l, f)| l != list && f + 2 >= frame);
        lists.push((list, frame));
    }
    if bakes_light() {
        return;
    }
    let mut waiting = BAKE_TARGETS.lock().unwrap_or_else(|e| e.into_inner());
    for &t in targets {
        if t != 0
            && !waiting.iter().any(|&(r, _)| r == t)
            && let Some(copy) = crate::resource::host_copy(t as crate::object::This)
        {
            waiting.push((t, copy));
        }
    }
}

/// Lists that recorded a bake draw lately, and the frame.
#[cfg(feature = "diagnostics")]
static BAKE_LISTS: std::sync::Mutex<Vec<(usize, u64)>> = std::sync::Mutex::new(Vec::new());

/// With [`bakes_on`]: a dispatch recorded in a list that recorded a bake
/// draw this frame or the one before (the bake's blur, mips and BC3
/// compression) goes to `bakes.txt` with its ops line.
#[cfg(feature = "diagnostics")]
pub(crate) fn bake_dispatch(list: usize, text: impl FnOnce() -> String) {
    use std::io::Write;
    if !bakes_on() || bakes_light() {
        return;
    }
    let frame = crate::queue::presented() + 1;
    if !BAKE_LISTS.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|&(l, f)| l == list && f + 1 >= frame) {
        return;
    }
    let Some(folder) = folder() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("bakes.txt")) {
        let _ = writeln!(f, "dispatch frame {frame} list {list:#x} {}", text());
    }
}

/// With [`bakes_on`]: a copy into a block-compressed texture (the
/// decoration atlas the bake's result is copied into, level by level) goes
/// to `bakes.txt`, and the texture is saved at the frame's present (level 0).
#[cfg(feature = "diagnostics")]
pub(crate) fn bake_copy(list: usize, dst: usize, level: Option<u32>, src: usize, texture: &ID3D12Resource) {
    use std::io::Write;
    if !bakes_on() {
        return;
    }
    // SAFETY: a live resource.
    let d = unsafe { texture.GetDesc() };
    if bc_block_bytes(d.Format.0 as u32).is_none() || d.Width < 1024 {
        return;
    }
    let Some(folder) = folder() else { return };
    let frame = crate::queue::presented() + 1;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("bakes.txt")) {
        let _ = writeln!(
            f,
            "copy frame {frame} list {list:#x} to {dst:#x} {}x{} f{} levels {} level {level:?} from {src:#x} host {:?}",
            d.Width, d.Height, d.Format.0, d.MipLevels,
            crate::resource::host_copy(src as crate::object::This).map(|c| std::sync::Arc::as_ptr(&c) as usize as *const u8)
        );
    }
    if let Some(copy) = crate::resource::host_copy(dst as crate::object::This) {
        let mut recent = RECENT_ATLASES.lock().unwrap_or_else(|e| e.into_inner());
        // The newest object at an address (atlases are released and their
        // addresses used again).
        recent.retain(|(r, c)| *r != dst || std::sync::Arc::ptr_eq(c, &copy));
        if !recent.iter().any(|(r, _)| *r == dst) {
            if recent.len() >= 4 {
                recent.remove(0);
            }
            recent.push((dst, copy));
        }
    }
    let mut waiting = BAKE_TARGETS.lock().unwrap_or_else(|e| e.into_inner());
    for r in [dst, src] {
        if !waiting.iter().any(|&(w, _)| w == r)
            && let Some(copy) = crate::resource::host_copy(r as crate::object::This)
        {
            waiting.push((r, copy));
        }
    }
}

/// With [`bakes_on`]: a write into one of the recent atlases other than the
/// bake's copies (`how`), recorded or submitted now, goes to `bakes.txt`
/// (what overwrites an atlas after its copy).
#[cfg(feature = "diagnostics")]
pub(crate) fn note_atlas_write(resource: usize, how: &str, list: usize) {
    use std::io::Write;
    if !bakes_on() {
        return;
    }
    if !RECENT_ATLASES.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(r, _)| *r == resource) {
        return;
    }
    let Some(folder) = folder() else { return };
    let frame = crate::queue::presented() + 1;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("bakes.txt")) {
        let _ = writeln!(
            f,
            "write frame {frame} into atlas {resource:#x} by {how} list {list:#x} host_written {}",
            crate::texture::host_wrote(resource)
        );
    }
    tracing::warn!(frame, resource = format!("{resource:#x}"), how, "a write into a decoration atlas after its bake's copy");
}

/// Snapshots taken in a bake's own list right after its copy into level 0
/// of an atlas ([`after_bake_copy`]): frame, name, read-back buffer,
/// footprint, whether its texels are BC3 blocks written as R32G32B32A32.
#[cfg(feature = "diagnostics")]
static SNAPS: std::sync::Mutex<Vec<(u64, String, ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT, bool)>> =
    std::sync::Mutex::new(Vec::new());

/// With [`bakes_on`], after a copy into level 0 of a block-compressed
/// texture: in the same list, the texture's level 0 and the copy's source
/// are copied into read-back buffers (saved 60 frames later, when the
/// list has surely run, as `snap-<frame>-...`): what the atlas holds right
/// after the copy, before anything else can write it.
#[cfg(feature = "diagnostics")]
pub(crate) fn after_bake_copy(list: &crate::host::HostList, to: &ID3D12Resource, dst: usize, level: Option<u32>, src: usize, src_sub: u32) {
    // SAFETY: a live resource.
    let d = unsafe { to.GetDesc() };
    // After level 0's copy, and again after the last level's (level 0 read
    // both times): whether a later level's copy writes level 0.
    let last = level == Some(u32::from(d.MipLevels).saturating_sub(1));
    if !bakes_on() || !(level == Some(0) || last) {
        return;
    }
    if bc_block_bytes(d.Format.0 as u32).is_none() || d.Width < 1024 {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let frame = crate::queue::presented() + 1;
    let mut snaps = SNAPS.lock().unwrap_or_else(|e| e.into_inner());
    if snaps.len() >= 300 {
        return;
    }
    // SAFETY: an open list; `to` is in the copy destination state (the copy
    // just recorded wrote it), moved to a copy source and back.
    unsafe {
        list.list.ResourceBarrier(&[crate::host::transition(to, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        if let Some((buffer, footprint)) = read_back_of(&host.device, &list.list, to, 0) {
            let when = if last { "-after-last-level" } else { "" };
            snaps.push((frame, format!("snap-{frame}-atlas-{dst:#x}{when}"), buffer, footprint, false));
        }
        if last {
            list.list.ResourceBarrier(&[crate::host::transition(to, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]);
            return;
        }
        list.list.ResourceBarrier(&[crate::host::transition(to, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]);
        // The source is in the copy source state (the copy read it).
        if let Some(copy) = crate::resource::host_copy(src as crate::object::This) {
            let sd = copy.texture.GetDesc();
            if let Some((buffer, footprint)) = read_back_of(&host.device, &list.list, &copy.texture, src_sub) {
                snaps.push((frame, format!("snap-{frame}-source-{src:#x}-sub{src_sub}"), buffer, footprint, matches!(sd.Format.0, 1..=4)));
            }
        }
    }
}

/// With [`bakes_on`], before a bake draw: level 0 of the host copy of title
/// texture `resource` (an art slot of the bake, picked by index) is read back
/// in the list, at that point (`snap-<frame>-art-<slot>-<resource>`): whether
/// the art is there when the card runs the bake. Once per frame and slot.
#[cfg(feature = "diagnostics")]
pub(crate) fn before_bake_draw(list: &crate::host::HostList, slot: u32, resource: crate::object::This) {
    use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATES as State;
    if !bakes_on() || resource.is_null() {
        return;
    }
    static SEEN: std::sync::Mutex<Vec<(u64, u32)>> = std::sync::Mutex::new(Vec::new());
    let frame = crate::queue::presented() + 1;
    {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        seen.retain(|&(f, _)| f + 4 > frame);
        if seen.contains(&(frame, slot)) {
            return;
        }
        seen.push((frame, slot));
    }
    let Some(host) = crate::host::host() else { return };
    let Some(copy) = crate::resource::host_copy(resource) else { return };
    // SAFETY: a live resource.
    let d = unsafe { copy.texture.GetDesc() };
    if d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || d.SampleDesc.Count > 1 {
        return;
    }
    let mut snaps = SNAPS.lock().unwrap_or_else(|e| e.into_inner());
    if snaps.len() >= 400 {
        return;
    }
    let Some((texture, before)) = list.transition(resource, 0x800) else {
        // Already a copy source in this list.
        // SAFETY: an open list.
        if let Some((buffer, footprint)) = read_back_of(&host.device, &list.list, &copy.texture, 0) {
            snaps.push((frame, format!("snap-{frame}-art-{slot}-{:#x}", resource as usize), buffer, footprint, false));
        }
        return;
    };
    let from = crate::host::legal_state(texture, before);
    // SAFETY: an open list and a live texture, moved to a copy source and back.
    unsafe {
        list.list.barriers(&[crate::host::transition(texture, State(from as i32), State(0x800))]);
        if let Some((buffer, footprint)) = read_back_of(&host.device, &list.list, texture, 0) {
            snaps.push((frame, format!("snap-{frame}-art-{slot}-{:#x}", resource as usize), buffer, footprint, false));
        }
    }
    drop(snaps);
    if let Some((texture, now)) = list.transition(resource, before) {
        let to = crate::host::legal_state(texture, before);
        // SAFETY: as above.
        unsafe { list.list.barriers(&[crate::host::transition(texture, State(now as i32), State(to as i32))]) };
    }
}

/// Buffer snapshots of bake draws ([`bake_buffer_snap`]): frame, label,
/// title address and length, read-back buffer, hash of title memory when the
/// draw was recorded, and at the list's submission (0 until then).
#[cfg(feature = "diagnostics")]
#[allow(clippy::type_complexity)]
static BUF_SNAPS: std::sync::Mutex<Vec<(u64, String, u64, u64, ID3D12Resource, u64, std::sync::Arc<std::sync::atomic::AtomicU64>)>> =
    std::sync::Mutex::new(Vec::new());

#[cfg(feature = "diagnostics")]
fn hash_bytes(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish() | 1
}

/// With [`bakes_on`], at a bake draw: `len` bytes of title memory at
/// `address` that the draw reads as a buffer. Hashed now, hashed again at
/// the list's submission, and what the card's copy holds at this point of
/// the list is read back; 60 frames later the three hashes go to
/// `bakes.txt` (`buffer` lines): a bake that drew nothing with its art right
/// on the card may have read stale geometry.
#[cfg(feature = "diagnostics")]
pub(crate) fn bake_buffer_snap(list: &crate::host::HostList, label: String, address: u64, len: u64) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    if !bakes_on() || address == 0 || len == 0 {
        return;
    }
    let len = len.min(1 << 20);
    let Some(host) = crate::host::host() else { return };
    let Some(shadow) = crate::shadow::find(address, len) else { return };
    let len = len.min(shadow.left(address));
    let Some(offset) = shadow.offset_in(address) else { return };
    let mut snaps = BUF_SNAPS.lock().unwrap_or_else(|e| e.into_inner());
    if snaps.len() >= 400 {
        return;
    }
    let mut bytes = vec![0u8; len as usize];
    let got = crate::host::read_there(address as *const u8, &mut bytes);
    let recorded = if got == bytes.len() { hash_bytes(&bytes) } else { 0 };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: len,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: plain creation; an open list; live buffers (a buffer may be
    // copied from in any state it is promoted from).
    unsafe {
        if host
            .device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut buffer)
            .is_err()
        {
            return;
        }
        let Some(buffer) = buffer else { return };
        list.list.CopyBufferRegion(&buffer, 0, &shadow.buffer, offset, len);
        let submitted = std::sync::Arc::new(AtomicU64::new(0));
        let at_submit = submitted.clone();
        list.defer_host(move || {
            let mut bytes = vec![0u8; len as usize];
            if crate::host::read_there(address as *const u8, &mut bytes) == bytes.len() {
                at_submit.store(hash_bytes(&bytes), Relaxed);
            }
        });
        snaps.push((crate::queue::presented() + 1, label, address, len, buffer, recorded, submitted));
    }
}

/// At a present: buffer snapshots of [`bake_buffer_snap`] 60 frames old.
#[cfg(feature = "diagnostics")]
pub(crate) fn save_buffer_snaps(frame: u64) {
    use std::io::Write;
    let due: Vec<_> = {
        let mut snaps = BUF_SNAPS.lock().unwrap_or_else(|e| e.into_inner());
        if snaps.is_empty() {
            return;
        }
        let (due, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut *snaps).into_iter().partition(|s| s.0 + 60 <= frame);
        *snaps = keep;
        due
    };
    let Some(folder) = folder() else { return };
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("bakes.txt")) else { return };
    for (at, label, address, len, buffer, recorded, submitted) in due {
        let mut data = std::ptr::null_mut();
        // SAFETY: the list ran (60 presents later); `len` bytes.
        let card = unsafe {
            if buffer.Map(0, None, Some(&mut data)).is_err() {
                continue;
            }
            hash_bytes(std::slice::from_raw_parts(data.cast::<u8>(), len as usize))
        };
        let submitted = submitted.load(std::sync::atomic::Ordering::Relaxed);
        let _ = writeln!(
            f,
            "buffer frame {at} {label} at {address:#x}+{len:#x} recorded {recorded:x} submitted {submitted:x} card {card:x} {}",
            if card == submitted { "card=submitted" } else if card == recorded { "card=recorded" } else { "CARD DIFFERS" }
        );
    }
}

/// At a present: snapshots of [`after_bake_copy`] 60 frames old or more
/// are saved.
#[cfg(feature = "diagnostics")]
pub(crate) fn save_snaps(frame: u64) {
    let due: Vec<_> = {
        let mut snaps = SNAPS.lock().unwrap_or_else(|e| e.into_inner());
        if snaps.is_empty() {
            return;
        }
        let (due, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut *snaps).into_iter().partition(|s| s.0 + 60 <= frame);
        *snaps = keep;
        due
    };
    for (_, name, buffer, footprint, blocks) in due {
        let f = footprint.Footprint;
        let mut data = std::ptr::null_mut();
        // SAFETY: the list ran (60 presents later).
        unsafe {
            if buffer.Map(0, None, Some(&mut data)).is_err() {
                continue;
            }
            let pitch = f.RowPitch as usize;
            if blocks {
                let rows = std::slice::from_raw_parts(data.cast::<u8>(), pitch * f.Height as usize);
                let (w, h) = (f.Width as usize * 4, f.Height as usize * 4);
                save_as(&name, w as u32, h as u32, w * 4, false, &bc_to_rgba(16, w, h, pitch, rows));
                save_as(&format!("{name}-alpha"), w as u32, h as u32, w * 4, false, &bc3_alpha_to_rgba(w, h, pitch, rows));
            } else if bc_block_bytes(f.Format.0 as u32).is_none() && f.Format.0 >= 94 {
                // BC6/BC7 (no decoder here): how much of it is not zero.
                let rows = std::slice::from_raw_parts(data.cast::<u8>(), pitch * (f.Height as usize).div_ceil(4));
                let nonzero = rows.iter().filter(|&&b| b != 0).count();
                if let Some(folder) = folder()
                    && let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("bakes.txt"))
                {
                    use std::io::Write;
                    let _ = writeln!(file, "snapshot {name} f{} {}x{} nonzero {:.3}", f.Format.0, f.Width, f.Height, nonzero as f64 / rows.len().max(1) as f64);
                }
            } else if let Some(block) = bc_block_bytes(f.Format.0 as u32) {
                let rows = std::slice::from_raw_parts(data.cast::<u8>(), pitch * (f.Height as usize).div_ceil(4));
                let (w, h) = (f.Width as usize, f.Height as usize);
                save_as(&name, w as u32, h as u32, w * 4, false, &bc_to_rgba(block, w, h, pitch, rows));
                if block == 16 {
                    save_as(&format!("{name}-alpha"), w as u32, h as u32, w * 4, false, &bc3_alpha_to_rgba(w, h, pitch, rows));
                }
            }
            buffer.Unmap(0, None);
        }
    }
}

/// With [`bakes_on`], every second present: level 2 of each recent atlas
/// is read back and hashed; a change is written to `bakes.txt` with the
/// frame it was last the same and the time (to find what overwrote an atlas
/// after its bake's copy, and when).
#[cfg(feature = "diagnostics")]
pub(crate) fn watch_atlases(frame: u64) {
    if bakes_light() {
        return;
    }
    use std::hash::{Hash, Hasher};
    use std::io::Write;
    static LAST: std::sync::Mutex<Vec<(usize, u64, u64)>> = std::sync::Mutex::new(Vec::new());
    if !bakes_on() || frame % 2 != 0 {
        return;
    }
    let recent = RECENT_ATLASES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if recent.is_empty() {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let Some(folder) = folder() else { return };
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    for (resource, copy) in &recent {
        let texture = &copy.texture;
        // Level 2 must exist (an atlas of fewer levels gave a footprint of
        // garbage, and the hash read past the mapping: crash at world load).
        // SAFETY: a live resource.
        if unsafe { texture.GetDesc() }.MipLevels < 3 {
            continue;
        }
        let Ok(list) = host.new_list() else { return };
        let state = D3D12_RESOURCE_STATES(crate::host::legal_state(texture, copy.state.load(std::sync::atomic::Ordering::Relaxed)) as i32);
        let source = D3D12_RESOURCE_STATE_COPY_SOURCE;
        // SAFETY: an open list of ours and a live texture, moved to a copy
        // source and back.
        let read = unsafe {
            if state != source {
                list.list.ResourceBarrier(&[crate::host::transition(texture, state, source)]);
            }
            let read = read_back_of(&host.device, &list.list, texture, 2);
            if state != source {
                list.list.ResourceBarrier(&[crate::host::transition(texture, source, state)]);
            }
            read
        };
        list.close();
        host.execute(&[&list]);
        let Some((buffer, footprint)) = read else { continue };
        let f = footprint.Footprint;
        let bytes = f.RowPitch as usize * (f.Height as usize).div_ceil(4);
        // SAFETY: a live buffer.
        if bytes == 0 || bytes as u64 > unsafe { buffer.GetDesc() }.Width {
            continue;
        }
        let mut data = std::ptr::null_mut();
        // SAFETY: the copy ran (as for the target dumps); the mapping spans
        // the footprint's block rows.
        let hash = unsafe {
            if buffer.Map(0, None, Some(&mut data)).is_err() {
                continue;
            }
            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::slice::from_raw_parts(data.cast::<u8>(), bytes).hash(&mut h);
            buffer.Unmap(0, None);
            h.finish()
        };
        match last.iter_mut().find(|e| e.0 == *resource) {
            Some(e) if e.1 != hash => {
                if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("bakes.txt")) {
                    let _ = writeln!(
                        out,
                        "watch frame {frame} atlas {resource:#x} level 2 changed (same up to frame {}) at {:.3} s",
                        e.2,
                        crate::host::now_ms() as f64 / 1e3
                    );
                }
                tracing::warn!(frame, resource = format!("{resource:#x}"), since = e.2, "watched decoration atlas changed");
                *e = (*resource, hash, frame);
            }
            Some(e) => e.2 = frame,
            None => last.push((*resource, hash, frame)),
        }
    }
}

/// The last block-compressed textures bake copies wrote ([`bake_copy`]),
/// with the host copy they had then.
#[cfg(feature = "diagnostics")]
static RECENT_ATLASES: std::sync::Mutex<Vec<(usize, std::sync::Arc<crate::resource::HostTexture>)>> =
    std::sync::Mutex::new(Vec::new());

/// `<folder>\atlas` (with [`bakes_on`]): at the next present, the recent
/// atlases are saved as `atlas-<frame>-<i>-...` with what they hold then,
/// and whether each is still the title texture's host copy goes to
/// `bakes.txt` (a script touches it while the screen shows the tattoos).
#[cfg(feature = "diagnostics")]
pub(crate) fn atlas_asked() -> bool {
    bakes_on() && folder().is_some_and(|f| f.join("atlas").exists())
}

#[cfg(feature = "diagnostics")]
pub(crate) fn dump_atlases(frame: u64) {
    use std::io::Write;
    let Some(folder) = folder() else { return };
    let _ = std::fs::remove_file(folder.join("atlas"));
    let recent = RECENT_ATLASES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(host) = crate::host::host() else { return };
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("bakes.txt")).ok();
    for (i, (resource, copy)) in recent.iter().enumerate() {
        let now = crate::resource::host_copy(*resource as crate::object::This);
        let same = now.as_ref().is_some_and(|n| std::sync::Arc::ptr_eq(n, copy));
        if let Some(f) = log.as_mut() {
            use windows::core::Interface;
            let raw = now.as_ref().unwrap_or(copy).texture.as_raw() as usize;
            let _ = writeln!(f, "atlas frame {frame} {i} {resource:#x} host texture {raw:#x} pool piece {:?}", crate::pool::piece_of(raw));
            let _ = writeln!(
                f,
                "atlas frame {frame} {i} {resource:#x} host copy {} host_written {}",
                if now.is_none() { "gone" } else if same { "same" } else { "REPLACED" },
                crate::texture::host_wrote(*resource)
            );
        }
        let texture = &now.as_ref().unwrap_or(copy).texture;
        // SAFETY: a live resource.
        let d = unsafe { texture.GetDesc() };
        let state = now.as_ref().unwrap_or(copy).state.load(std::sync::atomic::Ordering::Relaxed);
        dump_one_as(host, texture, state, "atlas", frame, i, *resource as crate::object::This, &d);
        // Views the title placed in the atlas's memory: textures of their
        // own on the host, which the bake's copy never wrote.
        let Some((at, desc)) = crate::resource::texture_memory(*resource as crate::object::This) else { continue };
        // SAFETY: 56 bytes in the description's layout.
        let words = unsafe { std::ptr::from_ref(&desc).cast::<[u32; 14]>().read_unaligned() };
        let bytes = crate::resource::placed_bytes(&words).unwrap_or(0);
        for line in crate::descriptor::slots_naming(*resource, at as u64, bytes.max(1)) {
            if let Some(f) = log.as_mut() {
                let _ = writeln!(f, "  slot: {line}");
            }
        }
        let placed = crate::resource::placed_textures_in(at as u64, bytes.max(1));
        if let Some(f) = log.as_mut() {
            let _ = writeln!(f, "atlas frame {frame} {i} {resource:#x} memory {:#x}+{bytes:#x}: {} placed views there", at as u64, placed.len());
        }
        for (j, (view_at, view)) in placed.iter().enumerate() {
            let vcopy = crate::resource::host_copy(*view);
            if let Some(f) = log.as_mut() {
                let vd = vcopy.as_ref().map(|c| {
                    // SAFETY: a live resource.
                    let d = unsafe { c.texture.GetDesc() };
                    (d.Width, d.Height, d.MipLevels, d.Format.0)
                });
                let _ = writeln!(
                    f,
                    "  placed view {view:?} at +{:#x}: {:?} host copy {} host_written {}",
                    view_at - at as u64,
                    vd,
                    if vcopy.is_some() { "yes" } else { "none" },
                    crate::texture::host_wrote(*view as usize)
                );
            }
            if let Some(vcopy) = vcopy {
                // SAFETY: a live resource.
                let vd = unsafe { vcopy.texture.GetDesc() };
                let vstate = vcopy.state.load(std::sync::atomic::Ordering::Relaxed);
                dump_one_as(host, &vcopy.texture, vstate, "placed", frame, i * 10 + j, *view, &vd);
            }
        }
    }
}

/// Whether bake targets wait to be saved at this present.
#[cfg(feature = "diagnostics")]
pub(crate) fn bake_targets_waiting() -> bool {
    bakes_on() && !BAKE_TARGETS.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// At the present of `frame`: saves the bake targets noted since the last.
#[cfg(feature = "diagnostics")]
pub(crate) fn dump_bake_targets(frame: u64) {
    use std::sync::atomic::Ordering::Relaxed;
    let targets = std::mem::take(&mut *BAKE_TARGETS.lock().unwrap_or_else(|e| e.into_inner()));
    let Some(host) = crate::host::host() else { return };
    for (i, (resource, copy)) in targets.iter().enumerate() {
        let texture = &copy.texture;
        // SAFETY: a live resource.
        let d = unsafe { texture.GetDesc() };
        if d.SampleDesc.Count > 1 || d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D {
            continue;
        }
        let state = copy.state.load(Relaxed);
        dump_one_as(host, texture, state, "bake", frame, i, *resource as crate::object::This, &d);
    }
}

/// `VICTORY_DUMP_TARGETS_SIZE=<w>x<h>`: only targets of that size are saved
/// (the decoration bake's 2048x2048 skin targets: saving all ~260 targets of
/// a frame took ~2.5 s a frame, and the menus missed key presses meanwhile).
fn dump_size_wanted(texture: &ID3D12Resource) -> bool {
    static SIZE: std::sync::OnceLock<Option<(u64, u32)>> = std::sync::OnceLock::new();
    let size = SIZE.get_or_init(|| {
        let v = std::env::var("VICTORY_DUMP_TARGETS_SIZE").ok()?;
        let (w, h) = v.trim().split_once(['x', 'X'])?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
    });
    let Some((w, h)) = *size else { return true };
    // SAFETY: a live resource.
    let d = unsafe { texture.GetDesc() };
    d.Width == w && d.Height == h
}

/// At the present of frame `frame`: saves the noted targets.
pub(crate) fn dump_targets(frame: u64) {
    use std::sync::atomic::Ordering::Relaxed;
    texel_report(frame);
    let targets = std::mem::take(&mut *TARGETS.lock().unwrap_or_else(|e| e.into_inner()));
    let Some(host) = crate::host::host() else { return };
    for (i, (resource, copy)) in targets.iter().enumerate() {
        let texture = &copy.texture;
        // SAFETY: a live resource.
        let d = unsafe { texture.GetDesc() };
        if d.SampleDesc.Count > 1 || d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D {
            continue;
        }
        // Every submission has run; the dump's list moves it there and back.
        let state = copy.state.load(Relaxed);
        dump_one(host, texture, state, frame, i, *resource as crate::object::This, &d);
    }
}

fn dump_one(
    host: &crate::host::Host,
    texture: &ID3D12Resource,
    state: u32,
    frame: u64,
    i: usize,
    resource: crate::object::This,
    d: &D3D12_RESOURCE_DESC,
) {
    dump_one_as(host, texture, state, "frame", frame, i, resource, d);
}

/// As [`dump_one`], the file named `<prefix>-<frame>-...`.
#[allow(clippy::too_many_arguments)]
fn dump_one_as(
    host: &crate::host::Host,
    texture: &ID3D12Resource,
    state: u32,
    prefix: &str,
    frame: u64,
    i: usize,
    resource: crate::object::This,
    d: &D3D12_RESOURCE_DESC,
) {
    let Ok(list) = host.new_list() else { return };
    let state = D3D12_RESOURCE_STATES(crate::host::legal_state(texture, state) as i32);
    let copy = D3D12_RESOURCE_STATE_COPY_SOURCE;
    // SAFETY: an open list of ours and a live texture.
    let read = unsafe {
        if state != copy {
            list.list
                .ResourceBarrier(&[crate::host::transition(texture, state, copy)]);
        }
        let read = read_back(&host.device, &list.list, texture);
        // The stencil plane of a depth-stencil target, which the title's
        // lighting reads (material class in the low bits; 0x08 "inside a
        // room", which the lamps of a room are multiplied by): the plane
        // after the depth plane of a one-level, one-slice texture.
        let stencil = (matches!(d.Format.0, 19..=22 | 44..=47)
            && d.MipLevels == 1
            && d.DepthOrArraySize == 1)
            .then(|| read_back_of(&host.device, &list.list, texture, 1))
            .flatten();
        if state != copy {
            list.list
                .ResourceBarrier(&[crate::host::transition(texture, copy, state)]);
        }
        (read, stencil)
    };
    let (read, stencil) = read;
    list.close();
    host.execute(&[&list]);
    if let Some((buffer, footprint)) = stencil {
        stencil_values(&buffer, &footprint, frame, resource);
    }
    let Some((buffer, footprint)) = read else { return };
    let f = footprint.Footprint;
    let mut data = std::ptr::null_mut();
    // SAFETY: the copy finished; the mapping spans the footprint's rows.
    unsafe {
        if buffer.Map(0, None, Some(&mut data)).is_err() {
            return;
        }
        let pitch = f.RowPitch as usize;
        // Block-compressed (BC1 to BC3): a row of the footprint is a row of
        // 4x4 blocks; its colour blocks are decoded (the title's decoration
        // atlas is BC3).
        // R32G32B32A32 (1 to 4): BC3 blocks a compute shader wrote as
        // texels (the decoration bake's compression, copied into the atlas
        // after), shown as the blocks they are.
        if matches!(f.Format.0, 1..=4) && prefix == "bake" {
            let rows = std::slice::from_raw_parts(data.cast::<u8>(), pitch * f.Height as usize);
            let (w, h) = (f.Width as usize * 4, f.Height as usize * 4);
            let rgba = bc_to_rgba(16, w, h, pitch, rows);
            let name = format!("{prefix}-{frame}-{i:02}-{resource:?}-{}x{}-f{}-as-bc", d.Width, d.Height, d.Format.0);
            save_as(&name, w as u32, h as u32, w * 4, false, &rgba);
            buffer.Unmap(0, None);
            return;
        }
        if let Some(block) = bc_block_bytes(f.Format.0 as u32) {
            let rows = std::slice::from_raw_parts(data.cast::<u8>(), pitch * (f.Height as usize).div_ceil(4));
            let rgba = bc_to_rgba(block, f.Width as usize, f.Height as usize, pitch, rows);
            let name = format!("{prefix}-{frame}-{i:02}-{resource:?}-{}x{}-f{}", d.Width, d.Height, d.Format.0);
            save_as(&name, f.Width, f.Height, f.Width as usize * 4, false, &rgba);
            if block == 16 {
                let alpha = bc3_alpha_to_rgba(f.Width as usize, f.Height as usize, pitch, rows);
                save_as(&format!("{name}-alpha"), f.Width, f.Height, f.Width as usize * 4, false, &alpha);
            }
            buffer.Unmap(0, None);
            return;
        }
        let rows = std::slice::from_raw_parts(data.cast::<u8>(), pitch * f.Height as usize);
        // A 24-bit depth plane comes back as 32-bit words: which depth values
        // (low 24 bits) and which top bytes it holds, the most common first.
        if matches!(d.Format.0, 44..=47) {
            let mut depths = std::collections::HashMap::<u32, u32>::new();
            let mut tops = std::collections::HashMap::<u32, u32>::new();
            for y in 0..f.Height as usize {
                for x in 0..f.Width as usize {
                    let at = y * pitch + x * 4;
                    let w = u32::from_le_bytes(rows[at..at + 4].try_into().unwrap_or([0; 4]));
                    *depths.entry(w & 0xff_ffff).or_default() += 1;
                    *tops.entry(w >> 24).or_default() += 1;
                }
            }
            let most = |m: std::collections::HashMap<u32, u32>| {
                let mut v: Vec<(u32, u32)> = m.into_iter().collect();
                v.sort_by_key(|e| std::cmp::Reverse(e.1));
                (v.len(), v.into_iter().take(12).collect::<Vec<_>>())
            };
            tracing::info!(?resource, depths = ?most(depths), top_bytes = ?most(tops), "24-bit depth plane values (value, texels)");
        }
        if let Some(rgba) = to_rgba(f.Format.0 as u32, f.Width as usize, f.Height as usize, pitch, rows) {
            let name = format!(
                "{prefix}-{frame}-{i:02}-{resource:?}-{}x{}-f{}",
                d.Width, d.Height, d.Format.0
            );
            save_as(&name, f.Width, f.Height, f.Width as usize * 4, false, &rgba);
        } else {
            tracing::info!(format = f.Format.0, ?resource, "target not dumped: format");
        }
        buffer.Unmap(0, None);
    }
}

/// Bytes of a 4x4 block of BC1 (8), BC2 and BC3 (16); `None` for other formats.
fn bc_block_bytes(format: u32) -> Option<usize> {
    match format {
        70..=72 => Some(8),
        73..=78 => Some(16),
        _ => None,
    }
}

/// The alpha of BC3 blocks (16 bytes, alpha first: two endpoints and 3-bit
/// indices) as grey RGBA, to see where a decoration is drawn at all.
fn bc3_alpha_to_rgba(w: usize, h: usize, pitch: usize, rows: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    for by in 0..h.div_ceil(4) {
        for bx in 0..w.div_ceil(4) {
            let at = by * pitch + bx * 16;
            let Some(b) = rows.get(at..at + 8) else { continue };
            let (a0, a1) = (u32::from(b[0]), u32::from(b[1]));
            let palette: [u32; 8] = if a0 > a1 {
                [a0, a1, (6 * a0 + a1) / 7, (5 * a0 + 2 * a1) / 7, (4 * a0 + 3 * a1) / 7, (3 * a0 + 4 * a1) / 7, (2 * a0 + 5 * a1) / 7, (a0 + 6 * a1) / 7]
            } else {
                [a0, a1, (4 * a0 + a1) / 5, (3 * a0 + 2 * a1) / 5, (2 * a0 + 3 * a1) / 5, (a0 + 4 * a1) / 5, 0, 255]
            };
            let bits = u64::from_le_bytes([b[2], b[3], b[4], b[5], b[6], b[7], 0, 0]);
            for i in 0..16 {
                let (x, y) = (bx * 4 + i % 4, by * 4 + i / 4);
                if x >= w || y >= h {
                    continue;
                }
                let a = palette[((bits >> (3 * i)) & 7) as usize] as u8;
                out[(y * w + x) * 4..][..4].copy_from_slice(&[a, a, a, 255]);
            }
        }
    }
    out
}

/// The colour of BC1-BC3 blocks as RGBA (alpha left opaque): the colour
/// block is the whole BC1 block, the last 8 bytes of a BC2 or BC3 one.
fn bc_to_rgba(block: usize, w: usize, h: usize, pitch: usize, rows: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    let rgb = |c: u16| {
        let (r, g, b) = (u32::from(c >> 11), u32::from((c >> 5) & 63), u32::from(c & 31));
        [(r * 255 / 31) as u8, (g * 255 / 63) as u8, (b * 255 / 31) as u8]
    };
    for by in 0..h.div_ceil(4) {
        for bx in 0..w.div_ceil(4) {
            let at = by * pitch + bx * block + block - 8;
            let Some(b) = rows.get(at..at + 8) else { continue };
            let (c0, c1) = (u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]]));
            let (p0, p1) = (rgb(c0), rgb(c1));
            let mix = |a: u8, b: u8, wa: u32, wb: u32| ((u32::from(a) * wa + u32::from(b) * wb) / (wa + wb)) as u8;
            let four = block == 16 || c0 > c1;
            let palette = [
                p0,
                p1,
                if four {
                    [mix(p0[0], p1[0], 2, 1), mix(p0[1], p1[1], 2, 1), mix(p0[2], p1[2], 2, 1)]
                } else {
                    [mix(p0[0], p1[0], 1, 1), mix(p0[1], p1[1], 1, 1), mix(p0[2], p1[2], 1, 1)]
                },
                if four { [mix(p0[0], p1[0], 1, 2), mix(p0[1], p1[1], 1, 2), mix(p0[2], p1[2], 1, 2)] } else { [0, 0, 0] },
            ];
            let bits = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            for py in 0..4 {
                for px in 0..4 {
                    let (x, y) = (bx * 4 + px, by * 4 + py);
                    if x >= w || y >= h {
                        continue;
                    }
                    let c = palette[((bits >> (2 * (py * 4 + px))) & 3) as usize];
                    out[(y * w + x) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        }
    }
    out
}

/// Logs which values a stencil plane read back by [`read_back_of`] holds
/// (the most common first), how many texels have each of its bits, and the
/// box of the texels with bit 3 (0x08).
fn stencil_values(
    buffer: &ID3D12Resource,
    footprint: &D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    frame: u64,
    resource: crate::object::This,
) {
    let f = footprint.Footprint;
    let (w, h, pitch) = (f.Width as usize, f.Height as usize, f.RowPitch as usize);
    let mut data = std::ptr::null_mut();
    // SAFETY: the copy finished; the mapping spans the footprint's rows of
    // one byte a texel, the last row without its padding.
    unsafe {
        if h == 0 || w == 0 || buffer.Map(0, None, Some(&mut data)).is_err() {
            return;
        }
        let rows = std::slice::from_raw_parts(data.cast::<u8>(), pitch * (h - 1) + w);
        let mut values = [0u32; 256];
        let mut bits = [0u32; 8];
        // Left, top, right, bottom of the texels with bit 3.
        let mut inside = [u32::MAX, u32::MAX, 0, 0];
        for y in 0..h {
            for (x, &v) in rows[y * pitch..y * pitch + w].iter().enumerate() {
                values[usize::from(v)] += 1;
                for (bit, count) in bits.iter_mut().enumerate() {
                    *count += u32::from(v >> bit & 1);
                }
                if v & 8 != 0 {
                    inside = [
                        inside[0].min(x as u32),
                        inside[1].min(y as u32),
                        inside[2].max(x as u32),
                        inside[3].max(y as u32),
                    ];
                }
            }
        }
        let mut most: Vec<(usize, u32)> = values
            .iter()
            .copied()
            .enumerate()
            .filter(|v| v.1 != 0)
            .collect();
        most.sort_by_key(|v| std::cmp::Reverse(v.1));
        most.truncate(16);
        tracing::info!(
            frame,
            ?resource,
            width = w,
            height = h,
            values = ?most,
            texels_with_bit = ?bits,
            bit3_box = ?inside,
            "stencil plane values (value, texels)"
        );
        buffer.Unmap(0, None);
    }
}

fn half(h: u16) -> f32 {
    let (sign, exp, man) = ((h >> 15) as u32, ((h >> 10) & 0x1f) as i32, (h & 0x3ff) as f32);
    let v = match exp {
        0 => man * 2f32.powi(-24),
        31 if man != 0.0 => f32::NAN,
        31 => f32::INFINITY,
        e => (1.0 + man / 1024.0) * 2f32.powi(e - 15),
    };
    if sign == 1 { -v } else { v }
}

/// A float packed in `bits` with a 5-bit exponent and `man` mantissa bits
/// (the 11- and 10-bit floats of R11G11B10).
fn small_float(bits: u32, man: u32) -> f32 {
    let (exp, m) = ((bits >> man) & 0x1f, (bits & ((1 << man) - 1)) as f32);
    match exp {
        0 => m / (1 << man) as f32 * 2f32.powi(-14),
        31 if m != 0.0 => f32::NAN,
        31 => f32::INFINITY,
        e => (1.0 + m / (1 << man) as f32) * 2f32.powi(e as i32 - 15),
    }
}

/// Converts host-format rows to opaque 8-bit RGBA for the RGB dump. Byte
/// colors and packed 16-bit BGR use their full channel range. Other formats
/// scale to the highest finite value, with single channels shown in grey
/// from their lowest to highest value. Returns `None` for unhandled formats.
fn to_rgba(format: u32, w: usize, h: usize, pitch: usize, rows: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(w * h * 4);
    let px = |x: usize, y: usize, n: usize| &rows[y * pitch + x * n..][..n];
    let u16_at = |b: &[u8], i: usize| u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap_or([0; 4]));
    // Channel values as floats, then scaled.
    type Decode = Box<dyn Fn(&[u8]) -> [f32; 3]>;
    let (n, decode): (usize, Decode) = match format {
        27..=32 => {
            for y in 0..h {
                for x in 0..w {
                    let p = px(x, y, 4);
                    out.extend([p[0], p[1], p[2], 255]);
                }
            }
            return Some(out);
        }
        // B8G8R8A8 and B8G8R8X8 (89 is R10G10B10_XR_BIAS_A2, below).
        87 | 88 | 90..=93 => {
            for y in 0..h {
                for x in 0..w {
                    let p = px(x, y, 4);
                    out.extend([p[2], p[1], p[0], 255]);
                }
            }
            return Some(out);
        }
        // B5G6R5, B5G5R5A1 and B4G4R4A4 store blue in the low bits.
        85 | 86 | 115 => {
            let (rb_bits, green_bits) = match format {
                85 => (5, 6),
                86 => (5, 5),
                _ => (4, 4),
            };
            let unorm8 = |value: u16, bits: u32| {
                let max = (1u16 << bits) - 1;
                (((value & max) * 255 + max / 2) / max) as u8
            };
            for y in 0..h {
                for x in 0..w {
                    let word = u16_at(px(x, y, 2), 0);
                    out.extend([
                        unorm8(word >> (rb_bits + green_bits), rb_bits),
                        unorm8(word >> rb_bits, green_bits),
                        unorm8(word, rb_bits),
                        255,
                    ]);
                }
            }
            return Some(out);
        }
        23..=25 | 89 => (4, Box::new(move |b| {
            let v = u32_at(b, 0);
            [(v & 0x3ff) as f32, (v >> 10 & 0x3ff) as f32, (v >> 20 & 0x3ff) as f32]
        })),
        26 => (4, Box::new(move |b| {
            let v = u32_at(b, 0);
            [small_float(v & 0x7ff, 6), small_float(v >> 11 & 0x7ff, 6), small_float(v >> 22, 5)]
        })),
        9..=10 => (8, Box::new(move |b| [half(u16_at(b, 0)), half(u16_at(b, 1)), half(u16_at(b, 2))])),
        11..=14 => (8, Box::new(move |b| [0, 1, 2].map(|i| f32::from(u16_at(b, i))))),
        33..=34 => (4, Box::new(move |b| [half(u16_at(b, 0)), half(u16_at(b, 1)), 0.0])),
        1..=2 => (16, Box::new(move |b| {
            [0, 1, 2].map(|i| f32::from_bits(u32_at(b, i)))
        })),
        15..=16 => (8, Box::new(move |b| [f32::from_bits(u32_at(b, 0)), f32::from_bits(u32_at(b, 1)), 0.0])),
        35..=38 => (4, Box::new(move |b| [f32::from(u16_at(b, 0)), f32::from(u16_at(b, 1)), 0.0])),
        48..=52 => (2, Box::new(move |b| [f32::from(b[0]), f32::from(b[1]), 0.0])),
        // Single channels (and depth planes): shown as grey.
        39..=43 => (4, Box::new(move |b| [f32::from_bits(u32_at(b, 0)); 3])),
        19..=22 => (8, Box::new(move |b| [f32::from_bits(u32_at(b, 0)); 3])),
        44..=47 => (4, Box::new(move |b| [(u32_at(b, 0) & 0xff_ffff) as f32; 3])),
        53..=54 => (2, Box::new(move |b| [half(u16_at(b, 0)); 3])),
        55..=59 => (2, Box::new(move |b| [f32::from(u16_at(b, 0)); 3])),
        60..=65 => (1, Box::new(move |b| [f32::from(b[0]); 3])),
        _ => return None,
    };
    let values: Vec<[f32; 3]> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| decode(px(x, y, n)))
        .collect();
    let grey = matches!(format, 19..=22 | 39..=47 | 53..=65);
    let finite = values.iter().flatten().copied().filter(|v| v.is_finite());
    let (low, high) = if grey {
        finite.fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)))
    } else {
        (0.0, finite.fold(0.0f32, f32::max))
    };
    let range = (high - low).max(1e-20);
    // How much of the target holds anything: a lit scene and one bright
    // lamp on black have the same highest value.
    let above = values.iter().filter(|v| v.iter().any(|c| c.is_finite() && *c > low)).count();
    let nonzero_percent = above as f32 * 100.0 / values.len().max(1) as f32;
    // Texels with a NaN or an infinite channel (shown black and full).
    let nan_texels = values.iter().filter(|v| v.iter().any(|c| c.is_nan())).count();
    let inf_texels = values.iter().filter(|v| v.iter().any(|c| c.is_infinite())).count();
    tracing::info!(format, low, high, nonzero_percent, nan_texels, inf_texels, "target values");
    // Small float colour targets (the 1x1 luminance and exposure targets):
    // every texel's four channels as numbers. The picture has no alpha and
    // eight bits a channel.
    if matches!(format, 1..=2 | 9..=10) && w * h <= 16 {
        for y in 0..h {
            for x in 0..w {
                let b = px(x, y, n);
                let texel: [f32; 4] = if n == 16 {
                    [0, 1, 2, 3].map(|i| f32::from_bits(u32_at(b, i)))
                } else {
                    [0, 1, 2, 3].map(|i| half(u16_at(b, i)))
                };
                tracing::info!(format, x, y, ?texel, "target texel");
            }
        }
    }
    // R32_UINT targets hold packed light (the title reads them back as
    // R9G9B9E5): as floats their low, high and share above the lowest say
    // nothing. How many texels hold any bit, and the highest channel value
    // of the packed reading.
    if format == 42 {
        let (mut set, mut packed_high) = (0usize, 0f32);
        for y in 0..h {
            for x in 0..w {
                let v = u32_at(px(x, y, 4), 0);
                set += usize::from(v != 0);
                let scale = 2f32.powi((v >> 27) as i32 - 24);
                for k in 0..3 {
                    packed_high = packed_high.max((v >> (9 * k) & 0x1ff) as f32 * scale);
                }
            }
        }
        let nonzero_bits_percent = set as f32 * 100.0 / (w * h).max(1) as f32;
        tracing::info!(format, nonzero_bits_percent, packed_high, "target values as packed light");
        // The same words as plain numbers, by class. Tables of indices and
        // masks say nothing as floats or as packed light: in the title's
        // shadow-mask table 0 is a block in full shadow, a word up to 255
        // one value for the block, above that a block of the atlas, and all
        // ones a texel never written.
        let mut classes = [0usize; 6];
        let mut highest_below_ones = 0u32;
        for y in 0..h {
            for x in 0..w {
                let v = u32_at(px(x, y, 4), 0);
                classes[match v {
                    0 => 0,
                    1..=15 => 1,
                    16..=255 => 2,
                    256..=0x00ff_ffff => 3,
                    u32::MAX => 5,
                    _ => 4,
                }] += 1;
                if v != u32::MAX {
                    highest_below_ones = highest_below_ones.max(v);
                }
            }
        }
        tracing::info!(
            format,
            width = w,
            height = h,
            zero = classes[0],
            one_to_15 = classes[1],
            to_255 = classes[2],
            to_24_bits = classes[3],
            larger = classes[4],
            all_ones = classes[5],
            highest_below_ones,
            "target values as words"
        );
    }
    // Float colours (scene light) go through a cube root: scaled linearly,
    // a night scene under one lamp of 50 units came out all black.
    let curved = matches!(format, 1..=2 | 9..=10 | 26);
    for v in values {
        let c = v.map(|c| {
            let t = ((c - low) / range).clamp(0.0, 1.0);
            ((if curved { t.cbrt() } else { t }) * 255.0) as u8
        });
        out.extend([c[0], c[1], c[2], 255]);
    }
    Some(out)
}

/// Pixels per side of the grid [`probe`] reads.
const GRID: u32 = 4;
/// Bytes between the grid's pixels in the readback buffer (placement
/// alignment).
const SLOT: u64 = 512;

/// Records copies of a grid of pixels of `texture` (8-bit color, in the
/// copy-source state) into a readback buffer, to tell black frames.
pub(crate) fn probe(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    texture: &ID3D12Resource,
) -> Option<ID3D12Resource> {
    // SAFETY: a live resource.
    let d = unsafe { texture.GetDesc() };
    if !matches!(d.Format.0, 27..=29 | 87 | 90 | 91) {
        return None;
    }
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: SLOT * u64::from(GRID * GRID),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_READBACK,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: plain creation; an open list; locations naming live resources.
    unsafe {
        device
            .CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut buffer,
            )
            .ok()?;
        let buffer = buffer?;
        for i in 0..GRID * GRID {
            let (x, y) = (
                (2 * (i % GRID) + 1) * d.Width as u32 / (2 * GRID),
                (2 * (i / GRID) + 1) * d.Height / (2 * GRID),
            );
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&buffer),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: SLOT * u64::from(i),
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: d.Format,
                            Width: 1,
                            Height: 1,
                            Depth: 1,
                            RowPitch: 256,
                        },
                    },
                },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            let pixel = D3D12_BOX {
                left: x,
                top: y,
                front: 0,
                right: x + 1,
                bottom: y + 1,
                back: 1,
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, Some(&pixel));
        }
        Some(buffer)
    }
}

/// Whether every pixel [`probe`] read is (near) black.
pub(crate) fn black(buffer: &ID3D12Resource) -> bool {
    let mut data = std::ptr::null_mut();
    // SAFETY: the copies finished (every submission is waited for).
    unsafe {
        if buffer.Map(0, None, Some(&mut data)).is_err() {
            return false;
        }
        let bytes =
            std::slice::from_raw_parts(data.cast::<u8>(), (SLOT * u64::from(GRID * GRID)) as usize);
        let level = bytes
            .chunks(SLOT as usize)
            .flat_map(|pixel| pixel[..3].iter().copied())
            .max()
            .unwrap_or(0);
        buffer.Unmap(0, None);
        let mut levels = LEVELS.lock().unwrap_or_else(|e| e.into_inner());
        if levels.len() == 12 {
            levels.pop_front();
        }
        levels.push_back(level);
        level < 8
    }
}

/// The brightest probed channel of the last frames, oldest first: a fade
/// darkens over several, a glitch drops at once.
static LEVELS: std::sync::Mutex<std::collections::VecDeque<u8>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

pub(crate) fn recent_levels() -> Vec<u8> {
    let levels = LEVELS.lock().unwrap_or_else(|e| e.into_inner());
    levels.iter().copied().collect()
}


/// `VICTORY_TEXEL_TRACE=<x>,<y>,<w>,<h>` (target pixels): in the frames
/// [`listed`], before every draw into an R16G16B16A16_FLOAT target that
/// holds the box, the box is copied aside (in the draw's own list, the
/// target moved to a copy source and back); at the frame's present every
/// copy's NaN, infinite and huge (65,000 and up, the half-float limit is
/// 65,504) texels and its largest finite value go to
/// `frame-<n>-texels.txt` in the capture folder, per list in recording
/// order with the draw's pipeline. Dispatches and draws into other targets
/// are listed between them, not copied. Whatever made the box bad lies
/// between the last clean copy and the first bad one of that target.
fn trace_area() -> Option<[u32; 4]> {
    static AREA: std::sync::OnceLock<Option<[u32; 4]>> = std::sync::OnceLock::new();
    *AREA.get_or_init(|| {
        let v: Vec<u32> = std::env::var("VICTORY_TEXEL_TRACE")
            .ok()?
            .split(',')
            .filter_map(|n| n.trim().parse().ok())
            .collect();
        let a: [u32; 4] = v.try_into().ok()?;
        (a[2] > 0 && a[3] > 0).then_some(a)
    })
}

struct TexelSample {
    list: usize,
    what: String,
    target: usize,
    at: Option<u64>,
    /// The target's format: R16G16B16A16_FLOAT, or 8-bit RGBA (27-32).
    format: u32,
}

struct TexelFrame {
    frame: u64,
    buffer: Option<ID3D12Resource>,
    next: u64,
    samples: Vec<TexelSample>,
}

static TEXEL_FRAMES: std::sync::Mutex<Vec<TexelFrame>> = std::sync::Mutex::new(Vec::new());
/// Bytes of read-back memory a frame's copies may take.
const TEXEL_BYTES: u64 = 96 << 20;

fn texel_pitch(w: u32) -> u64 {
    (u64::from(w) * 8).next_multiple_of(256)
}

fn readback_buffer(device: &ID3D12Device, bytes: u64) -> Option<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: plain creation.
    unsafe {
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut buffer)
            .ok()?;
    }
    buffer
}

/// Before a draw (`targets`: the title's render targets; empty for a
/// dispatch): see [`trace_area`].
pub(crate) fn trace_texels(list: &crate::host::HostList, targets: &[usize], what: impl FnOnce() -> String) {
    let Some([x, y, w, h]) = trace_area() else { return };
    let frame = crate::queue::presented() + 1;
    if !listed(frame) {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let what = what();
    let pitch = texel_pitch(w);
    let bytes = (pitch * u64::from(h)).next_multiple_of(512);
    let me = std::ptr::from_ref(list) as usize;
    let mut frames = TEXEL_FRAMES.lock().unwrap_or_else(|e| e.into_inner());
    let i = match frames.iter().position(|f| f.frame == frame) {
        Some(i) => i,
        None => {
            frames.push(TexelFrame { frame, buffer: None, next: 0, samples: Vec::new() });
            frames.len() - 1
        }
    };
    let f = &mut frames[i];
    let mut sampled = false;
    for &t in targets {
        let Some(copy) = crate::resource::host_copy(t as crate::object::This) else { continue };
        // SAFETY: a live resource.
        let d = unsafe { copy.texture.GetDesc() };
        // 8-bit RGBA targets too, the first of a draw only (the albedo of
        // the title's G-buffer: which draw paints the skin's decorations).
        let eight = matches!(d.Format.0, 27..=32) && targets.first() == Some(&t);
        if (d.Format != DXGI_FORMAT_R16G16B16A16_FLOAT && !eight)
            || d.Width < u64::from(x + w)
            || d.Height < y + h
            || d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        {
            continue;
        }
        if f.buffer.is_none() {
            f.buffer = readback_buffer(&host.device, TEXEL_BYTES);
        }
        let Some(buffer) = f.buffer.clone() else { break };
        if f.next + bytes > TEXEL_BYTES {
            f.samples.push(TexelSample { list: me, what: format!("{what} (no room)"), target: t, at: None, format: d.Format.0 as u32 });
            continue;
        }
        let at = f.next;
        f.next += bytes;
        const COPY: u32 = D3D12_RESOURCE_STATE_COPY_SOURCE.0 as u32;
        let moved = list.transition(t as crate::object::This, COPY);
        // SAFETY: an open list; live textures; the box lies inside the
        // texture and the slot inside the buffer.
        unsafe {
            if let Some((texture, before)) = moved {
                list.list.ResourceBarrier(&[crate::host::transition(
                    texture,
                    D3D12_RESOURCE_STATES(before as i32),
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
            }
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&buffer),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: at,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: d.Format,
                            Width: w,
                            Height: h,
                            Depth: 1,
                            RowPitch: pitch as u32,
                        },
                    },
                },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&copy.texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let area = D3D12_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
            list.list.CopyTextureRegion(&to, 0, 0, 0, &from, Some(&area));
            if let Some((_, before)) = moved
                && let Some((texture, now)) = list.transition(t as crate::object::This, before)
            {
                list.list.ResourceBarrier(&[crate::host::transition(
                    texture,
                    D3D12_RESOURCE_STATES(now as i32),
                    D3D12_RESOURCE_STATES(before as i32),
                )]);
            }
        }
        f.samples.push(TexelSample { list: me, what: what.clone(), target: t, at: Some(at), format: d.Format.0 as u32 });
        sampled = true;
    }
    if !sampled {
        f.samples.push(TexelSample { list: me, what, target: 0, at: None, format: 0 });
    }
}

/// At the present of `frame`, after every submission: the copies of
/// [`trace_texels`] written out.
fn texel_report(frame: u64) {
    use std::io::Write;
    let Some([x, y, w, h]) = trace_area() else { return };
    let taken = {
        let mut frames = TEXEL_FRAMES.lock().unwrap_or_else(|e| e.into_inner());
        let Some(i) = frames.iter().position(|f| f.frame == frame) else { return };
        frames.remove(i)
    };
    let Some(folder) = folder() else { return };
    let Ok(mut out) = std::fs::File::create(folder.join(format!("frame-{frame}-texels.txt"))) else { return };
    let _ = writeln!(out, "box {x},{y} {w}x{h}; per sample: list, target, nan, inf, huge (>= 65000), largest finite, what");
    let pitch = texel_pitch(w) as usize;
    let mut data = std::ptr::null_mut();
    let mapped = taken.buffer.as_ref().is_some_and(|b| {
        // SAFETY: the frame's lists have run (every submission was waited for).
        unsafe { b.Map(0, None, Some(&mut data)) }.is_ok()
    });
    let (mut sampled, mut bad) = (0, 0);
    for (n, s) in taken.samples.iter().enumerate() {
        let Some(at) = s.at.filter(|_| mapped) else {
            let _ = writeln!(out, "{n} list {:#x} -  {}", s.list, s.what);
            continue;
        };
        if matches!(s.format, 27..=32) {
            // The box's average colour before the draw: the draw after
            // which it changes painted it.
            let mut sum = [0u64; 3];
            for row in 0..h as usize {
                // SAFETY: the slot's rows lie inside the mapped buffer.
                let line = unsafe { std::slice::from_raw_parts(data.cast::<u8>().add(at as usize + row * pitch), w as usize * 4) };
                for texel in line.chunks_exact(4) {
                    for k in 0..3 {
                        sum[k] += u64::from(texel[k]);
                    }
                }
            }
            let n_texels = u64::from(w * h).max(1);
            let avg = sum.map(|c| c / n_texels);
            sampled += 1;
            let _ = writeln!(out, "{n} list {:#x} target {:#x} f{} rgb {avg:?} {}", s.list, s.target, s.format, s.what);
            continue;
        }
        let (mut nan, mut inf, mut huge, mut most, mut sum) = (0u32, 0u32, 0u32, 0f32, 0f64);
        for row in 0..h as usize {
            // SAFETY: the slot's rows lie inside the mapped buffer.
            let line = unsafe { std::slice::from_raw_parts(data.cast::<u8>().add(at as usize + row * pitch), w as usize * 8) };
            for texel in line.chunks_exact(8) {
                let c: Vec<f32> = (0..3).map(|k| half(u16::from_le_bytes([texel[2 * k], texel[2 * k + 1]]))).collect();
                if c.iter().any(|v| v.is_nan()) {
                    nan += 1;
                } else if c.iter().any(|v| v.is_infinite()) {
                    inf += 1;
                } else {
                    let m = c.iter().fold(0f32, |a, v| a.max(*v));
                    if m >= 65000.0 {
                        huge += 1;
                    }
                    most = most.max(m);
                    sum += c.iter().map(|v| f64::from(*v)).sum::<f64>();
                }
            }
        }
        sampled += 1;
        if nan + inf + huge > 0 {
            bad += 1;
        }
        let _ = writeln!(out, "{n} list {:#x} target {:#x} nan {nan} inf {inf} huge {huge} max {most} {} sum {sum:.3}", s.list, s.target, s.what);
    }
    if mapped && let Some(b) = taken.buffer.as_ref() {
        // SAFETY: mapped above.
        unsafe { b.Unmap(0, None) };
    }
    tracing::info!(frame, samples = taken.samples.len(), sampled, bad, "texel trace written");
}

#[cfg(test)]
mod tests {
    #[test]
    fn half_classifies_special_and_finite_values() {
        use super::half;

        assert!(half(0x7c01).is_nan());
        assert!(half(0xfe00).is_nan());
        assert_eq!(half(0x7c00), f32::INFINITY);
        assert_eq!(half(0xfc00), f32::NEG_INFINITY);
        assert_eq!(half(0x0000).to_bits(), 0.0f32.to_bits());
        assert_eq!(half(0x8000).to_bits(), (-0.0f32).to_bits());
        assert_eq!(half(0x0001), 2f32.powi(-24));
        assert_eq!(half(0xbe00), -1.5);
    }

    #[test]
    fn packed_float_classifies_special_and_finite_values() {
        use super::small_float;

        for mantissa_bits in [5, 6] {
            let special = 31 << mantissa_bits;
            assert!(small_float(special | 1, mantissa_bits).is_nan());
            assert!(small_float(special | (1 << (mantissa_bits - 1)), mantissa_bits).is_nan());
            assert_eq!(small_float(special, mantissa_bits), f32::INFINITY);
            assert_eq!(small_float(0, mantissa_bits).to_bits(), 0.0f32.to_bits());
            assert_eq!(small_float(1, mantissa_bits), 2f32.powi(-14 - mantissa_bits as i32));
            assert_eq!(small_float(15 << mantissa_bits, mantissa_bits), 1.0);
        }
    }

    #[test]
    fn hdr_targets_render_nan_and_infinity_as_distinct_channel_values() {
        // R16G16B16A16_FLOAT: [NaN, +Inf, NaN], [1, 0.5, 0].
        let half = [0x7c01u16, 0x7c00, 0xfe00, 0, 0x3c00, 0x3800, 0, 0];
        let half: Vec<_> = half.into_iter().flat_map(u16::to_le_bytes).collect();
        // R11G11B10_FLOAT: the same values with 6-bit and 5-bit mantissas.
        let packed = [
            0x7c1u32 | (0x7c0 << 11) | (0x3e1 << 22),
            0x3c0 | (0x380 << 11),
        ];
        let packed: Vec<_> = packed.into_iter().flat_map(u32::to_le_bytes).collect();
        let expected = [0, 255, 0, 255, 255, 127, 0, 255];
        for (format, row) in [(10, half), (26, packed)] {
            assert_eq!(
                super::to_rgba(format, 2, 1, row.len(), &row).as_deref(),
                Some(&expected[..]),
                "format {format}"
            );
        }
    }

    #[test]
    fn crc_matches_the_png_check_value() {
        assert_eq!(super::crc32(b"IEND"), 0xae42_6082);
    }

    #[test]
    fn packed_bgr_targets_preserve_color_and_skip_row_padding() {
        // Each 2x2 target has red, green, blue and a mixed color. The first
        // row has a padding word, and alpha bits do not affect the RGB dump.
        for (format, words, mixed) in [
            (85, [0xf800u16, 0x07e0, 0x001f, 0x8408], [132, 130, 66, 255]),
            (86, [0x7c00, 0x03e0, 0x801f, 0xc208], [132, 132, 66, 255]),
            (115, [0x0f00, 0x00f0, 0xf00f, 0xf841], [136, 68, 17, 255]),
        ] {
            let [red, green, blue, blend] = words;
            let rows = [red, green, 0xcafe, blue, blend]
                .map(u16::to_le_bytes)
                .concat();
            let expected = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], mixed].concat();
            assert_eq!(
                super::to_rgba(format, 2, 2, 6, &rows),
                Some(expected),
                "format {format}"
            );
        }
    }

    /// R16G16B16A16_UNORM is integers, not half floats; 89 is 10:10:10:2,
    /// not B8G8R8A8.
    #[test]
    fn unorm16_and_xr_bias_targets_decode_as_their_formats() {
        // Red 0x8000 (a half-float -0), green 0x4000, blue 0.
        let unorm16 = [0x00, 0x80, 0x00, 0x40, 0, 0, 0xff, 0xff];
        assert_eq!(super::to_rgba(11, 1, 1, 8, &unorm16), Some(vec![255, 127, 0, 255]));
        // Red 0x3ff, green 0x1ff, blue 0, alpha 3.
        let xr = (0x3ffu32 | 0x1ff << 10 | 3 << 30).to_le_bytes();
        assert_eq!(super::to_rgba(89, 1, 1, 4, &xr), Some(vec![255, 127, 0, 255]));
        // B8G8R8A8 still swaps to RGBA.
        assert_eq!(super::to_rgba(87, 1, 1, 4, &[1, 2, 3, 4]), Some(vec![3, 2, 1, 255]));
    }
}
