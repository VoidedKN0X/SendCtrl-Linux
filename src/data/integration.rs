// SPDX-License-Identifier: GPL-3.0-only
//! "Send with SendCtrl" in other apps: a desktop entry with MimeType lines, so Files (Nautilus),
//! FilesCtrl and other apps list SendCtrl under "Open with" and in their share menus. It runs
//! `sendctrl --send FILE…`, which opens the Send tab with the files picked.

const TYPES: &str = "application/octet-stream;inode/directory;text/plain;image/jpeg;image/png;image/gif;image/webp;image/heic;image/svg+xml;video/mp4;video/webm;video/quicktime;video/x-matroska;audio/mpeg;audio/ogg;audio/flac;audio/x-wav;audio/mp4;application/pdf;application/zip;application/x-tar;application/gzip;application/x-7z-compressed;application/vnd.android.package-archive;application/vnd.oasis.opendocument.text;application/vnd.openxmlformats-officedocument.wordprocessingml.document;application/vnd.openxmlformats-officedocument.spreadsheetml.sheet;text/x-vcard;text/calendar;text/html;application/json;";

pub const SEND_DESKTOP: &str = "com.vknxworks.SendCtrl.Send.desktop";

fn file() -> std::path::PathBuf {
    gtk::glib::user_data_dir().join("applications").join(SEND_DESKTOP)
}

pub fn entry(exe: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Send with SendCtrl\nName[nl]=Versturen met SendCtrl\nName[fr]=Envoyer avec SendCtrl\nName[de]=Mit SendCtrl senden\nComment=Send to nearby devices (LocalSend)\nExec={exe} --send %F\nIcon=com.vknxworks.SendCtrl\nTerminal=false\nNoDisplay=true\nStartupNotify=true\nMimeType={TYPES}\n"
    )
}

pub fn is_on() -> bool {
    file().exists()
}

pub fn set_open_with(on: bool) {
    let f = file();
    if on == f.exists() && !on {
        return;
    }
    if on {
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "sendctrl".into());
        let text = entry(&exe);
        if std::fs::read_to_string(&f).ok().as_deref() == Some(text.as_str()) {
            return;
        }
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&f, text);
    } else {
        let _ = std::fs::remove_file(&f);
    }
    if let Some(d) = f.parent() {
        let _ = std::process::Command::new("update-desktop-database").arg("-q").arg(d).status();
    }
}
