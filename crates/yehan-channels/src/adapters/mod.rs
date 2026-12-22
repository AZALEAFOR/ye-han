//! One file (or folder) per channel.

mod baidu;
mod bilibili;
mod guopan;
mod honor;
mod huawei;
mod lenovo;
mod m4399;
mod oppo;
mod qihoo;
mod qq;
mod uc;
mod vivo;
mod wechat;
mod xiaomi;

use crate::Adapter;

/// The adapter for a channel, by 夜函's own channel id (`ChannelId::as_str`).
pub fn find(channel: &str) -> Option<Box<dyn Adapter>> {
    match channel {
        "baidu" => baidu::adapter(),
        "bilibili" => bilibili::adapter(),
        "guopan" => guopan::adapter(),
        "honor" => honor::adapter(),
        "huawei" => huawei::adapter(),
        "lenovo" => lenovo::adapter(),
        "m4399" => m4399::adapter(),
        "oppo" => oppo::adapter(),
        "qihoo" => qihoo::adapter(),
        "qq" => qq::adapter(),
        "uc" => uc::adapter(),
        "vivo" => vivo::adapter(),
        "wechat" => wechat::adapter(),
        "xiaomi" => xiaomi::adapter(),
        _ => None,
    }
}
