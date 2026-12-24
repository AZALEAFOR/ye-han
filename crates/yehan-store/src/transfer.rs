//! The file that takes the accounts to another computer: names, notes, pictures and their
//! order, as JSON. Sign-ins are not part of it; they only work on the computer where they
//! were made.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use yehan_core::contract::{Millis, ProfileInput};

use crate::{Result, StoreError};

const FORMAT: &str = "yehan-accounts";
/// Raise it when an older 夜函 would misread the file. New optional fields need no raise.
const VERSION: u64 = 1;

/// One account of the file. The position in the list is its place in the order.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Account {
    #[serde(flatten)]
    pub input: ProfileInput,
    /// Background picture.
    #[serde(default)]
    pub card: Option<String>,
    /// Which part of a wide one is seen, in percent from the left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_position: Option<u8>,
}

pub(crate) fn write(accounts: &[Account], now: Millis) -> Result<String> {
    let file = serde_json::json!({
        "format": FORMAT,
        "version": VERSION,
        "exported_at": now,
        "accounts": accounts,
    });
    serde_json::to_string_pretty(&file).map_err(|e| StoreError::Db(e.to_string()))
}

/// The accounts of a file and how many of its entries this build cannot read.
pub(crate) fn read(text: &str) -> Result<(Vec<Account>, usize)> {
    let foreign = || StoreError::Invalid("这不是夜函导出的账号文件，或者文件已经损坏。".into());
    // Editors like to put a byte order mark in front.
    let text = text.trim_start_matches('\u{feff}');
    let mut file: Value = serde_json::from_str(text).map_err(|_| foreign())?;
    if file["format"] != FORMAT {
        return Err(foreign());
    }
    match file["version"].as_u64() {
        Some(1..=VERSION) => {}
        Some(newer) if newer > VERSION => {
            return Err(StoreError::Invalid(
                "这个文件来自更新版本的夜函，请先更新夜函再导入。".into(),
            ))
        }
        _ => return Err(foreign()),
    }
    let Value::Array(entries) = file["accounts"].take() else {
        return Err(foreign());
    };
    let all = entries.len();
    let accounts: Vec<Account> = entries
        .into_iter()
        .filter_map(|e| serde_json::from_value(e).ok())
        .collect();
    let unreadable = all - accounts.len();
    Ok((accounts, unreadable))
}
