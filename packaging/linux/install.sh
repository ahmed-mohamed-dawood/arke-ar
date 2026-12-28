#!/bin/sh
# Installs Atheer for the current user, without root:
#
#   curl -fsSL https://github.com/ahmed-mohamed-dawood/atheer/releases/latest/download/install.sh | sh
#
# - the program in ~/.local/atheer.app, started by ~/.local/bin/atheer
# - Atheer in the application menu: its entry and icons under ~/.local/share
#
# Run it again to update or repair; Atheer also updates itself from the same tarball (Settings ›
# Updates). `sh install.sh --uninstall` takes all of it away again (settings stay).
#
# Or, with --package, for the whole system through its package manager (apt, dnf, zypper or
# pacman, with sudo), which then keeps Atheer up to date:
#
#   curl -fsSL https://github.com/ahmed-mohamed-dawood/atheer/releases/latest/download/install.sh | sh -s -- --package
#
# That adds Atheer's signed package repository (github.com/Koimsurai/atheer-packages), trusting its
# key only if it is the one named below, and installs the package `atheer`.
#
# ATHEER_VERSION=0.13.0-rc.1  install that release instead of the newest one with Linux files
# ATHEER_CHANNEL=stable|rc    with --package: the repository's channel (stable once it has Atheer for
#                           Linux, else rc)
# ATHEER_BUNDLE_PATH=<file>   install this tarball (atheer-<version>-linux-<arch>.tar.gz) instead of
#                           downloading one
#
# Modelled on Zed's script/install.sh.
set -eu

repo=ahmed-mohamed-dawood/atheer
app_id=io.github.koimsurai.Atheer
packages_site=https://koimsurai.github.io/atheer-packages
# The key the package repositories are signed with (Koimsurai/atheer-packages' README), and the
# SHA-256 of its file there (atheer-packages.asc), checked before the key is trusted.
packages_key=2FFEA06ABAA89FB7BBD3D4A1279086394A167098
packages_key_sha256=429e128ad2ec9f062f946633089797b7e72fe87c088e31dcec64c68c1cf578b2

main() {
    if [ "$(uname -s)" != Linux ]; then
        fail "this installer is for Linux; for Windows see https://github.com/$repo#download"
    fi
    [ -n "${HOME:-}" ] || fail "HOME is not set"
    local_dir="$HOME/.local"
    app="$local_dir/atheer.app"
    bin_dir="$local_dir/bin"
    data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
    case "$data_home" in /*) ;; *) data_home="$HOME/.local/share" ;; esac
    entry="$data_home/applications/$app_id.desktop"

    case "${1:-}" in
        --uninstall)
            uninstall
            return
            ;;
        --package)
            install_package
            return
            ;;
        "") ;;
        *) fail "unknown option $1 (they are --package and --uninstall)" ;;
    esac

    case "$(uname -m)" in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        *) fail "Atheer isn't built for $(uname -m) yet (x86_64 and aarch64 are)" ;;
    esac

    mkdir -p "$local_dir"
    # Unpacked next to where it goes, so putting it in place is a rename, not a copy.
    work=$(mktemp -d "$local_dir/.atheer-install.XXXXXX")
    trap 'rm -rf "$work"' EXIT INT TERM

    if [ -n "${ATHEER_BUNDLE_PATH:-}" ]; then
        tarball=$ATHEER_BUNDLE_PATH
        [ -f "$tarball" ] || fail "$tarball not found"
    else
        tarball="$work/atheer.tar.gz"
        download_release
    fi

    mkdir "$work/unpacked"
    tar -xzf "$tarball" -C "$work/unpacked"
    [ -x "$work/unpacked/atheer.app/bin/atheer" ] || fail "$tarball has no atheer.app/bin/atheer"

    # The new copy goes in by two renames; the old one (Atheer may be running from it) goes after.
    if [ -e "$app" ]; then
        mv "$app" "$work/previous"
    fi
    if ! mv "$work/unpacked/atheer.app" "$app"; then
        [ -e "$work/previous" ] && mv "$work/previous" "$app"
        fail "could not put Atheer in $app"
    fi

    mkdir -p "$bin_dir"
    ln -sfn "$app/bin/atheer" "$bin_dir/atheer"
    install_menu_entry

    if version=$("$app/bin/atheer" --version 2>/dev/null); then
        echo "Installed ${version#atheer } in $app"
    else
        echo "Installed Atheer in $app, but it doesn't start here yet: it needs libraries every" >&2
        echo "desktop has (xcb, xkbcommon, xkbcommon-x11; see" >&2
        echo "https://github.com/$repo/blob/main/packaging/linux/README.md)." >&2
    fi
    case ":${PATH:-}:" in
        *":$bin_dir:"*) echo "Start it from the application menu, or run: atheer" ;;
        *)
            echo "Start it from the application menu, or run: $bin_dir/atheer"
            echo "($bin_dir isn't on your PATH; add it there to run plain \`atheer\`.)"
            ;;
    esac
}

fail() {
    echo "install.sh: $*" >&2
    exit 1
}

# Downloads the tarball for this machine and checks it against its published SHA-256.
download_release() {
    if [ -n "${ATHEER_VERSION:-}" ]; then
        version=${ATHEER_VERSION#v}
    else
        version=$(newest_linux_release) || fail "found no release with Linux files for $arch"
    fi
    url="https://github.com/$repo/releases/download/v$version/atheer-$version-linux-$arch.tar.gz"
    echo "Downloading $url"
    fetch "$url" "$tarball"
    fetch "$url.sha256" "$work/atheer.tar.gz.sha256"
    expected=$(cut -d ' ' -f 1 <"$work/atheer.tar.gz.sha256")
    [ "$expected" = "$(sha256_of "$tarball")" ] || fail "the download doesn't match its SHA-256 (try again)"
}

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    else
        fail "no sha256sum or shasum to check the download with"
    fi
}

# The newest stable release with this machine's tarball, or the newest RC with it while no stable
# release has one: until Linux leaves preview, stable releases are for Windows alone
# (packaging/linux/README.md). The API lists the releases newest first, on one line.
newest_linux_release() {
    fetch "https://api.github.com/repos/$repo/releases?per_page=100" "$work/releases.json"
    found=$(tr ',' '\n' <"$work/releases.json" |
        sed -n "s|.*/releases/download/v\([^/\"]*\)/atheer-\1-linux-$arch\.tar\.gz\".*|\1|p")
    stable=$(printf '%s\n' "$found" | grep -v -e - | head -n 1)
    rc=$(printf '%s\n' "$found" | grep -e '-rc\.[0-9][0-9]*$' | head -n 1)
    if [ -n "$stable" ]; then
        echo "$stable"
    elif [ -n "$rc" ]; then
        echo "Linux is in preview: installing the release candidate $rc" >&2
        echo "$rc"
    else
        return 1
    fi
}

fetch() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --proto '=https' --tlsv1.2 -o "$2" "$1" || fail "downloading $1 failed"
    elif command -v wget >/dev/null 2>&1; then
        wget -q --https-only -O "$2" "$1" || fail "downloading $1 failed"
    else
        fail "curl or wget is needed to download Atheer"
    fi
}

# The menu entry Atheer ships (`atheer --desktop-entry`, Exec=atheer) with the full path to this copy,
# since ~/.local/bin is often not on the PATH a desktop session starts programs with; the icons
# where the icon theme looks for the user's own.
install_menu_entry() {
    for icon in "$app"/share/icons/hicolor/*/apps/"$app_id".*; do
        [ -f "$icon" ] || continue
        relative=${icon#"$app/share/"}
        mkdir -p "$(dirname "$data_home/$relative")"
        cp -f "$icon" "$data_home/$relative"
    done
    mkdir -p "$data_home/applications"
    program=$(exec_word "$app/bin/atheer")
    while IFS= read -r line || [ -n "$line" ]; do
        case "$line" in
            "Exec=atheer" | "Exec=atheer "*) printf 'Exec=%s%s\n' "$program" "${line#Exec=atheer}" ;;
            *) printf '%s\n' "$line" ;;
        esac
    done <"$app/share/applications/$app_id.desktop" >"$entry.tmp"
    mv "$entry.tmp" "$entry"
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$data_home/applications" >/dev/null 2>&1 || true
    fi
    refresh_icon_cache
}

# Brings the cache of the user's icons up to date where there is one: a desktop that is running
# reads the icons from it alone, so it doesn't see the ones just copied or removed (#1704). Where
# there is none it reads the folders, and making one here would go stale with the next program's
# icons. `-t`: the user's folder has no index.theme of its own.
refresh_icon_cache() {
    if [ -f "$data_home/icons/hicolor/icon-theme.cache" ] &&
        command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$data_home/icons/hicolor" >/dev/null 2>&1 || true
    fi
}

# A path as one word of an Exec line (Desktop Entry spec): quoted when it has a character the
# spec reserves, `%` doubled, and the backslashes of the quoting escaped once more for the file.
exec_word() {
    case "$1" in
        *[!A-Za-z0-9_./+@-]*)
            printf '"%s"' "$(printf '%s' "$1" | sed -e 's/[\\"`$]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')"
            ;;
        *) printf '%s' "$1" ;;
    esac
}

# --package: adds Atheer's package repository for the system's package manager and installs `atheer`
# from it, so the package manager updates it from then on.
install_package() {
    if [ "$(id -u)" -eq 0 ]; then
        sudo=
    elif command -v sudo >/dev/null 2>&1; then
        sudo=sudo
    else
        fail "--package installs for the whole system: run it as root, or install sudo"
    fi
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT INT TERM

    # Which channels have Atheer, before anything on the system changes.
    fetch "$packages_site/state.txt" "$work/state.txt"
    channel=${ATHEER_CHANNEL:-}
    case "$channel" in
        "")
            if grep -q '^stable v' "$work/state.txt"; then
                channel=stable
            else
                echo "Linux is in preview: using the release candidates' channel" >&2
                channel=rc
            fi
            ;;
        stable | rc) ;;
        *) fail "ATHEER_CHANNEL is stable or rc, not $channel" ;;
    esac
    if ! grep -q "^$channel v" "$work/state.txt"; then
        if [ "$channel" = stable ]; then
            fail "the stable channel has no Atheer for Linux yet (it is in preview): use ATHEER_CHANNEL=rc"
        fi
        fail "the package repositories have no Atheer for Linux yet"
    fi

    key="$work/atheer-packages.asc"
    fetch "$packages_site/atheer-packages.asc" "$key"
    [ "$(sha256_of "$key")" = "$packages_key_sha256" ] ||
        fail "the repository's key isn't the one this script trusts; not adding it"

    if command -v apt-get >/dev/null 2>&1; then
        $sudo install -d -m 755 /etc/apt/keyrings
        $sudo install -m 644 "$key" /etc/apt/keyrings/atheer.asc
        printf 'Types: deb\nURIs: %s/deb\nSuites: %s\nComponents: main\nSigned-By: /etc/apt/keyrings/atheer.asc\n' \
            "$packages_site" "$channel" | $sudo tee /etc/apt/sources.list.d/atheer.sources >/dev/null
        $sudo apt-get update
        $sudo apt-get install -y atheer
    elif command -v zypper >/dev/null 2>&1; then
        $sudo rpm --import "$key"
        $sudo zypper --non-interactive removerepo "atheer-$channel" >/dev/null 2>&1 || true
        $sudo zypper --non-interactive addrepo "$packages_site/rpm/atheer-$channel.repo"
        $sudo zypper --non-interactive refresh "atheer-$channel"
        $sudo zypper --non-interactive install atheer
    elif command -v dnf >/dev/null 2>&1; then
        $sudo rpm --import "$key"
        fetch "$packages_site/rpm/atheer-$channel.repo" "$work/atheer.repo"
        $sudo install -m 644 "$work/atheer.repo" "/etc/yum.repos.d/atheer-$channel.repo"
        $sudo dnf install -y atheer
    elif command -v pacman >/dev/null 2>&1; then
        $sudo pacman-key --add "$key"
        $sudo pacman-key --lsign-key "$packages_key"
        if ! grep -q 'atheer-packages' /etc/pacman.conf; then
            printf '\n[atheer]\nServer = %s/arch/%s/$arch\n' "$packages_site" "$channel" |
                $sudo tee -a /etc/pacman.conf >/dev/null
        fi
        $sudo pacman -Sy --noconfirm atheer
    else
        fail "found no apt, dnf, zypper or pacman; run this without --package to install for yourself"
    fi

    echo "Installed Atheer through the package manager, from the $channel channel; it updates Atheer from now on."
    if [ -e "$HOME/.local/atheer.app" ]; then
        echo "An Atheer installed for you alone is still in ~/.local/atheer.app: \`sh install.sh --uninstall\` removes it."
    fi
}

uninstall() {
    if [ -L "$bin_dir/atheer" ] && [ "$(readlink "$bin_dir/atheer")" = "$app/bin/atheer" ]; then
        rm -f "$bin_dir/atheer"
    fi
    rm -f "$entry"
    rm -f "$data_home"/icons/hicolor/*/apps/"$app_id".*
    rm -rf "$app"
    if command -v update-desktop-database >/dev/null 2>&1 && [ -d "$data_home/applications" ]; then
        update-desktop-database "$data_home/applications" >/dev/null 2>&1 || true
    fi
    refresh_icon_cache
    echo "Removed Atheer from $app (your settings in ~/.config/atheer stay)"
}

main "$@"
