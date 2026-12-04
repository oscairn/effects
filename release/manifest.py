#!/usr/bin/env python3
"""Assembles a release in <dist> (which holds oscairn-effects-<platform>.clap files): licenses/ and licenses.tar.gz,
and oscairn-release.json (format oscairn.plugin-release 1, with RFC 0043's opensStateFrom claims), then checks the
claims. Usage: release/manifest.py <tag> <dist> <sdk checkout>, the checkout being oscairn/oscairn at the commit
Cargo.toml pins (cargo's git checkout, or a clone)."""
import hashlib, json, os, re, shlex, shutil, subprocess, sys, tarfile

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def conf():
    c = {}
    for line in open(os.path.join(root, "release", "release.conf")):
        line = line.strip()
        if line and not line.startswith("#"):
            k, v = line.split("=", 1)
            c[k] = shlex.split(v)[0] if v else ""
    return c


def sha256(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


def dotted(v):
    return tuple(int(x) for x in v.split("."))


def plugins():
    """Each plugin's descriptor (id, name, version) in plugin/src, in the order entry! lists them."""
    found = {}
    for name in sorted(os.listdir(os.path.join(root, "plugin", "src"))):
        src = open(os.path.join(root, "plugin", "src", name)).read()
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
    for p in rows:
        if p["id"] in claims:
            p["opensStateFrom"] = claims.pop(p["id"])
    problems = [f"OPENS_STATE_FROM names {sorted(claims)}, not plugins of this package"] if claims else []
    for p in rows:
        if "opensStateFrom" in p and dotted(p["opensStateFrom"]) > dotted(p["version"]):
            problems.append(f"{p['id']}: opensStateFrom {p['opensStateFrom']} is newer than its version {p['version']}")
    builds = []
    for f in sorted(os.listdir(dist)):
        m = re.fullmatch(re.escape(c["NAME"]) + r"-(.+)\.clap", f)
        if m:
            path = os.path.join(dist, f)
            builds.append({"platform": m.group(1), "file": f, "sha256": sha256(path), "size": os.path.getsize(path)})
    if not builds:
        problems.append("no builds in " + dist)
    revision = subprocess.run(["git", "-C", root, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    manifest = {
        "format": "oscairn.plugin-release",
        "version": 1,
        "package": {"id": c["PACKAGE_ID"], "version": c["PACKAGE_VERSION"], "name": c["PACKAGE_NAME"], "summary": c["PACKAGE_SUMMARY"]},
        "plugins": rows,
        "builds": builds,
        "source": {"url": c["SOURCE_URL"], "revision": revision, "tag": tag},
        "license": c["LICENSE"],
        "licenseFiles": [{"file": "licenses/" + n, "sha256": sha256(os.path.join(lic, n))} for _, n in files],
        "dependencies": {"assets": []},
    }
    if tag != c["TAG_PREFIX"] + c["PACKAGE_VERSION"]:
        problems.append(f"tag {tag} is not {c['TAG_PREFIX']}{c['PACKAGE_VERSION']}")
    if problems:
        sys.exit("manifest.py: " + "; ".join(problems))
    json.dump(manifest, open(os.path.join(dist, "oscairn-release.json"), "w"), indent=1)
    print(json.dumps(manifest, indent=1))


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
