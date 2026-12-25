#!/bin/bash
# Installs a package, draws with it and takes it off again: packaging/try-linux.sh RenderCraft-0.3.2-linux-x86_64.deb 0.3.2
# For a container that is thrown away (as root), with the repository at hand for a model to draw.
set -euo pipefail
package=$(realpath "$1")
version=$2
room=$(realpath "$(dirname "$0")/../scene/room.sketchcraft")
files="/usr/bin/rendercraft /usr/share/applications/rendercraft.desktop /usr/share/icons/hicolor/256x256/apps/rendercraft.png /usr/share/rendercraft/package"
. /etc/os-release
echo "== $PRETTY_NAME"
# the second time is as with an update: over the one that's there
case "$ID" in
  ubuntu|debian)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    apt-get install -yq "$package"
    dpkg -i "$package"
    # (looked for in the package: a container leaves documents out)
    for doc in copyright NOTICES.txt; do dpkg-deb -c "$package" | grep "/usr/share/doc/rendercraft/$doc\$" >/dev/null; done
    off() { apt-get purge -yq rendercraft; }
    kind=deb ;;
  fedora)
    dnf install -yq --setopt=install_weak_deps=True "$package"
    rpm -U --replacepkgs "$package"
    off() { rpm -e rendercraft; }
    kind=rpm ;;
  opensuse*)
    zypper -nq install --recommends --allow-unsigned-rpm "$package"
    rpm -U --replacepkgs "$package"
    off() { rpm -e rendercraft; }
    kind=rpm ;;
  *) echo "what is $ID?"; exit 1 ;;
esac
if [ "$kind" = rpm ]; then
  for doc in copyright NOTICES.txt; do rpm -qlp "$package" | grep "/usr/share/doc/rendercraft/$doc\$" >/dev/null; done
fi
for f in $files; do test -s "$f"; done
[ "$(cat /usr/share/rendercraft/package)" = "$kind" ]
[ "$(rendercraft --version)" = "RenderCraft $version" ]
rendercraft "$room" --size 160x90 --samples 4 -o /tmp/room.png
test -s /tmp/room.png
off
for f in $files; do [ ! -e "$f" ] || { echo "$f was left behind"; exit 1; }; done
echo "== installed, drew the room, and gone again"
