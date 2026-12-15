# SendCtrl for Linux phones: development

Notes for building and checking SendCtrl; the user-facing description is in README.md.

Test and debug hooks (`SENDCTRL_*` environment variables, `CTRL_BLUR*`, the frame-time
measurement and any test-only options) exist only in builds with the `testhooks` cargo feature,
which is off by default and never used by `scripts/build-phone.sh --release` or
`scripts/make-release.sh`. Build a test binary with
`scripts/build-phone.sh --release --features testhooks`.

## Build

Cross-compiled on a PC, never on the phone:

```
scripts/make-sysroot.sh            # once: Alpine aarch64 sysroot with GTK and libadwaita
scripts/make-release.sh            # target/release-pkg/SendCtrl-Linux-<version>-aarch64-alpine.tar.gz
PHONE=user@phone scripts/install-phone.sh
```

`cargo build` and `cargo test` on the PC for quick checks. Translations: `python3 -I scripts/i18n.py table . <FilesCtrl Android res dir>` builds `data/i18n/{nl,fr,de}.json` from the Ctrl series' shared Android strings and `data/i18n/manual-*.json`. The app icon is drawn by `scripts/make-icon.py`.

### Testing

`SENDCTRL_TEST=1` starts a separate test instance: its own app ID (`com.vknxworks.SendCtrl.Test`), keyring items, settings folder, name (`SENDCTRL_TEST_ALIAS`), port (`SENDCTRL_TEST_PORT`, default 53391) and multicast port (`SENDCTRL_TEST_MCAST_PORT`, default 53390), listening on 127.0.0.1 only (unless `SENDCTRL_TEST_NETNS=1` says it runs in a private network namespace). `SENDCTRL_TAB=receive|send|settings` and `SENDCTRL_PAGE=history|favorites|selection|text|address|lock|pin|receive-pin|request|message|transfer|sending|webshare` open screens directly (the last ones with made-up data); `SENDCTRL_TEST_SEND="HOST:PORT|FILE…"` sends as if you tapped a device. `sendctrl --headless receive|send|discover|scan|share|forget-keys` runs the engine without a window, for protocol tests. `SENDCTRL_TEST_FRAMES=12` scrolls the visible list for 4 s after 12 s and prints the frame times (`CTRL_BLUR=0` turns the blur behind the tab bar off, `CTRL_BLUR_RADIUS=<dp>` changes its radius).

`scripts/interop-test.py` checks SendCtrl against the official LocalSend implementation (its `localsend-cli`, built from github.com/localsend/localsend) in a private network namespace: discovery both ways, files, folders, text messages, PIN, plain HTTP, SHA-256 checksums, decline and cancel on either side (13 checks).

`SENDCTRL_TEST_SOAK=<s>` steps through the screens every <s> seconds for long runs (memory, threads, file descriptors; `SENDCTRL_TEST_SOAK_ONLY=a,b` for some of them) and `CTRL_TEST_RELEASE=1` reports whether each closed screen was freed (shared `src/ui/soak.rs` and `src/ui/release.rs`). `SENDCTRL_TEST_FONT=1.25` (or `CTRL_FONT_SCALE=1.25`) makes the text as large as the phone's 1.25 text size and reports what sticks out of the window. `SENDCTRL_TEST_AUTOSTART=1` lets a test instance write its autostart entry (temporary HOME only) and `SENDCTRL_TEST_CLOSE=<s>` closes the window after <s> seconds, for checking "Run in the background" both ways.

## Releases

Releases are built by GitHub Actions, not on the PC (`.github/workflows/ci.yml`): bump `version` in
`Cargo.toml`, write the release note as the commit message's body, push to main. The tests run first;
then `scripts/make-release.sh` builds the tarball natively on aarch64 in Alpine edge, and the release is
published with the tarball, its SHA-256 and a build attestation.
