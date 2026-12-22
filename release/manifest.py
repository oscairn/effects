#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Assembles a release in <dist>:
  release/manifest.py <tag> <dist> <sdk checkout>
      Plugin release (oscairn.plugin-release 1): licenses/ and licenses.tar.gz, deterministic
      layouts.zip (paths relative to Layouts/), optional library part zip (Types/ + Items/org.oscairn.effects.rotary-model/),
      and oscairn-release.json (with RFC 0043's opensStateFrom claims).
  release/manifest.py --model <conf> <tag> <dist>
      Model package release (oscairn.model-release 1, kind: models, RFC 0052): licenses/ and
      licenses.tar.gz, deterministic <LIBRARY_FILE> zip (Items/<type-id>/<item>/model.json), and
      oscairn-release.json.
"""
import hashlib, json, os, re, shlex, shutil, subprocess, sys, tarfile, zipfile

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EPOCH = (1980, 1, 1, 0, 0, 0)
PLATFORMS = {"linux-arm64", "linux-x86_64", "macos-arm64", "macos-x86_64", "windows-x86_64"}
ROTARY_MODEL_FORMAT = "org.oscairn.effects.rotary-model"
ROTARY_MODEL_SUFFIX = ".orotary-model"
ROTARY_MODEL_DOC = "model.json"


def read_conf(path):
    c = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line and not line.startswith("#"):
                k, v = line.split("=", 1)
                c[k] = shlex.split(v)[0] if v else ""
    return c


def conf():
    return read_conf(os.path.join(root, "release", "release.conf"))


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


def validate_type_doc(rel, full, owner):
    with open(full, encoding="utf-8") as f:
        t = json.load(f)
    r = t.get("recognize") if isinstance(t, dict) else None
    if not (
        isinstance(r, dict)
        and t.get("format") == "oscairn.type"
        and t.get("version") == 1
        and t.get("storage") == "managed"
        and t.get("identity") == "id"
        and isinstance(t.get("id"), str)
        and re.fullmatch(r"[a-z0-9-]+(\.[a-z0-9-]+)+", t["id"])
        and len(t["id"]) <= 128
        and t["id"].startswith(owner + ".")
        and isinstance(t.get("folder"), str)
        and t["folder"] == f"Items/{t['id']}"
        and isinstance(r.get("folder"), str)
        and re.fullmatch(r"\.[a-z0-9-]{1,15}", r["folder"])
        and isinstance(r.get("document"), str)
        and re.fullmatch(r"[^./][^/]{0,58}\.json", r["document"])
        and isinstance(r.get("format"), str)
        and 0 < len(r["format"]) <= 128
    ):
        sys.exit(f"manifest.py: {rel} is not a valid managed oscairn.type v1 manifest for {owner}")
    fields = t.get("fields", [])
    if not isinstance(fields, list) or len(fields) >= 32:
        sys.exit(f"manifest.py: {rel} has invalid fields list")
    for field in fields:
        if not (
            isinstance(field, dict)
            and isinstance(field.get("id"), str)
            and re.fullmatch(r"[a-z0-9-]{1,32}", field["id"])
            and isinstance(field.get("name"), str)
            and 0 < len(field["name"]) <= 64
        ):
            sys.exit(f"manifest.py: {rel} has invalid field entry {field!r}")
    return {
        "id": t["id"],
        "folder": t["folder"],
        "suffix": r["folder"],
        "document": r["document"],
        "format": r["format"],
    }


def load_types(owner):
    types_dir = os.path.join(root, "Types", owner)
    if not os.path.isdir(types_dir):
        sys.exit(f"manifest.py: {types_dir} not found")
    found = []
    for rel, full in walk_regular_files(types_dir, root):
        if rel.endswith(".json"):
            found.append((rel, full, validate_type_doc(rel, full, owner)))
    if not found:
        sys.exit(f"manifest.py: no type manifests found under {types_dir}")
    return found


def validate_model_doc(rel, full, expected_format):
    with open(full, encoding="utf-8") as f:
        data = json.load(f)
    info = data.get("info") if isinstance(data, dict) else None
    if not isinstance(data, dict) or data.get("format") != expected_format or data.get("version") != 1:
        sys.exit(f"manifest.py: {rel} is not a version 1 {expected_format} item")
    if not (isinstance(info, dict) and isinstance(info.get("id"), str) and info["id"] and isinstance(info.get("name"), str) and info["name"]):
        sys.exit(f"manifest.py: {rel} missing info.id or info.name")


def pack_example_library(c, dist):
    """Zip Types/org.oscairn.effects/ and Models/ (as Items/org.oscairn.effects.rotary-model/) into an RFC 0050/0052 library part zip."""
    lib_id = c.get("EXAMPLE_LIBRARY_ID", "").strip()
    if not lib_id:
        return None
    version = c["EXAMPLE_LIBRARY_VERSION"]
    name = c["EXAMPLE_LIBRARY_NAME"]
    entries = []
    for rel, full, _ in load_types(c["PACKAGE_ID"]):
        entries.append((rel, full))
    models_dir = os.path.join(root, "Models")
    if os.path.isdir(models_dir):
        for rel, full in walk_regular_files(models_dir, models_dir):
            arcname = f"Items/{ROTARY_MODEL_FORMAT}/{rel}"
            if rel.endswith("/" + ROTARY_MODEL_DOC):
                validate_model_doc(arcname, full, ROTARY_MODEL_FORMAT)
            entries.append((arcname, full))
    if not entries:
        sys.exit("manifest.py: example library part has no files")
    filename = f"{lib_id}-{version}.zip"
    out = os.path.join(dist, filename)
    write_deterministic_zip(out, entries)
    return {"id": lib_id, "version": version, "name": name, "file": filename, "sha256": sha256(out), "size": os.path.getsize(out)}


def pack_model_library(c, dist):
    """Zip c['SOURCE_DIR'] deterministically as <dist>/<LIBRARY_FILE>, routing each item folder into its
    declared type's <folder>/ directory (Types/<MODELS_FOR_ID>/*.json)."""
    src_dir = os.path.join(root, c["SOURCE_DIR"])
    if not os.path.isdir(src_dir):
        sys.exit(f"manifest.py: model source directory {src_dir} not found")
    types = [t for _, _, t in load_types(c["MODELS_FOR_ID"])]
    entries = []
    seen_folders = {}
    for rel, full in walk_regular_files(src_dir, src_dir):
        parts = rel.split("/")
        if len(parts) < 2:
            sys.exit(f"manifest.py: {rel} is not inside a <name><suffix>/ item folder")
        matched = next((t for t in types if parts[0].endswith(t["suffix"]) and len(parts[0]) > len(t["suffix"])), None)
        if matched is None:
            sys.exit(f"manifest.py: {rel} does not match any declared type suffix under Types/{c['MODELS_FOR_ID']}/")
        seen_folders[(matched["folder"], parts[0])] = matched
        arcname = f"{matched['folder']}/{rel}"
        if parts[1] == matched["document"] and len(parts) == 2:
            validate_model_doc(arcname, full, matched["format"])
        entries.append((arcname, full))
    if not entries:
        sys.exit(f"manifest.py: no files found under {src_dir}")
    for (type_folder, folder), matched in sorted(seen_folders.items()):
        doc = matched["document"]
        if not any(arc == f"{type_folder}/{folder}/{doc}" for arc, _ in entries):
            sys.exit(f"manifest.py: {folder} has no {doc}")
    out = os.path.join(dist, c["LIBRARY_FILE"])
    write_deterministic_zip(out, entries)
    return {"file": c["LIBRARY_FILE"], "sha256": sha256(out), "size": os.path.getsize(out)}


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


def write_licenses(dist, files):
    lic = os.path.join(dist, "licenses")
    os.makedirs(lic, exist_ok=True)
    for src, name in files:
        shutil.copy(src, os.path.join(lic, name))
    with tarfile.open(os.path.join(dist, "licenses.tar.gz"), "w:gz") as t:
        t.add(lic, arcname="licenses")
    return [{"file": "licenses/" + n, "sha256": sha256(os.path.join(lic, n))} for _, n in files]


def main_model(conf_path, tag, dist):
    c = read_conf(conf_path)
    m = re.fullmatch(re.escape(c["TAG_PREFIX"]) + r"v([0-9]+\.[0-9]+\.[0-9]+)", tag)
    if not m:
        sys.exit(f"manifest.py: tag {tag!r} is not {c['TAG_PREFIX']}vX.Y.Z")
    version = m.group(1)
    os.makedirs(dist, exist_ok=True)
    files = [(os.path.join(root, p), n) for p, n in (x.split("=", 1) for x in c["LICENSE_FILES"].split())]
    license_files = write_licenses(dist, files)
    library = pack_model_library(c, dist)
    revision = subprocess.run(["git", "-C", root, "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    models_for = {"id": c["MODELS_FOR_ID"]}
    if c.get("MODELS_FOR_VERSION"):
        models_for["version"] = c["MODELS_FOR_VERSION"]
    manifest = {
        "format": "oscairn.model-release",
        "version": 1,
        "kind": "models",
        "package": {
            "id": c["PACKAGE_ID"],
            "version": version,
            "name": c["PACKAGE_NAME"],
            "summary": c["PACKAGE_SUMMARY"],
        },
        "tags": c.get("TAGS", "").split(),
        "modelsFor": models_for,
        "library": library,
        "source": {"url": c["SOURCE_URL"], "revision": revision, "tag": tag},
        "license": c["LICENSE"],
        "licenseFiles": license_files,
    }
    out = os.path.join(dist, "oscairn-release.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)
        f.write("\n")
    print(json.dumps(manifest, indent=2))


def main_plugin(tag, dist, sdk):
    c = conf()
    files = [(os.path.join(root, p), n) for p, n in (x.split("=") for x in c["LICENSE_FILES"].split())]
    files += [(os.path.join(sdk, p), n) for p, n in (x.split("=") for x in c["SDK_LICENSE_FILES"].split())]
    license_files = write_licenses(dist, files)
    claims = dict(p.split("=", 1) for p in c.get("OPENS_STATE_FROM", "").split())
    sound_changes = {}
    for entry in (x.strip() for x in c.get("SOUND_CHANGES", "").split(";") if x.strip()):
        pid, note = entry.split("=", 1)
        sound_changes[pid.strip()] = note.strip()
    rows = plugins()
    for p in rows:
        if p["id"] in claims:
            p["opensStateFrom"] = claims.pop(p["id"])
        if p["id"] in sound_changes:
            p["soundChanges"] = sound_changes.pop(p["id"])
    problems = [f"OPENS_STATE_FROM names {sorted(claims)}, not plugins of this package"] if claims else []
    if sound_changes:
        problems.append(f"SOUND_CHANGES names {sorted(sound_changes)}, not plugins of this package")
    for p in rows:
        if "opensStateFrom" in p and dotted(p["opensStateFrom"]) > dotted(p["version"]):
            problems.append(f"{p['id']}: opensStateFrom {p['opensStateFrom']} is newer than its version {p['version']}")
        if "soundChanges" in p and "opensStateFrom" not in p:
            problems.append(f"{p['id']}: soundChanges set without opensStateFrom")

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
        "licenseFiles": license_files,
        "clap": clap_version(sdk),
        "oscairnClap": c["OSCAIRN_CLAP_COMMIT"],
    }
    example = pack_example_library(c, dist)
    if example:
        manifest["examples"] = [example]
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
    args = sys.argv[1:]
    if len(args) == 4 and args[0] == "--model":
        main_model(args[1], args[2], args[3])
    elif len(args) == 3:
        main_plugin(args[0], args[1], args[2])
    else:
        sys.exit(__doc__)
