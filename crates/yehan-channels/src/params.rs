//! The identifiers under which the phone versions of 第五人格 are known to the channels.
//! They are part of every published app package and the same for all players; values from
//! idv-login's `assets/cloudRes.json` (game `h55`). When a channel changes them, upstream
//! publishes new ones and 夜函 needs an update.

/// NetEase's short name of the game.
pub const GAME: &str = "h55";
/// Signs `uni_sauth` requests of this game.
pub const LOG_KEY: &str = "SvShWXDcmogbZJoU3YWe3Su3Ci-mCRcw";

pub mod xiaomi {
    pub const APP_ID: &str = "mi_2882303761517637640";
}

pub mod wechat {
    //! Also used by the QQ login of 应用宝.
    pub const CHANNEL: &str = "1106682786";
    pub const WX_APPID: &str = "wxc88a4fdf253cb98c";
}

pub mod huawei {
    pub const CP_ID: &str = "900086000000106632";
    pub const PRODUCT_ID: &str = "9105163812218187474";
    pub const CLIENT_ID: &str = "157844731798224896";
    pub const CLIENT_SECRET: &str =
        "59E9B52D3F196696D0B8AE35F6978C4D172D0818E7766C4480F155D71B078E5A";
    pub const APP_ID: &str = "100129243";
    pub const PACKAGE_NAME: &str = "com.netease.dwrg.huawei";
    pub const API_KEY: &str =
        "CV5ssiv1KtmnKwn6pp4UD1/pt9+7gHsDHrFhZa+SZ7yD94RZreeVp58cEA7PBD+YpHTLcgOGFCvdUophUKLla9WFrU+R";
}

pub mod honor {
    pub const APP_ID: &str = "104450525";
    pub const CP_ID: &str = "109999802650";
    pub const PACKAGE_NAME: &str = "com.netease.dwrg.honor";
    pub const SDK_VER: &str = "2.0.14.301";
}

pub mod vivo {
    pub const PACKAGE_NAME: &str = "com.netease.dwrg5.vivo";
}

pub mod oppo {
    pub const PACKAGE_NAME: &str = "com.netease.dwrg.nearme.gamecenter";
}

pub mod bilibili {
    pub const BILI_GAME_ID: &str = "301";
    pub const APP_KEY: &str = "h9Ejat5tFh81cq8";
    pub const SDK_VER: &str = "5.9.6";
}

pub mod uc {
    pub const APP_ID: &str = "800051";
    pub const UC_GAME_ID: &str = "800051";
    pub const PACKAGE_NAME: &str = "com.netease.dwrg.aligames";
    pub const VERSION_CODE: &str = "262401653";
    pub const VERSION_NAME: &str = "2026.0828.1653";
    pub const SDK_VER: &str = "9.7.10.0";
}

pub mod m4399 {
    pub const APP_KEY: &str = "114816";
    pub const CHANNEL_ID: &str = "4399com";
    pub const SDK_VER: &str = "3.16.0";
}

pub mod qihoo {
    pub const APP_ID: &str = "203840726";
    pub const APP_KEY: &str = "838559dca512625db0deadb1a974d5e6";
    pub const PROTOCOL_APP_CHANNEL: &str = "allysdk.360_assistant";
    pub const SDK_VER: &str = "2.4.0_816";
}

pub mod baidu {
    pub const SDK_CHANNEL_ID: &str = "13744";
    pub const APP_ID: &str = "10670037";
    pub const APP_KEY: &str = "QoErY2knn90rmApUbsdCPEqK";
    pub const PROTOCOL_APP_CHANNEL: &str = "allysdk.baidu";
    pub const SDK_VER: &str = "4.4.9";
    pub const VERSION_NAME: &str = "2025.0219.1937";
    pub const VERSION_CODE: &str = "250501937";
}

pub mod lenovo {
    pub const APP_ID: &str = "1801100723689.app.ln";
    pub const SDK_VER: &str = "3.2.3";
    pub const PROTOCOL_APP_CHANNEL: &str = "lenovo_open";
    pub const APP_VERSION: &str = "2026.0611.0155";
    pub const VERSION_CODE: &str = "157";
    pub const VERSION_NAME: &str = "1.5.80";
    pub const CERTIFICATION_APP_ID: &str = "202105120001";
}

pub mod guopan {
    pub const APP_ID: &str = "115500";
    pub const APP_KEY: &str = "H3AJ2KYPBXD1USDH";
    pub const PROTOCOL_APP_CHANNEL: &str = "guopan";
    pub const SDK_VER: &str = "4.7.1.1";
    pub const VERSION_NAME: &str = "1.5.200";
    pub const VERSION_CODE: &str = "200";
}
