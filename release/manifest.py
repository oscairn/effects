#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Assembles a release in <dist> (which holds oscairn-effects-<platform>.clap files): licenses/ and licenses.tar.gz,
deterministic layouts.zip (paths relative to Layouts/), deterministic Format 4 asset part zips from ASSET_PARTS
(paths relative to the repository root), and oscairn-release.json (format oscairn.plugin-release 1, with RFC 0043's
opensStateFrom claims). Usage: release/manifest.py <tag> <dist> <sdk checkout>, the checkout being oscairn/oscairn
at the commit Cargo.toml pins (cargo's git checkout, or a clone)."""
import hashlib, json, os, re, shlex, shutil, subprocess, sys, tarfile, zipfile

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EPOCH = (1980, 1, 1, 0, 0, 0)
PLATFORMS = {"linux-arm64", "linux-x86_64", "macos-arm64", "macos-x86_64", "windows-x86_64"}


def conf():
    c = {}
    with open(os.path.join(root, "release", "release.conf"), encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line and not line.startswith("#"):
                k, v = line.split("=", 1)
                c[k] = shlex.split(v)[0] if v else ""
    return c


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def dotted(v):
    return tuple(int(x) for x in v.split("."))


def write_deterministic_zip(out, entries):
    """Write (arcname, full_path) pairs into a deterministic zip archive."""
    entries = sorted(entries, key=lambda item: item[0])
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for arcname, full in entries:
            info = zipfile.ZipInfo(arcname, EPOCH)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            with open(full, "rb") as f:
                z.writestr(info, f.read())


def walk_regular_files(base_dir, rel_to):
    entries = []
    for dirpath, dirnames, filenames in os.walk(base_dir):
        dirnames[:] = sorted(d for d in dirnames if not d.startswith("."))
        for name in sorted(filenames):
            if name.startswith("."):
                continue
            full = os.path.join(dirpath, name)
            if os.path.islink(full) or not os.path.isfile(full):
                continue
            rel = os.path.relpath(full, rel_to).replace(os.sep, "/")
            entries.append((rel, full))
    entries.sort(key=lambda item: item[0])
    return entries


def asset_parts(c):
    raw = c.get("ASSET_PARTS", "").strip()
    if not raw:
        return []
    out = []
    for entry in raw.split(";"):
        entry = entry.strip()
        if not entry:
            continue
        parts = entry.split(None, 4)
        if len(parts) < 4:
            sys.exit(f'manifest.py: ASSET_PARTS entry {entry!r} must be "<id> <version> <folder> <plugin_id> [name]"')
        asset_id, version, folder, plugin_id = parts[:4]
        name = parts[4] if len(parts) == 5 else f"{c['PACKAGE_NAME']} {folder.lower()}"
        out.append({"id": asset_id, "version": version, "folder": folder, "plugin": plugin_id, "name": name, "file": f"{asset_id}-{version}.zip"})
    return out


def pack_asset_part(part, dist):
    """Zip <folder> deterministically as <dist>/<id>-<version>.zip with paths relative to repo root."""
    folder = part["folder"]
    folder_path = os.path.join(root, folder)
    if not os.path.isdir(folder_path):
        sys.exit(f"manifest.py: ASSET_PARTS folder {folder!r} not found in {root}")
    entries = walk_regular_files(folder_path, root)
    if not entries:
        sys.exit(f"manifest.py: ASSET_PARTS folder {folder!r} has no files")
    if folder.startswith("Models"):
        for rel, full in entries:
            if not rel.endswith(".json"):
                sys.exit(f"manifest.py: {folder!r} must hold only .json model files (found {rel})")
            with open(full, encoding="utf-8") as f:
                data = json.load(f)
            if not isinstance(data, dict) or data.get("kind") != "org.oscairn.rotary/model" or data.get("version") != 1:
                sys.exit(f"manifest.py: {rel} is not a version 1 org.oscairn.rotary/model")
    out = os.path.join(dist, part["file"])
    write_deterministic_zip(out, entries)
    return {"id": part["id"], "version": part["version"], "name": part["name"], "file": part["file"], "sha256": sha256(out), "size": os.path.getsize(out)}


def pack_layouts(dist):
    """Zip Layouts/ deterministically as <dist>/layouts.zip with paths relative to Layouts/ (no Layouts/ prefix)."""
    layouts_dir = os.path.join(root, "Layouts")
    if not os.path.isdir(layouts_dir):
        return None
    entries = walk_regular_files(layouts_dir, layouts_dir)
    if not entries:
        return None
    out = os.path.join(dist, "layouts.zip")
    write_deterministic_zip(out, entries)
    return {"file": "layouts.zip", "sha256": sha256(out), "size": os.path.getsize(out)}


def clap_version(sdk):
    sdk_lib = os.path.join(sdk, "sdk", "rust", "oscairn-plugin", "src", "lib.rs")
    with open(sdk_lib, encoding="utf-8") as f:
        text = f.read()
    m = re.search(r"CLAP_VERSION\b[^=]*=\s*[^\{]*\{\s*major:\s*(\d+),\s*minor:\s*(\d+),\s*revision:\s*(\d+)", text)
    if not m:
        sys.exit(f"manifest.py: could not read CLAP_VERSION from {sdk_lib}")
    return f"{m.group(1)}.{m.group(2)}.{m.group(3)}"


def plugins():
    """Each plugin's descriptor (id, name, version) in plugin/src."""
    found = {}
    for name in sorted(os.listdir(os.path.join(root, "plugin", "src"))):
        path = os.path.join(root, "plugin", "src", name)
        if not os.path.isfile(path) or not name.endswith(".rs"):
            continue
        with open(path, encoding="utf-8") as f:
            src = f.read()
        for d in re.finditer(r'Descriptor \{\s*id: c"([^"]+)",\s*name: c"([^"]+)",.*?version: c"([^"]+)"', src, re.S):
            found[d.group(1)] = {"format": "clap", "id": d.group(1), "version": d.group(3), "name": d.group(2), "kind": "effect"}
    return list(found.values())


def main(tag, dist, sdk):
    c = conf()
    lic = os.path.join(dist, "licenses")
    os.makedirs(lic, exist_ok=True)
    files = [(os.path.join(root, p), n) for p, n in (x.split("=") for x in c["LICENSE_FILES"].split())]
    files += [(os.path.join(sdk, p), n) for p, n in (x.split("=") for x in c["SDK_LICENSE_FILES"].split())]
    for src, name in files:
        shutil.copy(src, os.path.join(lic, name))
    with tarfile.open(os.path.join(dist, "licenses.tar.gz"), "w:gz") as t:
        t.add(lic, arcname="licenses")
    claims = dict(p.split("=", 1) for p in c.get("OPENS_STATE_FROM", "").split())
    rows = plugins()
    by_id = {p["id"]: p for p in rows}
    for p in rows:
        if p["id"] in claims:
            p["opensStateFrom"] = claims.pop(p["id"])
    problems = [f"OPENS_STATE_FROM names {sorted(claims)}, not plugins of this package"] if claims else []
    for p in rows:
        if "opensStateFrom" in p and dotted(p["opensStateFrom"]) > dotted(p["version"]):
            problems.append(f"{p['id']}: opensStateFrom {p['opensStateFrom']} is newer than its version {p['version']}")

    parts = asset_parts(c)
    for part in parts:
        if part["plugin"] not in by_id:
            problems.append(f"ASSET_PARTS plugin {part['plugin']!r} not in package plugins")
        else:
            by_id[part["plugin"]].setdefault("assets", []).append({"id": part["id"], "version": part["version"]})

    builds = []
    for f in sorted(os.listdir(dist)):
        m = re.fullmatch(re.escape(c["NAME"]) + r"-(.+)\.clap", f)
        if m:
            platform = m.group(1)
            if platform not in PLATFORMS:
                problems.append(f"{f}: platform {platform!r} is not in accepted set")
                continue
            path = os.path.join(dist, f)
            builds.append({"platform": platform, "file": f, "sha256": sha256(path), "size": os.path.getsize(path)})
    if not builds:
        problems.append("no builds in " + dist)
    revision = subprocess.run(["git", "-C", root, "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    manifest = {
        "format": "oscairn.plugin-release",
        "version": 1,
        "package": {"id": c["PACKAGE_ID"], "version": c["PACKAGE_VERSION"], "name": c["PACKAGE_NAME"], "summary": c["PACKAGE_SUMMARY"]},
        "plugins": rows,
        "builds": builds,
        "source": {"url": c["SOURCE_URL"], "revision": revision, "tag": tag},
        "license": c["LICENSE"],
        "licenseFiles": [{"file": "licenses/" + n, "sha256": sha256(os.path.join(lic, n))} for _, n in files],
        "clap": clap_version(sdk),
        "oscairnClap": c["OSCAIRN_CLAP_COMMIT"],
    }
    if parts:
        manifest["assets"] = [pack_asset_part(p, dist) for p in parts]
    layouts = pack_layouts(dist)
    if layouts:
        manifest["layouts"] = layouts
    if tag != c["TAG_PREFIX"] + c["PACKAGE_VERSION"]:
        problems.append(f"tag {tag} is not {c['TAG_PREFIX']}{c['PACKAGE_VERSION']}")
    if problems:
        sys.exit("manifest.py: " + "; ".join(problems))
    with open(os.path.join(dist, "oscairn-release.json"), "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)
        f.write("\n")
    print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
