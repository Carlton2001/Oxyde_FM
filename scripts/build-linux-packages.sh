#!/usr/bin/env bash
# Build Oxyde's RPM on Fedora, or its DEB or per-user archive on Ubuntu 24.04, in a podman
# container elsewhere. A package only runs on systems at least as recent as the one that
# built it: the archive takes the oldest supported glibc so that it runs on most systems.
set -euo pipefail

app_id=io.github.Carlton2001.Oxyde

usage() {
    printf 'Usage: bash scripts/build-linux-packages.sh (--rpm | --deb | --tar) [--offline] [--skip-build]\n'
    printf 'Writes to target/linux-packages/output. --offline reuses cached crates and keeps\n'
    printf 'the notices of the previous run, which needs every crate of every target.\n'
}

format=
offline=()
skip_build=false
for argument in "$@"; do
    case "$argument" in
        --rpm) format=rpm ;;
        --deb) format=deb ;;
        --tar) format=tar ;;
        --offline) offline=(--offline) ;;
        --skip-build) skip_build=true ;;
        --help|-h) usage; exit 0 ;;
        *) printf 'Unknown argument: %s\n' "$argument" >&2; usage >&2; exit 2 ;;
    esac
done
[[ -n $format ]] || { usage >&2; exit 2; }

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd -- "$root"

# The objects link against Ubuntu's libraries: they get a target folder of their own.
if [[ $format != rpm && $(. /etc/os-release; echo "$ID:$VERSION_ID") != ubuntu:24.04 ]]; then
    image=localhost/oxyde-build-ubuntu:24.04
    podman build -q -t "$image" packaging/linux/debian >/dev/null
    exec podman run --rm --userns=keep-id --security-opt label=disable -e HOME=/tmp \
        -e CARGO_TARGET_DIR=/src/target/ubuntu-24.04 \
        -v "$root:/src" -v oxyde-ubuntu-registry:/opt/cargo/registry:U -v oxyde-ubuntu-git:/opt/cargo/git:U \
        -w /src "$image" bash scripts/build-linux-packages.sh "$@"
fi

target=${CARGO_TARGET_DIR:-$root/target}
work=$target/linux-packages
stage=$work/stage-$format
output=$root/target/linux-packages/output
notices=$work/THIRD-PARTY-NOTICES.md
version=$(cargo metadata --locked --no-deps --format-version 1 "${offline[@]}" | python3 -c '
import json, sys
metadata = json.load(sys.stdin)
[version] = {p["version"] for p in metadata["packages"] if p["id"] in metadata["workspace_members"]}
print(version)')
commit_time=$(git -c safe.directory='*' log -1 --format=%ct 2>/dev/null || date +%s)
date=$(date -u -d "@$commit_time" +%F)
maintainer='Carlton2001 <carlton2001@gmail.com>'

if ! $skip_build; then
    # The application and the two workers that run on Linux; the image worker is empty here.
    # One command: Cargo unifies the features of the packages it builds together.
    cargo build --locked --release "${offline[@]}" \
        -p oxyde -p oxyde-archive-io-worker -p oxyde-archive-list-worker \
        --bin oxyde --bin oxyde-archive-io-worker --bin oxyde-archive-list-worker
fi
if [[ ${#offline[@]} -eq 0 || ! -s $notices ]]; then
    mkdir -p "$work"
    python3 -I scripts/linux-third-party-notices.py "$notices"
fi

rm -rf "$stage"
# Packages install under /usr; the archive is one folder that install.sh places as a whole.
archive_name=oxyde-$version-x86_64-linux
case $format in
    tar) prefix=$stage/$archive_name ;;
    *) prefix=$stage/usr ;;
esac
install -d "$prefix/bin"
for binary in oxyde oxyde-archive-io-worker oxyde-archive-list-worker; do
    install -m 755 -s "$target/release/$binary" "$prefix/bin/$binary"
done
install -Dm 644 "packaging/linux/$app_id.desktop" "$prefix/share/applications/$app_id.desktop"
install -Dm 644 assets/icons/logo_oxyde.svg "$prefix/share/icons/hicolor/scalable/apps/$app_id.svg"
for icon in packaging/linux/icons/*/"$app_id.png"; do
    size=$(basename "$(dirname "$icon")")
    install -Dm 644 "$icon" "$prefix/share/icons/hicolor/$size/apps/$app_id.png"
done
install -d "$prefix/share/metainfo"
sed -e "s/@VERSION@/$version/" -e "s/@DATE@/$date/" "packaging/linux/$app_id.metainfo.xml" \
    > "$prefix/share/metainfo/$app_id.metainfo.xml"
chmod 644 "$prefix/share/metainfo/$app_id.metainfo.xml"

desktop-file-validate "$prefix/share/applications/$app_id.desktop"
appstreamcli validate --no-net "$prefix/share/metainfo/$app_id.metainfo.xml"

licenses() {
    install -Dm 644 "$notices" "$1/THIRD-PARTY-NOTICES.md"
    install -m 644 licenses/dependencies/*.txt "$1"
    for notice in README.md PowerShell-NOTICES.txt bat-LICENSE-MIT.txt two-face-NOTICES.md Oniguruma-LICENSE.txt; do
        install -Dm 644 "vendor/mden-syntax/notices/$notice" "$1/syntaxes/$notice"
    done
}

mkdir -p "$output"
case $format in
    rpm)
        licenses "$stage/usr/share/licenses/oxyde"
        install -m 644 LICENSE "$stage/usr/share/licenses/oxyde/LICENSE"
        rpmbuild -bb packaging/linux/oxyde.spec \
            --define "_topdir $work/rpmbuild" \
            --define "_rpmdir $output" \
            --define "_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" \
            --define "oxyde_stage $stage" \
            --define "oxyde_version $version" \
            --define "oxyde_license $(python3 -I scripts/rpm-license.py)" \
            --define "oxyde_date $(LC_ALL=C date -u -d "@$commit_time" '+%a %b %d %Y')"
        package=oxyde-$version-1$(rpm --eval '%{?dist}').x86_64.rpm
        if command -v rpmlint >/dev/null; then
            rpmlint "$output/$package" || true
        fi
        ;;
    deb)
        licenses "$stage/usr/share/doc/oxyde"
        install -m 644 packaging/linux/debian/copyright "$stage/usr/share/doc/oxyde/copyright"
        printf 'oxyde (%s-1) unstable; urgency=medium\n\n  * Oxyde %s; release notes in the AppStream metadata.\n\n -- %s  %s\n' \
            "$version" "$version" "$maintainer" "$(LC_ALL=C date -u -R -d "@$commit_time")" \
            | gzip -9n > "$stage/usr/share/doc/oxyde/changelog.Debian.gz"
        chmod 644 "$stage/usr/share/doc/oxyde/changelog.Debian.gz"
        install -Dm 644 "packaging/linux/apparmor/$app_id" "$stage/etc/apparmor.d/$app_id"
        # dpkg-shlibdeps insists on reading a source package's control file.
        shlibs=$work/shlibs
        rm -rf "$shlibs"
        install -d "$shlibs/debian" "$stage/DEBIAN"
        printf 'Source: oxyde\n\nPackage: oxyde\nArchitecture: amd64\n' > "$shlibs/debian/control"
        depends=$(cd "$shlibs" && dpkg-shlibdeps -O "$stage/usr/bin/oxyde" \
            "$stage/usr/bin/oxyde-archive-io-worker" "$stage/usr/bin/oxyde-archive-list-worker")
        depends=${depends#shlibs:Depends=}
        size=$(du -sk --exclude=DEBIAN "$stage" | cut -f 1)
        # '#' as delimiter: alternatives in Depends use '|'.
        sed -e "s#@VERSION@#$version-1#" -e "s#@SIZE@#$size#" -e "s#@DEPENDS@#$depends#" \
            -e "s#@MAINTAINER@#$maintainer#" packaging/linux/debian/control > "$stage/DEBIAN/control"
        install -m 644 packaging/linux/debian/conffiles "$stage/DEBIAN/conffiles"
        install -m 755 packaging/linux/debian/postinst packaging/linux/debian/prerm "$stage/DEBIAN"
        package=oxyde_$version-1_amd64.deb
        SOURCE_DATE_EPOCH=$commit_time dpkg-deb --root-owner-group -Zxz --build "$stage" "$output/$package"
        # Warnings are reported; an error tag stops the build.
        lintian --fail-on error --tag-display-limit 0 "$output/$package"
        ;;
    tar)
        licenses "$prefix/share/licenses"
        install -m 644 LICENSE "$prefix/share/licenses/LICENSE"
        sed "s/^release_version=@VERSION@$/release_version=$version/" packaging/linux/install.sh > "$prefix/install.sh"
        chmod 755 "$prefix/install.sh"
        package=$archive_name.tar.gz
        tar -C "$stage" --sort=name --mtime="@$commit_time" --owner=0 --group=0 --numeric-owner \
            -cf - "$archive_name" | gzip -9n > "$output/$package"
        # The installer published beside the archive, for curl | bash.
        install -m 755 "$prefix/install.sh" "$output/install.sh"
        (cd "$output" && sha256sum install.sh > install.sh.sha256)
        ;;
esac
(cd "$output" && sha256sum "$package" > "$package.sha256")
printf '%s\n' "$output/$package"
