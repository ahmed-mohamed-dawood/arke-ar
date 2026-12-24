#!/bin/sh
# The program's name, applied to a fresh base.
#
# Our work sits on top of upstream, so that an update can be taken and our own commits
# re-applied over it. The name is the one change that touches many files for one reason, so it is
# kept as a script instead of a diff to rebase: after bringing the tree to a new upstream version,
# run this and the name is back where it was, without a conflict to settle.
#
# What it changes: the binary, the exe's name wherever the code writes it, and every text a person
# reads. What it leaves alone: the crate and the library names (arke-app, arke_app), the registry
# keys, the COM class, the data folder (%LOCALAPPDATA%\Arke), and the comments.
#
# Idempotent: running it twice changes nothing the second time.

set -eu
cd "$(dirname "$0")/.."

OLD=arke
NEW=atheer

# 1. The binary.
sed -i "s/^name = \"$OLD\"\$/name = \"$NEW\"/" crates/app/Cargo.toml

# 2. The exe's name, wherever the code writes it.
grep -rl --include='*.rs' --include='*.toml' --include='*.yml' --include='*.iss' \
    --include='*.nsi' --include='*.ps1' --include='*.hbs' --include='*.rc' \
    -e "$OLD\.exe" -e "$OLD-0\." crates tools installer .github docs packaging 2>/dev/null |
    xargs -r sed -i "s/$OLD\.exe/$NEW.exe/g; s/Arke\.exe/Atheer.exe/g"

# 3. The name in the texts, but not inside a path: `\Programs\Arke` stays, `Arke` becomes `Atheer`.
for f in crates/app/locales/*.yml crates/app/arke.rc; do
    perl -pi -e "s/(?<!\\\\)Arke/Atheer/g" "$f"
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
sed -i "s/\"$OLD\"/\"Atheer\"/g" crates/app/arke.rc 2>/dev/null || true

# 6. What the build calls the program: the cargo target, and the names of what it packages and
#    uploads. The package, the crates and the upstream repositories keep their names (`arke-app`,
#    `arke-video-host`, `arke-lang`, `Koimsurai/arke-packages`), so only the program's own name
#    and the versioned artifacts it makes are touched.
BUILD_FILES="tools/xtask/src/main.rs installer/arke.iss packaging/linux/README.md"
for f in .github/workflows/*.yml packaging/linux/*.sh packaging/linux/*.yaml; do
    if [ -f "$f" ]; then
        BUILD_FILES="$BUILD_FILES $f"
    fi
done
# shellcheck disable=SC2086
sed -i \
    -e "s/--bin $OLD\b/--bin $NEW/g" \
    -e "s/$OLD-{version}/$NEW-{version}/g" \
    -e "s/$OLD-<version>/$NEW-<version>/g" \
    -e "s/$OLD-0\./$NEW-0./g" \
    -e "s/$OLD-setup\.exe/$NEW-setup.exe/g" \
    -e "s/$OLD-arm64/$NEW-arm64/g" \
    -e "s|dist/$OLD-|dist/$NEW-|g" \
    -e "s|release/$OLD\b|release/$NEW|g" \
    $BUILD_FILES 2>/dev/null || true

echo "the program is $NEW"
