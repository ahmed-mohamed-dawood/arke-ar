#!/bin/sh
# The program's name, applied to a fresh base.
#
# Our work sits on top of upstream, so that an update can be taken and our own commits
# re-applied over it. The name is the one change that touches many files for one reason, so it is
# kept as a script instead of a diff to rebase: after bringing the tree to a new upstream version,
# run this and the name is back where it was, without a conflict to settle.
#
# What it changes: the binary, the exe's name wherever the code writes it, and every text a person
# reads. What it leaves alone: the crate and the library names (atheer-app, atheer_app), the registry
# keys, the COM class, the data folder (%LOCALAPPDATA%\Atheer), and the comments.
#
# Idempotent: running it twice changes nothing the second time.

set -eu
cd "$(dirname "$0")/.."

OLD=atheer
NEW=atheer

# 1. The binary.
sed -i "s/^name = \"$OLD\"\$/name = \"$NEW\"/" crates/app/Cargo.toml

# 2. The exe's name, wherever the code writes it.
grep -rl --include='*.rs' --include='*.toml' --include='*.yml' --include='*.iss' \
    --include='*.nsi' --include='*.ps1' --include='*.hbs' --include='*.rc' \
    -e "$OLD\.exe" -e "$OLD-0\." crates tools installer .github docs packaging 2>/dev/null |
    xargs -r sed -i "s/$OLD\.exe/$NEW.exe/g; s/Atheer\.exe/Atheer.exe/g"

# 3. The name in the texts, but not inside a path: `\Programs\Atheer` stays, `Atheer` becomes `Atheer`.
for f in crates/app/locales/*.yml crates/app/atheer.rc; do
    perl -pi -e "s/(?<!\\\\)Atheer/Atheer/g" "$f"
done

# 4. The marks: the brand files are named after the program.
if [ -f crates/app/assets/brand/$OLD.svg ]; then
    for f in svg small.svg ico 32.png 96.png; do
        [ -f "crates/app/assets/brand/$OLD$f" ] &&
            mv "crates/app/assets/brand/$OLD$f" "crates/app/assets/brand/$NEW$f"
    done
    grep -rl --include='*.rs' "assets/brand/$OLD" crates | xargs -r sed -i "s|assets/brand/$OLD|assets/brand/$NEW|g"
fi

# 5. The version resource and the About page's title.
sed -i "s/\"$OLD\"/\"Atheer\"/g" crates/app/atheer.rc 2>/dev/null || true

# 6. What the build calls the program: the cargo target, and the names of what it packages and
#    uploads. The package, the crates and the upstream repositories keep their names (`atheer-app`,
#    `atheer-video-host`, `atheer-lang`, `Koimsurai/atheer-packages`), so only the program's own name
#    and the versioned artifacts it makes are touched.
BUILD_FILES="tools/xtask/src/main.rs installer/atheer.iss packaging/linux/README.md"
for f in .github/workflows/*.yml packaging/linux/*.sh packaging/linux/*.yaml; do
    if [ -f "$f" ]; then
        BUILD_FILES="$BUILD_FILES $f"
    fi
done
# shellcheck disable=SC2086
sed -i \
    -e "s/--bin $OLD\([^-A-Za-z0-9_]\)/--bin $NEW\1/g" \
    -e "s/$OLD-{version}/$NEW-{version}/g" \
    -e "s/$OLD-<version>/$NEW-<version>/g" \
    -e "s/$OLD-0\./$NEW-0./g" \
    -e "s/$OLD-setup\.exe/$NEW-setup.exe/g" \
    -e "s/$OLD-arm64/$NEW-arm64/g" \
    -e "s|dist/$OLD-|dist/$NEW-|g" \
    -e "s|release/$OLD\b|release/$NEW|g" \
    $BUILD_FILES 2>/dev/null || true

# 7. Check that nothing still names the old target. The name reaches more places than the files
#    above: a build script's `rustc-link-arg-bin` instruction and the cargo command line both name
#    the target, and Cargo stops the build when either names one the package does not have. This
#    step fails loudly instead of leaving a broken tree.
BIN=$(sed -n '/^\[\[bin\]\]/,/^\[/s/^name = "\(.*\)"$/\1/p' crates/app/Cargo.toml | head -n 1)
[ -n "$BIN" ] || { echo "brand: crates/app/Cargo.toml has no [[bin]] name" >&2; exit 1; }

# `{bin}` is the target's name read from the manifest at build time, which is never stale.
stale=$(grep -rhoE 'rustc-link-arg-bin=[^=]+' --include='build.rs' crates/ tools/ 2>/dev/null |
    cut -d= -f2 | sort -u | grep -v '^{' | grep -vx "$BIN" || true)
[ -z "$stale" ] || {
    echo "brand: a build script names a target the package has no [[bin]] for: $stale" >&2
    exit 1
}

stale=$(grep -rhoE '\-\-bin [A-Za-z0-9_-]+' tools/xtask/src .github/workflows packaging 2>/dev/null |
    awk '{print $2}' | sort -u | grep -vx -e "$BIN" -e 'atheer-video-host' || true)
[ -z "$stale" ] || {
    echo "brand: a build command names a target the package has no [[bin]] for: $stale" >&2
    exit 1
}

# 8. The names of the files a release ships, wherever the code builds one out of a version:
#    `atheer-<version>.exe`, its notes and changelogs, and the program inside a Linux tarball. The
#    update check looks a release up by exactly these names, so a name left as it was means an
#    update that is never found (or a download that 404s) rather than an error anyone sees.
grep -rl --include='*.rs' \
    -e "$OLD-{version}" -e "$OLD-{number}" -e "$OLD-<version>" -e "$OLD-0\." -e "$OLD\.app" \
    crates 2>/dev/null |
    xargs -r sed -i \
        -e "s/$OLD-{version}/$NEW-{version}/g" \
        -e "s/$OLD-{number}/$NEW-{number}/g" \
        -e "s/$OLD-<version>/$NEW-<version>/g" \
        -e "s/$OLD-0\./$NEW-0./g" \
        -e "s/$OLD\.app/$NEW.app/g"

echo "the program is $NEW"
