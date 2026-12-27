#!/bin/bash
# Turns a fresh Ubuntu in WSL into the room for agents. Runs as root, once, and again whenever this file is newer.
# What it says after "::" is shown to the user as progress.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8
say() { echo ":: $*"; }

say 5 The fence
# No drives of Windows, no programs of Windows. Only what is shared on purpose gets in.
cat > /etc/wsl.conf <<'EOF'
[automount]
enabled=false
mountFsTab=false
[interop]
enabled=false
appendWindowsPath=false
[boot]
systemd=true
[user]
default=agent
[network]
hostname=rancor-room
EOF
# Who works here. Nobody in here may become root: that would open every drive.
id agent >/dev/null 2>&1 || useradd --create-home --shell /bin/bash --uid 1000 agent 2>/dev/null || useradd --create-home --shell /bin/bash agent
passwd --lock agent >/dev/null
for g in sudo admin wheel docker lxd; do gpasswd --delete agent "$g" >/dev/null 2>&1 || true; done
rm -f /etc/sudoers.d/*
install -d -o agent -g agent -m 755 /work
# The first start of Ubuntu asks for a user. There is one.
systemctl disable --now snapd.service snapd.socket unattended-upgrades.service wsl-pro.service >/dev/null 2>&1 || true
# WSL can put Linux windows onto the desktop of Windows and shares its clipboard, has a folder that all its systems share,
# and a line over which programs of Windows are started. None of it in here.
install -d /opt/rancor
cat > /opt/rancor/fence.sh <<'EOF'
#!/bin/sh
if mountpoint -q /mnt/wsl && [ -s /mnt/wsl/resolv.conf ]; then
  names=$(cat /mnt/wsl/resolv.conf)
  mount --make-private /mnt/wsl
  umount -l /mnt/wsl && chmod 755 /mnt/wsl && printf '%s\n' "$names" > /mnt/wsl/resolv.conf
fi
for m in /tmp/.X11-unix /mnt/wslg; do mountpoint -q $m && umount -l $m; done
chmod 700 /mnt/wslg /run/WSL
[ -d /tmp/.X11-unix ] || install -d -m 1777 /tmp/.X11-unix
true
EOF
chmod 755 /opt/rancor/fence.sh
cat > /etc/systemd/system/rancor-fence.service <<'EOF'
[Unit]
Description=Keeps the desktop of Windows out of the room
DefaultDependencies=no
After=local-fs.target systemd-tmpfiles-setup.service
Before=sysinit.target
[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/opt/rancor/fence.sh
[Install]
WantedBy=sysinit.target
EOF
systemctl enable rancor-fence.service >/dev/null 2>&1

say 10 Fetching the list of programs
apt-get update -q
say 15 Updates
apt-get upgrade -y -q --with-new-pkgs
say 40 Tools
apt-get install -y -q --no-install-recommends \
  ca-certificates curl git ripgrep jq unzip xz-utils build-essential python3 python3-venv python3-pip nodejs npm \
  tigervnc-standalone-server openbox xdotool wmctrl xauth x11-utils x11-xserver-utils x11-xkb-utils imagemagick xsel \
  dbus-x11 at-spi2-core python3-gi gir1.2-atspi-2.0 \
  fonts-noto-core fonts-noto-color-emoji fonts-liberation adwaita-icon-theme gtk2-engines-pixbuf \
  xterm mousepad

say 75 A browser
if ! command -v google-chrome >/dev/null; then
  t=$(mktemp -d)
  curl -fsSL -o "$t/chrome.deb" https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb
  chmod 755 "$t"; chmod 644 "$t/chrome.deb"
  apt-get install -y -q --no-install-recommends "$t/chrome.deb"
  rm -rf "$t"
fi

say 90 What Rancor needs in here
# These three are put behind this script by Rancor.
cat > /opt/rancor/room.py <<'ROOM_PY'
@room.py@
ROOM_PY
cat > /opt/rancor/openbox.xml <<'ROOM_XML'
@openbox.xml@
ROOM_XML
cat > /usr/local/bin/chrome <<'ROOM_SH'
@chrome.sh@
ROOM_SH
chmod 755 /opt/rancor/room.py /usr/local/bin/chrome
say 92 Tidying up
apt-get clean
say 100 Ready
