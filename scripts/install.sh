#!/bin/sh
# Installs SendCtrl on the phone. Run it in this folder:
#
#   sh install.sh                      SendCtrl for you (no root)
#   sudo sh install.sh --open-port N   also let other devices reach port N through the firewall
#   sudo sh install.sh --close-port    undo --open-port
#
# SendCtrl itself always runs as you, never as root. postmarketOS' firewall already opens LocalSend's
# default port 53317 (UDP and TCP, /etc/nftables.d/50_localsend.nft), so the root part is only
# needed if you change the port in SendCtrl's settings. It writes /etc/nftables.d/60_sendctrl.nft
# and reloads nftables; nothing else.
# Needs: gtk4.0 libadwaita gnome-keyring
set -eu
cd "$(dirname "$0")"
U=${SUDO_USER:-$(id -un)}
RULE=/etc/nftables.d/60_sendctrl.nft

reload_fw() {
    # Check the whole rule set with the new file first: a file nft can't read makes the reload fail,
    # and the restart after it would flush the firewall and leave it empty (also at every boot).
    if command -v nft >/dev/null 2>&1 && [ -f /etc/nftables.nft ] && ! nft -c -f /etc/nftables.nft >/dev/null; then
        rm -f "$RULE"
        echo "nftables refused the rule set with this file; the firewall was not reloaded." >&2
        exit 1
    fi
    if command -v systemctl >/dev/null 2>&1 && systemctl is-active -q nftables; then systemctl reload nftables || systemctl restart nftables
    elif command -v rc-service >/dev/null 2>&1; then rc-service nftables reload
    else nft -f /etc/nftables.nft; fi
}

case "${1:-}" in
--open-port)
    [ "$(id -u)" = 0 ] || { echo "Run it with sudo." >&2; exit 1; }
    P=${2:-}
    case $P in ''|*[!0-9]*) echo "Usage: sudo sh install.sh --open-port PORT" >&2; exit 2 ;; esac
    # 1-65535 only, without leading zeros (nft refuses anything else).
    P=$(printf '%s' "$P" | sed 's/^0*//')
    [ -n "$P" ] && [ "${#P}" -le 5 ] && [ "$P" -le 65535 ] || { echo "PORT must be 1-65535." >&2; exit 2; }
    printf '#!/usr/sbin/nft -f\n# SendCtrl (LocalSend) on a custom port, written by SendCtrl'"'"'s install.sh\ntable inet filter {\n\tchain input {\n\t\tudp dport %s accept comment "sendctrl discovery"\n\t\ttcp dport %s accept comment "sendctrl file transfer"\n\t}\n}\n' "$P" "$P" > "$RULE"
    chmod 644 "$RULE"
    reload_fw
    echo "Port $P is open for SendCtrl (UDP and TCP). Undo with: sudo sh install.sh --close-port"
    exit 0 ;;
--close-port)
    [ "$(id -u)" = 0 ] || { echo "Run it with sudo." >&2; exit 1; }
    rm -f "$RULE"
    reload_fw
    echo "SendCtrl's firewall rule removed."
    exit 0 ;;
esac

as_user() {
    if [ "$(id -u)" = 0 ]; then su "$U" -s /bin/sh -c "$1"; else sh -c "$1"; fi
}
as_user "set -e
  mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
  install -m 755 '$PWD/sendctrl' ~/.local/bin/sendctrl.new && mv ~/.local/bin/sendctrl.new ~/.local/bin/sendctrl
  sed \"s#^Exec=sendctrl#Exec=\$HOME/.local/bin/sendctrl#\" '$PWD/com.vknxworks.SendCtrl.desktop' > ~/.local/share/applications/com.vknxworks.SendCtrl.desktop
  install -m 644 '$PWD/com.vknxworks.SendCtrl.png' ~/.local/share/icons/hicolor/256x256/apps/
  gtk4-update-icon-cache -q -t -f ~/.local/share/icons/hicolor 2>/dev/null || true
  update-desktop-database -q ~/.local/share/applications 2>/dev/null || true"
echo "SendCtrl installed. Open it from the app grid."
echo "Receiving in the background is off; turn it on in SendCtrl > Settings > Background."
