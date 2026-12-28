//! 终端界面交来的一条通知：`{"v":1,"title","body","image","activate","tag"}`。标准输入上、交接的文件里是同一份，两边都照 [`Message::parse`] 查。

use std::io::Read;
use std::path::PathBuf;

use serde_json::{Value, json};

/// 一条最多多大（64 KiB）。
pub const LIMIT: u64 = 64 * 1024;

/// 标题、正文最多多长，照 UTF-16 算（NSString 的长度，表情算两个），多的截掉、末尾加「…」。2026-12-28 在 macOS 26.6 上量到：标题
/// 超过中文 121 字，正文超过中文 1005 字、英文 947 字、表情 512 个，系统存的就和送去的不一样了；离得远一点，通知本来也只显示几行。
const TITLE: usize = 80;
const BODY: usize = 400;

/// 认得的版本。
const VERSION: u64 = 1;

/// 一条通知。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub title: String,
    pub body: String,
    /// 图的绝对路径；写的不是绝对路径的当没有，照样弹。
    pub image: Option<PathBuf>,
    /// 点了切回哪个应用（`com.apple.Terminal`）；写法不对的当没有。
    pub activate: Option<String>,
    /// 只用在日志里认是哪一条，控制字符去掉了。
    pub tag: String,
}

impl Message {
    /// 从 `input` 读到头，认出一条。
    ///
    /// # Errors
    /// 读不了、太大、写得不对。
    pub fn read(input: impl Read) -> Result<Self, String> {
        let mut bytes = Vec::new();
        input
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("could not read the notification: {error}"))?;
        Self::parse(&bytes)
    }

    /// 认出一条。
    ///
    /// # Errors
    /// 太大、不是 JSON、版本不认得、没有标题、正文不是字。
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > LIMIT {
            return Err(format!("the notification is larger than {LIMIT} bytes"));
        }
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|error| format!("the notification is not JSON: {error}"))?;
        if value.get("v").and_then(Value::as_u64) != Some(VERSION) {
            return Err(format!("the notification is not version {VERSION}"));
        }
        let title = tidy(&words(&value, "title")?, TITLE);
        if title.is_empty() {
            return Err("the notification has no title".to_owned());
        }
        Ok(Self {
            title,
            body: tidy(&words(&value, "body")?, BODY),
            image: value
                .get("image")
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute()),
            activate: value
                .get("activate")
                .and_then(Value::as_str)
                .filter(|id| is_app_id(id))
                .map(str::to_owned),
            tag: words(&value, "tag")?
                .chars()
                .filter(|c| !c.is_control())
                .collect(),
        })
    }

    /// 写成交接的那一份。
    pub fn to_json(&self) -> String {
        json!({
            "v": VERSION,
            "title": self.title,
            "body": self.body,
            "image": self.image.as_ref().and_then(|path| path.to_str()),
            "activate": self.activate,
            "tag": self.tag,
        })
        .to_string()
    }
}

/// 一项字：没写的、`null` 是空的，不是字的不认。
fn words(value: &Value, name: &str) -> Result<String, String> {
    match value.get(name) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(format!("\"{name}\" of the notification is not text")),
    }
}

/// 收拾成系统会原样存的：去掉控制字符（换行、制表照留）、首尾的空白，长过 `limit` 的截短。
fn tidy(text: &str, limit: usize) -> String {
    let text: String = text
        .chars()
        .filter(|c| !c.is_control() || c.is_whitespace())
        .collect();
    let text = text.trim();
    if text.encode_utf16().count() <= limit {
        return text.to_owned();
    }
    // 留一个给「…」。
    let mut room = limit.saturating_sub(1);
    let kept: String = text
        .chars()
        .take_while(|c| {
            let fits = c.len_utf16() <= room;
            room = room.saturating_sub(c.len_utf16());
            fits
        })
        .collect();
    // 截在空白、连字符号（几个表情拼成一个用的）后面的，不留它。
    let kept = kept.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{200d}');
    format!("{kept}…")
}

/// 应用编号的写法：只许字母、数字、点、横线。
fn is_app_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

#[cfg(test)]
mod tests;
