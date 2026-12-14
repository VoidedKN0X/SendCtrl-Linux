# SendCtrl for Linux phones

SendCtrl sends files, folders, text and links to nearby devices, and receives them, over your own Wi-Fi. It speaks the **LocalSend protocol** (v2.2), so it works with the official [LocalSend](https://localsend.org) apps on Android, iOS, Windows, macOS and Linux, and with other SendCtrl phones. No account, no internet, no cloud: everything goes straight from one device to the other, encrypted.

A native Rust + GTK4/libadwaita app for postmarketOS / Alpine with Phosh, built and tested on the Fairphone 6. Part of the VKNXWorks Ctrl series, in its Ctrl Tonal look (SendCtrl's colour is lime).

SendCtrl is not made by or affiliated with the LocalSend project.

## Features

**Receive**
- Your device name, address, port and short device ID, and whether SendCtrl is ready to receive
- Incoming requests show who sends what (device type, model, address, file list and total size); accept all, pick some files, choose another folder for this transfer, or decline
- Quick save: off (you accept every request), favourites (requests from your favourite devices are saved by themselves) or on (everything is saved without asking)
- Text and links arrive as a message: copy it, open the link, or reply
- Folders arrive with their folder structure; a name that's taken gets " (1)", " (2)", …
- Progress with percentage, speed, time left and every file's state; cancel at any time
- Receive history: open a file, show it in its folder, copy a message, delete the entry (and the file if you want), clear the history
- PIN protection: senders must enter a PIN you choose (3 wrong tries per device, then refused)
- SHA-256 checksums from the sender are checked (protocol 2.2); file dates are kept
- Files go to Downloads/SendCtrl by default (your XDG download folder), or any folder you pick
- Receive in the background (optional): SendCtrl keeps listening with the window closed and starts at login; requests show as notifications with Accept and Decline, received files and messages as notifications too

**Send**
- Pick files, a whole folder, a text, or what's on the clipboard (text, or files copied in the file manager); edit the selection before sending
- Nearby devices with their type icon (phone, computer, web, terminal, server), model and address
- Single mode (tap a device to send), Multiple (tick several devices, send to all at once) or Link: share via link for devices without LocalSend, which open `http://<phone>:<port>` in a browser and download (each browser accepted by you, or automatically; plain HTTP while sharing, as in the official apps, because browsers refuse self-signed certificates)
- Favourites: tap the heart on a device; send to a favourite by its last address even when it doesn't show up nearby; rename or remove them
- Refresh announces this phone again; Scan asks every address of the network (the HTTP fallback, only when you tap it); add a device by its IP address and port
- Progress with speed and cancel; asks for the PIN when the receiver wants one
- Optional SHA-256 checksums for each file
- From other apps: "Send with SendCtrl" shows in the "Open with" menu of Files (Nautilus), FilesCtrl and other apps, and `sendctrl --send FILE…` opens Send with those files

**Protocol** (as specified at github.com/localsend/protocol, checked against the official implementation)
- Multicast UDP discovery on 224.0.0.167:53317: announce (a burst of three, as the official apps do), answer announcements with an HTTP register request, and fall back to a multicast answer when that fails
- HTTPS with a self-generated certificate; its SHA-256 is the device ID (fingerprint). The client shows its certificate too, so receivers know who sends, and senders check the receiver's certificate against the fingerprint they found
- `register`, `info`, `prepare-upload` (with `?pin=`), `upload`, `cancel`, sessions, one session at a time (409 for others), 204 for messages, 401/403/409/422/429 as specified
- Plain HTTP when you turn encryption off
- The download API (`prepare-download`, `download`, the web page) for Share via link
- Protocol v1 for old apps: `/api/localsend/v1/info`, v1 send-request/send/cancel, and the v1 `announcement` flag

**Settings**: device name, model and type, port, encryption, multicast address, discovery timeout, receive on/off, quick save, PIN, destination folder, save to history, verify checksums, auto finish, create checksums, background mode, "Open with" entry, app lock (PIN with PBKDF2 and fingerprint through fprintd, lock again after a time you choose), theme (System, Light, Dark, Black), colour from wallpaper (the phone's accent colour), reduce transparency.

**Privacy**: no analytics, no tracking, no internet. SendCtrl only talks to devices on your network. The certificate's private key and the receive PIN are stored encrypted with a key kept in the keyring (gnome-keyring); the app lock's PIN is never stored.

English, Dutch, French and German, following the phone's language.

## Install

On the phone:

```
sudo apk add gtk4.0 libadwaita gnome-keyring
tar xzf SendCtrl-Linux-1.0.0-aarch64-alpine.tar.gz
cd SendCtrl-Linux-1.0.0-aarch64-alpine
sh install.sh
```

This installs SendCtrl for you in `~/.local` (no root). Receiving in the background is off until you turn it on in Settings > Background.

### Firewall

postmarketOS ships an nftables firewall that drops incoming connections, but it already opens LocalSend's port for you (`/etc/nftables.d/50_localsend.nft`: UDP and TCP 53317). With the default port nothing needs to be done.

If you change SendCtrl's port, open that port once (this is the only part that needs root):

```
sudo sh install.sh --open-port 53320     # writes /etc/nftables.d/60_sendctrl.nft and reloads nftables
sudo sh install.sh --close-port          # removes it again
```

The same rule by hand: `udp dport PORT accept` and `tcp dport PORT accept` in the `input` chain of `table inet filter`.

## Build

Cross-compiled on a PC, never on the phone:

```
scripts/make-sysroot.sh            # once: Alpine aarch64 sysroot with GTK and libadwaita
scripts/make-release.sh            # target/release-pkg/SendCtrl-Linux-<version>-aarch64-alpine.tar.gz
PHONE=user@phone scripts/install-phone.sh
```

`cargo build` and `cargo test` on the PC for quick checks. Translations: `python3 -I scripts/i18n.py table . <FilesCtrl Android res dir>` builds `data/i18n/{nl,fr,de}.json` from the Ctrl series' shared Android strings and `data/i18n/manual-*.json`. The app icon is drawn by `scripts/make-icon.py`.

### Testing

`SENDCTRL_TEST=1` starts a separate test instance: its own app ID (`com.vknxworks.SendCtrl.Test`), keyring items, settings folder, name (`SENDCTRL_TEST_ALIAS`), port (`SENDCTRL_TEST_PORT`, default 53391) and multicast port (`SENDCTRL_TEST_MCAST_PORT`, default 53390), listening on 127.0.0.1 only (unless `SENDCTRL_TEST_NETNS=1` says it runs in a private network namespace). `SENDCTRL_TAB=receive|send|settings` and `SENDCTRL_PAGE=history|favorites|selection|text|address|lock|pin|receive-pin|request|message|transfer|sending|webshare` open screens directly (the last ones with made-up data); `SENDCTRL_TEST_SEND="HOST:PORT|FILE…"` sends as if you tapped a device. `sendctrl --headless receive|send|discover|scan|share|forget-keys` runs the engine without a window, for protocol tests. `SENDCTRL_TEST_FRAMES=12` scrolls the visible list for 4 s after 12 s and prints the frame times (`CTRL_BLUR=0` turns the blur behind the tab bar off, `CTRL_BLUR_RADIUS=<px>` changes its radius).

`scripts/interop-test.py` checks SendCtrl against the official LocalSend implementation (its `localsend-cli`, built from github.com/localsend/localsend) in a private network namespace: discovery both ways, files, folders, text messages, PIN, plain HTTP, SHA-256 checksums, decline and cancel on either side (13 checks).

## Not possible on Phosh

- **Share sheet**: Phosh has no system share sheet like Android's. SendCtrl appears in "Open with" menus instead (Files, FilesCtrl and other GTK apps), and `sendctrl --send FILE…` works from scripts.
- **Receiving while SendCtrl isn't running**: Linux has no Android-style service that the system wakes for an app. Turn on "Receive in the background" to keep SendCtrl running after you close its window; it then also starts at login. When the phone is suspended, it can't receive (the network is off), as with LocalSend on any laptop.
- **Notification actions while locked**: Accept and Decline in a notification work, but the phone's lock screen may hide notification buttons; open SendCtrl to answer then.
- **Colour from wallpaper**: Phosh has no Material You; SendCtrl uses the accent colour from the phone's settings (libadwaita) instead.
- **Hide in screenshots / recent apps**: not possible on Phosh, so SendCtrl doesn't offer it.

## Licence

GPL-3.0-only. See LICENSE.
