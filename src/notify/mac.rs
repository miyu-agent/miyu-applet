//! macOS 上自己弹一条、等人点。没有事件循环、不起托盘：库在主线程上等的时候自己转主线程的运行循环（mac-notification-sys 0.6.16 的
//! `sendNotification`：`[NSThread isMainThread]` 的那一支），系统说「弹了」「点了」、库看通知还在不在的定时器都从那里来，所以 [`show`]
//! 只能在主线程上调。2026-12-28 在 macOS 26.6 上实测过：点横幅切得回终端。
//!
//! 库（notify-rust 的 `wait_for_response`）发出去以后等到人点了才回来，不说弹出来了没有；不等的那一种（放下 handle）又把点击丢了。
//! 所以另起一个线程问通知中心现在有哪几条，多出来的、标题正文对得上的（`waiting::same`）就是这一条；到点了还对不上、但多出来了一条的也算（`waiting::confirm`）。到点了也由它退：库停不下来。
//!
//! 只能用旧接口（NSUserNotificationCenter），新的 UserNotifications 框架一下都不能碰，连问一句让不让弹也不行：2026-12-28 在
//! macOS 26.6 上实测，应用用新接口问过一次授权、得到允许以后，系统就把这个应用编号记成新接口的，此后它用旧接口发的全部被拒，换了进程、
//! 不再碰新接口也一样（系统日志：“You can't mix modern clients with legacy clients.”），托盘自己的通知也跟着全部失效。
//! `notify::tests::the_new_notification_interface_is_never_touched` 守着这一条。

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use notify_rust::{CloseReason, Notification, NotificationResponse};
use objc2_foundation::{
    NSArray, NSBundle, NSObjectNSKeyValueCoding, NSUserNotification, NSUserNotificationCenter,
    ns_string,
};

use super::receipt::Receipt;
use super::waiting::{Answer, CONFIRM, KEEP, Seen, confirm, retire, same, settle};
use super::{Message, activate, complain};
use crate::text::{Text, key};
use crate::toast::APP_ID;

/// 是不是从 `Miyu.app` 里跑的：不是的弹了也不算在 Miyu 名下。要在 [`show`] 之前问：那里认应用身份以后，编号读出来就是认的那个了。
pub fn in_app() -> bool {
    NSBundle::mainBundle()
        .bundleIdentifier()
        .is_some_and(|id| id.to_string() == APP_ID)
}

/// 弹一条，等到人点了、关了才回来；到 [`KEEP`] 还没人理的整个进程退 0。
///
/// # Errors
/// 系统不认 Miyu.app、没弹出来。
pub fn show(message: &Message, receipt: &Arc<Receipt>) -> Result<(), String> {
    // 不认的话库会改用「终端」的名义发，不如说没成，让终端界面走它自己的老路。
    notify_rust::set_application(APP_ID)
        .map_err(|error| format!("could not send as {APP_ID}: {error}"))?;
    let before: HashSet<String> = delivered().into_iter().map(|one| one.id).collect();
    let (watched, title, body) = (
        Arc::clone(receipt),
        message.title.clone(),
        message.body.clone(),
    );
    let answered = Arc::new(AtomicBool::new(false));
    let heard = Arc::clone(&answered);
    std::thread::Builder::new()
        .name("notify-watch".into())
        .spawn(move || {
            let look = || {
                let mut seen = Seen::Nothing;
                for one in delivered() {
                    if before.contains(&one.id) {
                        continue;
                    }
                    if same(&title, &one.title) && same(&body, &one.body) {
                        return Seen::Ours;
                    }
                    seen = Seen::Other;
                }
                seen
            };
            if !confirm(&watched, look, CONFIRM) {
                complain(NOT_SHOWN);
                std::process::exit(1);
            }
            retire(|| heard.load(Ordering::SeqCst), KEEP, FINISH);
            std::process::exit(0);
        })
        .map_err(|error| format!("could not watch the notification: {error}"))?;

    let mut notification = Notification::new();
    // 带一个按钮库才等人点（同 `toast`）。
    notification
        .summary(&message.title)
        .body(&message.body)
        .action("default", Text::system().get(key::NOTIFY_OPEN));
    if let Some(image) = message.image.as_deref().and_then(std::path::Path::to_str) {
        notification.image_path(image);
    }
    let mut answer = Answer::Gone;
    let waited = notification.show().and_then(|handle| {
        handle.wait_for_response(|response: &NotificationResponse| {
            answered.store(true, Ordering::SeqCst);
            answer = match response {
                NotificationResponse::Default | NotificationResponse::Action(_) => Answer::Clicked,
                NotificationResponse::Closed(CloseReason::Expired) => Answer::Gone,
                NotificationResponse::Closed(_) | NotificationResponse::Reply(_) => Answer::Closed,
            };
        })
    });
    if let Err(error) = waited {
        return Err(format!("{NOT_SHOWN}: {error}"));
    }
    let click = || {
        if let Err(why) = activate(message.activate.as_deref()) {
            complain(&why);
        }
    };
    match settle(receipt, answer, click) {
        true => {
            std::thread::sleep(LINGER);
            Ok(())
        }
        false => Err(NOT_SHOWN.to_owned()),
    }
}

/// 点了、关了以后再留多久才退。2026-12-28 在 macOS 26.6 上实测：没有托盘时点了通知，切回终端后立刻退的，约 3 秒后系统（usernoted，
/// 日志 “Checking … for launch of”）又把 Miyu.app 整个启动一遍，真的 Miyu 会打开浏览器首页；留 8 秒再退，没有再另起。关掉的照同样的
/// 道理一起留，不分两种。这时 [`KEEP`] 正好到点的也不提前退（`waiting::retire`）。
const LINGER: Duration = Duration::from_secs(8);

/// 到点时已经有了回应的，最多再等多久让主线程自己走完：切回终端加 [`LINGER`] 用不了这么久，过了是卡住了。
const FINISH: Duration = Duration::from_secs(30);

/// 没弹成时说的。
const NOT_SHOWN: &str = "the system did not show the notification";

/// 通知中心里的一条。
struct Delivered {
    id: String,
    title: String,
    body: String,
}

/// 通知中心里现在有哪几条 Miyu 的。在后台线程上问：mac-notification-sys 0.6.16 自己也这么问，它的注释说这个通知中心是线程安全的。
///
/// 照名字取（`valueForKey`），不调 `deliveredNotifications()`：一条都没有时系统可能交回空指针，那个接口当场崩（2026-12-28 在
/// macOS 26.6 上，刚允许通知、通知中心里还没有这个应用的通知时碰到）。
fn delivered() -> Vec<Delivered> {
    let center = NSUserNotificationCenter::defaultUserNotificationCenter();
    let Some(all) = center
        .valueForKey(ns_string!("deliveredNotifications"))
        .and_then(|all| all.downcast::<NSArray>().ok())
    else {
        return Vec::new();
    };
    all.iter()
        .filter_map(|one| one.downcast::<NSUserNotification>().ok())
        .map(|one| Delivered {
            id: words(one.identifier()),
            title: words(one.title()),
            body: words(one.informativeText()),
        })
        .collect()
}

fn words(text: Option<impl ToString>) -> String {
    text.map(|text| text.to_string()).unwrap_or_default()
}
