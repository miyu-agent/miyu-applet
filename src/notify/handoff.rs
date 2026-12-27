//! 把一条通知交给在跑的托盘：放进托盘自己目录的 `notes/<纳秒>-<进程号>.json`，托盘盯着那个目录，取走一条弹一条。
//!
//! 谁拿到一条由系统的文件锁定（[`Guard`]，`notes/lock`）：托盘取走（[`take`]）、那一头到点了拿回（[`hand`]）都在排他锁里做，锁里看到
//! 文件还在的就是自己的，删掉再放锁。不照「删得掉、改得了名的算拿到」：macOS 26.6（APFS）上实测，同一个文件一边删、一边改名，两边
//! 都可能返回成功，一条弹了两遍。
//!
//! 那一头拿不到锁（托盘拿着不放：正在取，或者卡死在里面了）时不自己弹，留一个 `<同名>.keep` 说「归托盘了，多晚都弹」，当交出去了：
//! 分不清托盘会不会接着弹，自己弹可能弹两遍，当没弹成终端界面也会另弹一遍；代价是托盘卡多久就晚弹多久，它退了的由下一个托盘弹。
//!
//! 超过 [`STALE`]、没有 `.keep` 的是没人管的旧文件，删掉、不补弹：托盘起来时扫的和平时扫的是同一趟，刚放进来、那一头还在等的，托盘
//! 起来时照样取。

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use super::message::LIMIT;
use super::{Message, complain};
use crate::{folder, instance, log};

/// 等托盘取走最多多久（约定是最多 2 秒）。终端界面一共只等 5 秒，最慢的一路是：等托盘取 1 秒、等锁 0.3 秒
/// （[`LOCK_WAIT`]）、自己弹等系统里看到 2.5 秒（`waiting::CONFIRM`），加起来 3.8 秒，留 1.2 秒起进程。
pub const WAIT: Duration = Duration::from_millis(1000);

/// 多久看一次取走了没有。
const POLL: Duration = Duration::from_millis(10);

/// 等锁最多多久、多久试一次。锁里只是看一眼、读、删，平时一眨眼就放。
pub const LOCK_WAIT: Duration = Duration::from_millis(300);
const LOCK_POLL: Duration = Duration::from_millis(2);

/// 托盘拿不到锁的，隔多久再扫、最多再扫几回；还不行的等下一次变动。
const AGAIN_IN: Duration = Duration::from_secs(1);
const AGAIN: u32 = 10;

/// 比这旧的不弹了（照名字里放进来的时刻）：那一头最多等 1.3 秒，早就不等了。终端界面等 5 秒就改用
/// 别的办法弹，它从起 `--notify` 算起，这里从放文件算起：`--notify` 起得慢、过了 2 秒才放文件的，仍可能弹两遍，少见。
pub const STALE: Duration = Duration::from_secs(3);

/// 写了一半的（`.tmp`）、多出来的 `.keep` 放到这么旧才删：放的那一头一定不在了，不会正好在改它的名字。
const LEFTOVER: Duration = Duration::from_secs(10 * 60);

/// 锁文件的名字。一直留着：删了再建的是另一个文件，锁就管不住了。
const LOCK: &str = "lock";

/// 拿着 `notes/` 的锁，丢掉就放。
struct Guard(File);

impl Guard {
    /// 等到锁，最多等 `wait`；等不到的交回 `None`。
    fn take(dir: &Path, wait: Duration) -> io::Result<Option<Self>> {
        Self::lock(open_lock(dir)?, wait)
    }

    fn lock(file: File, wait: Duration) -> io::Result<Option<Self>> {
        let started = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(Self(file))),
                Err(TryLockError::WouldBlock) if started.elapsed() < wait => {
                    std::thread::sleep(LOCK_POLL);
                }
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
    }
}

impl Drop for Guard {
    /// 明着放：别的线程正好在起子进程时，那一头也短短地带着这个文件，光关掉放不了锁。
    fn drop(&mut self) {
        if let Err(error) = self.0.unlock() {
            log::now_and_then("notes unlock", &format!("unlocking notes: {error}"));
        }
    }
}

fn open_lock(dir: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    private_mode(&mut options);
    options.open(dir.join(LOCK))
}

/// 「归托盘了，多晚都弹」的那个文件。
fn keep(note: &Path) -> PathBuf {
    note.with_extension("keep")
}

/// 放通知的目录。
fn notes(own: &Path) -> PathBuf {
    own.join("notes")
}

/// 有托盘在跑、`wait` 之内取走了的交回真；没有托盘、交不了、没人取的交回假，由调用的自己弹。
pub fn to_tray(own: &Path, key: &str, message: &Message, wait: Duration) -> bool {
    let taken = match instance::is_running(own, key) {
        Ok(false) => return false,
        Ok(true) => hand(&notes(own), message, wait),
        Err(error) => Err(error),
    };
    taken.unwrap_or_else(|error| {
        complain(&format!("could not hand over to the running tray: {error}"));
        false
    })
}

/// 放进去、等人取走，交回归不归托盘。没人取的拿回来，交回假；写出来比上限大的（补上省略的几项会变长）托盘不收，不放，也交回假。
fn hand(dir: &Path, message: &Message, wait: Duration) -> io::Result<bool> {
    let text = message.to_json();
    if text.len() as u64 > LIMIT {
        return Ok(false);
    }
    folder::private(dir)?;
    // 先开好锁文件：开不了的什么都还没放，直接自己弹。
    let lock = open_lock(dir)?;
    let name = format!("{}-{}", nanos(SystemTime::now()), std::process::id());
    let note = dir.join(format!("{name}.json"));
    let temporary = dir.join(format!("{name}.tmp"));
    write_private(&temporary, text.as_bytes())
        .and_then(|()| std::fs::rename(&temporary, &note))
        .inspect_err(|_| remove(&temporary))?;
    let started = Instant::now();
    while !is_gone(&note) {
        let left = wait.saturating_sub(started.elapsed());
        if left.is_zero() {
            return take_back(lock, &note);
        }
        std::thread::sleep(POLL.min(left));
    }
    Ok(true)
}

/// 到点了：锁里看到还在的拿回来，交回假。拿不到锁的留给托盘（见上面模块的说明），交回真。
fn take_back(lock: File, note: &Path) -> io::Result<bool> {
    let held = Guard::lock(lock, LOCK_WAIT).unwrap_or_else(|error| {
        complain(&format!("could not lock notes: {error}"));
        None
    });
    if is_gone(note) {
        return Ok(true);
    }
    if held.is_some() {
        // 删不掉的托盘也删不掉、不会弹，照样自己弹。
        return forget(note).map(|()| false);
    }
    if let Err(error) = write_private(&keep(note), b"") {
        complain(&format!(
            "the tray may drop this one if it stays busy: {error}"
        ));
    }
    Ok(true)
}

/// 新建一个只给自己读写的文件。
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    private_mode(&mut options);
    options.open(path)?.write_all(bytes)
}

#[cfg(unix)]
fn private_mode(options: &mut OpenOptions) {
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600);
}

#[cfg(not(unix))]
fn private_mode(_: &mut OpenOptions) {}

/// 不在了没有。看不了的当还在：到点了拿不拿得回来再说。
fn is_gone(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

/// 删掉，已经没了的也算。
fn forget(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// 删掉自己写了一半的；删不掉的留给托盘当旧文件清。
fn remove(path: &Path) {
    if let Err(error) = forget(path) {
        complain(&format!("leftover {}: {error}", path.display()));
    }
}

fn nanos(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

/// 托盘：盯着 `own` 的 `notes/`，来一条叫一次 `found`（在自己的线程里）；起来时先扫一遍（旧的清掉）。交回的盯着的东西要一直拿着。
///
/// # Errors
/// 建不了目录、起不了线程、盯不了。
pub fn listen(
    own: &Path,
    found: impl Fn(Message) + Send + 'static,
) -> notify::Result<RecommendedWatcher> {
    let dir = notes(own);
    folder::private(&dir).map_err(notify::Error::io)?;
    let (wake, woken) = mpsc::channel();
    let start = wake.clone();
    // 系统会把几下并成一下报：不看是哪个文件，每次把目录整个扫一遍，连着来的不丢。
    let mut watcher =
        notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
            Ok(event) if instance::written(&event.kind) => nudge(&wake),
            Ok(_) => {}
            Err(error) => log::now_and_then("notes watch", &format!("watching notes: {error}")),
        })?;
    watcher.watch(&dir, RecursiveMode::NonRecursive)?;
    // 等锁、读文件都在这个线程里，不挡界面线程。盯着的丢掉了它就走。
    std::thread::Builder::new()
        .name("notes".into())
        .spawn(move || {
            while woken.recv().is_ok() {
                // 攒着的几下一趟扫完。
                woken.try_iter().for_each(drop);
                sweep(&dir, &found);
            }
        })
        .map_err(notify::Error::io)?;
    nudge(&start);
    Ok(watcher)
}

fn nudge(wake: &mpsc::Sender<()>) {
    if wake.send(()).is_err() {
        log::now_and_then("notes gone", "nobody takes notes any more");
    }
}

/// 扫一趟；锁被别人占着、没扫完的过一会儿再扫。
fn sweep(dir: &Path, found: &impl Fn(Message)) {
    for _ in 0..AGAIN {
        if scan(dir, SystemTime::now(), found) {
            return;
        }
        std::thread::sleep(AGAIN_IN);
    }
    log::now_and_then("notes busy", "notes stay locked, left for the next change");
}

/// 取走目录里的每一条，照先后，取一条叫一次 `found`（已经放了锁）；旧的、坏的删掉，坏的记一行。拿不到锁的停下，交回假。
fn scan(dir: &Path, now: SystemTime, found: impl Fn(Message)) -> bool {
    let names = std::fs::read_dir(dir).and_then(|entries| {
        entries
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<io::Result<Vec<_>>>()
    });
    let mut paths = match names {
        Ok(paths) => paths,
        Err(error) => {
            log::now_and_then("notes read", &format!("reading {}: {error}", dir.display()));
            return true;
        }
    };
    // 名字开头是同样长的纳秒，照名字排就是照先后。
    paths.sort();
    for path in paths {
        if path.file_name().is_some_and(|name| name == LOCK) {
            continue;
        }
        let held = match Guard::take(dir, LOCK_WAIT) {
            Ok(Some(held)) => held,
            Ok(None) => return false,
            Err(error) => {
                log::now_and_then("notes lock", &format!("locking notes: {error}"));
                return false;
            }
        };
        let taken = take(&path, now);
        drop(held);
        if let Some(message) = taken {
            found(message);
        }
    }
    true
}

/// 取走一条，要拿着锁调：还在的才算取到，读完就删。不是通知的（`.tmp`、`.keep`）放旧了才删。
fn take(path: &Path, now: SystemTime) -> Option<Message> {
    if is_gone(path) {
        // 刚被那一头拿回去了，由它弹。
        return None;
    }
    let keep = keep(path);
    let read = if path.extension().is_none_or(|ext| ext != "json") {
        let owned = !is_gone(&path.with_extension("json"));
        if owned || !is_leftover(path, now) {
            return None;
        }
        None
    } else if is_stale_name(path, now) && is_gone(&keep) {
        None
    } else {
        Some(read_note(path))
    };
    if let Err(error) = forget(path) {
        // 删不掉的不弹：不然每扫一趟弹一遍。
        log::now_and_then(
            "notes remove",
            &format!("could not remove {}: {error}", path.display()),
        );
        return None;
    }
    if let Err(error) = forget(&keep) {
        log::now_and_then(
            "notes keep",
            &format!("leftover {}: {error}", keep.display()),
        );
    }
    match read {
        Some(Ok(message)) => Some(message),
        Some(Err(why)) => {
            log::now_and_then("notes bad", &format!("bad note removed: {why}"));
            None
        }
        None => {
            log::now_and_then("notes old", "old note removed, not shown");
            None
        }
    }
}

/// 名字里的时刻离现在太远（钟往回拨过的也算）。名字认不出时刻的不算旧，照坏的办。
fn is_stale_name(path: &Path, now: SystemTime) -> bool {
    written_at(path).is_some_and(|at| at.abs_diff(nanos(now)) > STALE.as_nanos())
}

/// 名字里的时刻：`<纳秒>-<进程号>.json`。
fn written_at(path: &Path) -> Option<u128> {
    let (at, pid) = path.file_stem()?.to_str()?.split_once('-')?;
    pid.parse::<u32>().ok()?;
    at.parse().ok()
}

fn is_leftover(path: &Path, now: SystemTime) -> bool {
    std::fs::symlink_metadata(path)
        .and_then(|meta| meta.modified())
        .is_ok_and(|at| nanos(at).abs_diff(nanos(now)) > LEFTOVER.as_nanos())
}

/// 读一条。只读普通文件，不跟着符号链接走；太大的不读完。
fn read_note(path: &Path) -> Result<Message, String> {
    let error = |error: io::Error| error.to_string();
    if written_at(path).is_none() {
        return Err("not a name of ours".to_owned());
    }
    if !std::fs::symlink_metadata(path).map_err(error)?.is_file() {
        return Err("not a regular file".to_owned());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(error)?;
    Message::parse(&bytes)
}

#[cfg(test)]
mod tests;
