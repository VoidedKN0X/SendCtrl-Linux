// SPDX-License-Identifier: GPL-3.0-only
mod data;
mod headless;
mod i18n;
mod net;
mod rt;

pub fn test_mode() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("SENDCTRL_TEST").is_some())
}

pub fn app_id() -> &'static str {
    if test_mode() { "com.vknxworks.SendCtrl.Test" } else { "com.vknxworks.SendCtrl" }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--headless") {
        std::process::exit(headless::run(&args[i + 1..]));
    }
}
