# SendCtrl for Linux phones

[![Tests](https://github.com/VoidedKN0X/SendCtrl-Linux/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/VoidedKN0X/SendCtrl-Linux/actions/workflows/ci.yml) [![Latest release](https://img.shields.io/github/v/release/VoidedKN0X/SendCtrl-Linux?label=release)](https://github.com/VoidedKN0X/SendCtrl-Linux/releases/latest) [![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

SendCtrl sends files, folders, text and links to nearby devices, and receives them, over your own Wi-Fi. It speaks the **LocalSend protocol** (v2.2), so it works with the official [LocalSend](https://localsend.org) apps on Android, iOS, Windows, macOS and Linux, and with other SendCtrl phones. No account, no internet, no cloud: everything goes straight from one device to the other, encrypted.

A native Rust + GTK4/libadwaita app for postmarketOS / Alpine with Phosh, built and tested on the Fairphone 6. Part of the VKNXWorks Ctrl series, in its Ctrl Tonal look (SendCtrl's colour is lime).

SendCtrl is not made by or affiliated with the LocalSend project.

## Screenshots

<p><img src="data/screenshots/1-send.png" width="200" alt="Send files, folders and text to nearby devices"> <img src="data/screenshots/2-receiving.png" width="200" alt="Receiving files"> <img src="data/screenshots/3-sending.png" width="200" alt="Sending files"></p>

## Features

**Receive**
- Your device name, address, port and short device ID, and whether SendCtrl is ready to receive
- Incoming requests show who sends what (device type, model, address, file list and total size); accept all, pick some files, choose another folder for this transfer, or decline
- Quick save: off (you accept every request), favourites (requests from your favourite devices are saved by themselves) or on (everything is saved without asking)
- Text and links arrive as a message: copy it, open the link, or reply
- Folders arrive with their folder structure; a name that's taken gets " (1)", " (2)", …
- Progress with percentage, speed, time left and every file's state; cancel at any time
- Receive history: open a file, show it in its folder, copy a message, delete the entry (and the file if you want), clear the history
- PIN protection: senders must enter a PIN you choose (3 wrong tries per device, then refused); the
  Receive tab offers it once
- *Visible only while Receive is open* (Settings > Receive, off by default): SendCtrl then listens and
  answers other devices' searches only while the Receive tab is on screen; a transfer that is running
  is never cut off by leaving it
- SHA-256 checksums from the sender are checked (protocol 2.2); file dates are kept
- Files go to Downloads/SendCtrl by default (your XDG download folder), or any folder you pick
- Run in the background (optional): SendCtrl keeps listening with the window closed and starts at login; requests show as notifications with Accept and Decline, received files and messages as notifications too

**Send**
- Pick files, a whole folder, a text, or what's on the clipboard (text, or files copied in the file manager); edit the selection before sending
- Nearby devices with their type icon (phone, computer, web, terminal, server), model and address
- Single mode (tap a device to send), Multiple (tick several devices, send to all at once) or Link: share via link for devices without LocalSend, which open `http://<phone>:<port>` in a browser and download (each browser accepted by you, or automatically; plain HTTP while sharing, as in the official apps, because browsers refuse self-signed certificates)
- Favourites: tap the heart on a device; send to a favourite by its last address even when it doesn't show up nearby; rename or remove them
- Refresh announces this phone again; Scan asks every address of the network (the HTTP fallback, only when you tap it); add a device by its IP address and port
- Progress with speed and cancel; asks for the PIN when the receiver wants one
- Optional SHA-256 checksums for each file
- From other apps (once you turn it on in Settings): "Send with SendCtrl" shows in the "Open with" menu of Files (Nautilus), FilesCtrl and other apps, and `sendctrl --send FILE…` opens Send with those files

**Protocol** (as specified at github.com/localsend/protocol, checked against the official implementation)
- Multicast UDP discovery on 224.0.0.167:53317: announce (a burst of three, as the official apps do), answer announcements with an HTTP register request, and fall back to a multicast answer when that fails
- HTTPS with a self-generated certificate; its SHA-256 is the device ID (fingerprint). The client shows its certificate too, so receivers know who sends, and senders check the receiver's certificate against the fingerprint they found
- `register`, `info`, `prepare-upload` (with `?pin=`), `upload`, `cancel`, sessions, one session at a time (409 for others), 204 for messages, 401/403/409/422/429 as specified
- Plain HTTP when you turn encryption off
- The download API (`prepare-download`, `download`, the web page) for Share via link
- Protocol v1 for old apps: `/api/localsend/v1/info`, v1 send-request/send/cancel, and the v1 `announcement` flag

**Settings**: device name, model and type, port, encryption, multicast address, discovery timeout, receive on/off, quick save, PIN, destination folder, save to history, verify checksums, auto finish, create checksums, background mode, "Open with" entry, app lock (PIN with PBKDF2 and fingerprint through fprintd, lock again after a time you choose; "Forgot PIN?" asks for the phone's own password and deletes your history before the lock goes off), theme (System, Light, Dark, Black), colour from wallpaper (the phone's accent colour), reduce transparency. **Save and restore** them with a file that also opens in SendCtrl for Android: never the PINs, this phone's certificate, the history or the folder, and a file can only make privacy stricter.

**Privacy**: no analytics, no tracking, no internet. SendCtrl only talks to devices on your network. The certificate's private key, the receive PIN and the receive history (who sent what, and the messages' text) are stored encrypted with a key kept in the keyring (gnome-keyring), as in the Android app; without a keyring the history is a plain file only you can read. The app lock's PIN is never stored.

**Short vibrations** when you switch tabs, flip a switch, scan the network or type your PIN; a firmer one after a wrong PIN. They follow the phone's own feedback setting (feedbackd): on silent nothing vibrates. The app has no switch of its own for them.

English, Dutch, French and German, following the phone's language.

## Install

**With apk (recommended).** Add the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk) to the phone once (three commands, in its README), then:

```sh
sudo apk add sendctrl
```

It installs in `/usr` with everything it needs, and updates with the rest of the system (`sudo apk upgrade`, or GNOME Software's updates).

**Or by hand, from a release:**

On the phone:

```
sudo apk add gtk4.0 libadwaita gnome-keyring
tar xzf SendCtrl-Linux-<version>-aarch64-alpine.tar.gz
cd SendCtrl-Linux-<version>-aarch64-alpine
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

## Built by GitHub

**Built by GitHub, not on a personal computer.** Releases are built by [GitHub Actions](.github/workflows/ci.yml)
from the code in this repository, natively on aarch64 in Alpine edge, after the tests pass; the job that
builds has no secrets and the job that publishes runs none of the app's code.

**Check a download.** Compare `sha256sum SendCtrl-Linux-<version>-aarch64-alpine.tar.gz` with the SHA-256 in
the release notes, and check where it was built with the [GitHub CLI](https://cli.github.com/):
`gh attestation verify SendCtrl-Linux-<version>-aarch64-alpine.tar.gz -R VoidedKN0X/SendCtrl-Linux --signer-workflow VoidedKN0X/ctrl-apk/.github/workflows/app-release.yml`
(the release workflow is shared by all Ctrl apps and lives in the Ctrl apk repository).

## Privacy

SendCtrl has no server of its own and no analytics. It only talks to:

- **devices on your own network**, with LocalSend

Nothing on the internet is contacted. The links on the You page open in your browser, only when you tap
them.

## Security

Found a security problem? Please don't open a public issue: [report it privately](https://github.com/VoidedKN0X/SendCtrl-Linux/security/advisories/new). [SECURITY.md](SECURITY.md) says what counts, which versions get fixes and how releases are built and protected.

## Not possible on Phosh

- **Share sheet**: Phosh has no system share sheet like Android's. SendCtrl appears in "Open with" menus instead (Files, FilesCtrl and other GTK apps), and `sendctrl --send FILE…` works from scripts.
- **Receiving while SendCtrl isn't running**: Linux has no Android-style service that the system wakes for an app. Turn on "Run in the background" to keep SendCtrl running after you close its window; it then also starts at login. When the phone is suspended, it can't receive (the network is off), as with LocalSend on any laptop.
- **Notification actions while locked**: Accept and Decline in a notification work, but the phone's lock screen may hide notification buttons; open SendCtrl to answer then.
- **Colour from wallpaper**: Phosh has no Material You; SendCtrl uses the accent colour from the phone's settings (libadwaita) instead.
- **Hide in screenshots / recent apps**: not possible on Phosh, so SendCtrl doesn't offer it.

## Development

Building from source and testing: [DEVELOPMENT.md](DEVELOPMENT.md).

## Support the project

SendCtrl is free and open source. If it's useful to you, you can support development on [GitHub Sponsors](https://github.com/sponsors/VoidedKN0X). Bugs and ideas are welcome in the [issue tracker](https://github.com/VoidedKN0X/SendCtrl-Linux/issues). Starring the repo helps too.

## The Ctrl series

Native apps for self-hosted services and everyday tools, all with the same design. Most of them exist for Android and for Linux phones (postmarketOS / Phosh). The Android apps install from their Releases page or the [CtrlF-Droid](https://github.com/VoidedKN0X/CtrlF-Droid) F-Droid repo, the Linux apps with apk from the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk).

| App | What it's for | Android | Linux |
| --- | --- | --- | --- |
| AdCtrl | Control your AdGuard Home DNS server | [AdCtrl](https://github.com/VoidedKN0X/AdCtrl) | [AdCtrl-Linux](https://github.com/VoidedKN0X/AdCtrl-Linux) |
| ArrCtrl | Radarr, Sonarr, Prowlarr, Bazarr, qBittorrent, autobrr and Cleanuparr in one app | [ArrCtrl](https://github.com/VoidedKN0X/ArrCtrl) | [ArrCtrl-Linux](https://github.com/VoidedKN0X/ArrCtrl-Linux) |
| AskCtrl | Chat with Claude, OpenAI and your own AI servers, with your own keys | [AskCtrl](https://github.com/VoidedKN0X/AskCtrl) | [AskCtrl-Linux](https://github.com/VoidedKN0X/AskCtrl-Linux) |
| AuthCtrl | Offline two-factor authenticator with an encrypted vault | [AuthCtrl](https://github.com/VoidedKN0X/AuthCtrl) | [AuthCtrl-Linux](https://github.com/VoidedKN0X/AuthCtrl-Linux) |
| BeamCtrl | TV remote for phones with an IR blaster | [BeamCtrl](https://github.com/VoidedKN0X/BeamCtrl) | – |
| BinCtrl | Waste collection calendar for Belgium, with reminders | [BinCtrl](https://github.com/VoidedKN0X/BinCtrl) | [BinCtrl-Linux](https://github.com/VoidedKN0X/BinCtrl-Linux) |
| CallCtrl | Phone app: dialer, call history and in-call screen | [CallCtrl](https://github.com/VoidedKN0X/CallCtrl) | – |
| CameraCtrl | Private camera with RAW (DNG) on every lens | [CameraCtrl](https://github.com/VoidedKN0X/CameraCtrl) | [CameraCtrl-Linux](https://github.com/VoidedKN0X/CameraCtrl-Linux) |
| ChatCtrl | Matrix chat client for matrix.org and self-hosted Synapse | [ChatCtrl](https://github.com/VoidedKN0X/ChatCtrl) | [ChatCtrl-Linux](https://github.com/VoidedKN0X/ChatCtrl-Linux) |
| ClockCtrl | Alarms, timers, stopwatch and world clock | [ClockCtrl](https://github.com/VoidedKN0X/ClockCtrl) | [ClockCtrl-Linux](https://github.com/VoidedKN0X/ClockCtrl-Linux) |
| ContactCtrl | Contacts: browse, edit, import and export | [ContactCtrl](https://github.com/VoidedKN0X/ContactCtrl) | – |
| CordCtrl | Unofficial, native Discord client | [CordCtrl](https://github.com/VoidedKN0X/CordCtrl) | [CordCtrl-Linux](https://github.com/VoidedKN0X/CordCtrl-Linux) |
| CraftyCtrl | Manage Minecraft servers on Crafty Controller | [CraftyCtrl](https://github.com/VoidedKN0X/CraftyCtrl) | [CraftyCtrl-Linux](https://github.com/VoidedKN0X/CraftyCtrl-Linux) |
| DateCtrl | Calendar for the calendars on your phone and your accounts | [DateCtrl](https://github.com/VoidedKN0X/DateCtrl) | [DateCtrl-Linux](https://github.com/VoidedKN0X/DateCtrl-Linux) |
| DiagCtrl | Offline phone tests and reports | [DiagCtrl](https://github.com/VoidedKN0X/DiagCtrl) | – |
| DocCtrl | Private, offline viewer for PDFs, e-books and comics | [DocCtrl](https://github.com/VoidedKN0X/DocCtrl) | [DocCtrl-Linux](https://github.com/VoidedKN0X/DocCtrl-Linux) |
| FilesCtrl | File manager with NFS, SMB, SFTP, FTP and WebDAV | [FilesCtrl](https://github.com/VoidedKN0X/FilesCtrl) | [FilesCtrl-Linux](https://github.com/VoidedKN0X/FilesCtrl-Linux) |
| FluxCtrl | Native Fluxer chat client with voice and video calls | [FluxCtrl](https://github.com/VoidedKN0X/FluxCtrl) | [FluxCtrl-Linux](https://github.com/VoidedKN0X/FluxCtrl-Linux) |
| FrigateCtrl | Watch and review your Frigate NVR cameras | [FrigateCtrl](https://github.com/VoidedKN0X/FrigateCtrl) | [FrigateCtrl-Linux](https://github.com/VoidedKN0X/FrigateCtrl-Linux) |
| GalleryCtrl | Private, offline gallery with an encrypted vault | [GalleryCtrl](https://github.com/VoidedKN0X/GalleryCtrl) | [GalleryCtrl-Linux](https://github.com/VoidedKN0X/GalleryCtrl-Linux) |
| HomeCtrl | Native app for your Home Assistant | [HomeCtrl](https://github.com/VoidedKN0X/HomeCtrl) | [HomeCtrl-Linux](https://github.com/VoidedKN0X/HomeCtrl-Linux) |
| ImmichCtrl | Photos and backup for your Immich server | [ImmichCtrl](https://github.com/VoidedKN0X/ImmichCtrl) | [ImmichCtrl-Linux](https://github.com/VoidedKN0X/ImmichCtrl-Linux) |
| JellyCtrl | Movies, shows, music and Live TV from Jellyfin | [JellyCtrl](https://github.com/VoidedKN0X/JellyCtrl) | [JellyCtrl-Linux](https://github.com/VoidedKN0X/JellyCtrl-Linux) |
| LijnCtrl | Live De Lijn bus and tram departures | [LijnCtrl](https://github.com/VoidedKN0X/LijnCtrl) | [LijnCtrl-Linux](https://github.com/VoidedKN0X/LijnCtrl-Linux) |
| LinkCtrl | Connect your phone and computer (KDE Connect) | [LinkCtrl](https://github.com/VoidedKN0X/LinkCtrl) | [LinkCtrl-Linux](https://github.com/VoidedKN0X/LinkCtrl-Linux) |
| LumenCtrl | Private, offline photo and video editor | [LumenCtrl](https://github.com/VoidedKN0X/LumenCtrl) | [LumenCtrl-Linux](https://github.com/VoidedKN0X/LumenCtrl-Linux) |
| MailCtrl | Email for Gmail and Proton Mail | [MailCtrl](https://github.com/VoidedKN0X/MailCtrl) | [MailCtrl-Linux](https://github.com/VoidedKN0X/MailCtrl-Linux) |
| MapsCtrl | Private, offline maps and navigation | [MapsCtrl](https://github.com/VoidedKN0X/MapsCtrl) | [MapsCtrl-Linux](https://github.com/VoidedKN0X/MapsCtrl-Linux) |
| MemoCtrl | Notes on your Memos server | [MemoCtrl](https://github.com/VoidedKN0X/MemoCtrl) | [MemoCtrl-Linux](https://github.com/VoidedKN0X/MemoCtrl-Linux) |
| NaviCtrl | Music player for Navidrome servers | [NaviCtrl](https://github.com/VoidedKN0X/NaviCtrl) | [NaviCtrl-Linux](https://github.com/VoidedKN0X/NaviCtrl-Linux) |
| NtfyCtrl | Shared ntfy push service for the Ctrl apps, with topics and history | – | [NtfyCtrl-Linux](https://github.com/VoidedKN0X/NtfyCtrl-Linux) |
| PaperCtrl | Scan and browse documents on Paperless-ngx | [PaperCtrl](https://github.com/VoidedKN0X/PaperCtrl) | [PaperCtrl-Linux](https://github.com/VoidedKN0X/PaperCtrl-Linux) |
| PrintCtrl | Bambu Lab printers through Bambuddy, and Spoolman spools | [PrintCtrl](https://github.com/VoidedKN0X/PrintCtrl) | [PrintCtrl-Linux](https://github.com/VoidedKN0X/PrintCtrl-Linux) |
| ProxCtrl | Manage your Proxmox VE server | [ProxCtrl](https://github.com/VoidedKN0X/ProxCtrl) | [ProxCtrl-Linux](https://github.com/VoidedKN0X/ProxCtrl-Linux) |
| RecorderCtrl | Private, offline voice recorder | [RecorderCtrl](https://github.com/VoidedKN0X/RecorderCtrl) | [RecorderCtrl-Linux](https://github.com/VoidedKN0X/RecorderCtrl-Linux) |
| ReelCtrl | Video and music player for the files on your phone and network streams | [ReelCtrl](https://github.com/VoidedKN0X/ReelCtrl) | [ReelCtrl-Linux](https://github.com/VoidedKN0X/ReelCtrl-Linux) |
| RideCtrl | Offline maintenance, fuel and mod log for your vehicles | [RideCtrl](https://github.com/VoidedKN0X/RideCtrl) | [RideCtrl-Linux](https://github.com/VoidedKN0X/RideCtrl-Linux) |
| SeerrCtrl | Request movies and shows on Seerr / Jellyseerr | [SeerrCtrl](https://github.com/VoidedKN0X/SeerrCtrl) | [SeerrCtrl-Linux](https://github.com/VoidedKN0X/SeerrCtrl-Linux) |
| **SendCtrl** (this app) | Send files and text to nearby devices with LocalSend | [SendCtrl](https://github.com/VoidedKN0X/SendCtrl) | [SendCtrl-Linux](https://github.com/VoidedKN0X/SendCtrl-Linux) |
| ShutterCtrl | Remote control and photo transfer for Canon cameras | [ShutterCtrl](https://github.com/VoidedKN0X/ShutterCtrl) | – |
| SkyCtrl | Weather, air quality, pollen and warnings for your places | [SkyCtrl](https://github.com/VoidedKN0X/SkyCtrl) | [SkyCtrl-Linux](https://github.com/VoidedKN0X/SkyCtrl-Linux) |
| SoundCtrl | JBL headphones and speakers, without the account | [SoundCtrl](https://github.com/VoidedKN0X/SoundCtrl) | – |
| SumCtrl | Offline calculator, unit converter and work tools | [SumCtrl](https://github.com/VoidedKN0X/SumCtrl) | [SumCtrl-Linux](https://github.com/VoidedKN0X/SumCtrl-Linux) |
| SynapseCtrl | Administer your Matrix Synapse server | [SynapseCtrl](https://github.com/VoidedKN0X/SynapseCtrl) | [SynapseCtrl-Linux](https://github.com/VoidedKN0X/SynapseCtrl-Linux) |
| TalkCtrl | Cardo intercom settings, radio and updates | [TalkCtrl](https://github.com/VoidedKN0X/TalkCtrl) | – |
| TapoCtrl | Tapo plugs, bulbs and cameras on your home network | [TapoCtrl](https://github.com/VoidedKN0X/TapoCtrl) | [TapoCtrl-Linux](https://github.com/VoidedKN0X/TapoCtrl-Linux) |
| TextCtrl | Private SMS and MMS messaging | [TextCtrl](https://github.com/VoidedKN0X/TextCtrl) | – |
| TrueCtrl | Monitor and manage your TrueNAS server | [TrueCtrl](https://github.com/VoidedKN0X/TrueCtrl) | [TrueCtrl-Linux](https://github.com/VoidedKN0X/TrueCtrl-Linux) |
| TubeCtrl | YouTube without ads, with SponsorBlock, Return YouTube Dislike and DeArrow | [TubeCtrl](https://github.com/VoidedKN0X/TubeCtrl) | [TubeCtrl-Linux](https://github.com/VoidedKN0X/TubeCtrl-Linux) |
| VaultCtrl | Bitwarden and Vaultwarden password manager | [VaultCtrl](https://github.com/VoidedKN0X/VaultCtrl) | [VaultCtrl-Linux](https://github.com/VoidedKN0X/VaultCtrl-Linux) |
| WakeCtrl | Keep the screen awake, per app or while charging | [WakeCtrl](https://github.com/VoidedKN0X/WakeCtrl) | – |
| WrtCtrl | Manage your OpenWrt router | [WrtCtrl](https://github.com/VoidedKN0X/WrtCtrl) | [WrtCtrl-Linux](https://github.com/VoidedKN0X/WrtCtrl-Linux) |

## License

GPL-3.0-only. See LICENSE.
