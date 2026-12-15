"""Read and compare IPK archives without extracting any files."""
import gzip
import hashlib
import io
import tarfile


def ar_members(blob: bytes) -> list[tuple[str, int, bytes]]:
    """The ar container's members in file order: (name, size, payload)."""
    if blob[:8] != b"!<arch>\n":
        raise SystemExit("not an ar archive — this is not an .ipk")
    out, off = [], 8
    while off + 60 <= len(blob):
        name = blob[off:off + 16].decode("latin-1").rstrip()
        size = int(blob[off + 48:off + 58].decode("latin-1").strip() or 0)
        out.append((name, size, blob[off + 60:off + 60 + size]))
        off += 60 + size + (size % 2)
    return out


def tar_files(gz: bytes) -> list[tuple[tarfile.TarInfo, bytes]]:
    with tarfile.open(fileobj=io.BytesIO(gzip.decompress(gz))) as t:
        return [(m, t.extractfile(m).read()) for m in t.getmembers() if m.isfile()]


def entry_digests(blob: bytes) -> dict:
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as archive:
        return {member.name: {
            "sha256": hashlib.file_digest(archive.extractfile(member), "sha256").hexdigest()
            if member.isfile() else None,
            "metadata": (member.type, member.mode, member.uid, member.gid, member.uname,
                         member.gname, member.mtime, member.linkname, member.pax_headers),
        } for member in archive}


def compare_ipks(reference: bytes, rebuilt: bytes) -> dict:
    """Describe the changed archive members and the files inside differing tarballs."""
    original_members = {name: blob for name, _, blob in ar_members(reference)}
    rebuilt_members = {name: blob for name, _, blob in ar_members(rebuilt)}
    changed_members = sorted(name for name in original_members.keys() | rebuilt_members.keys()
                             if original_members.get(name) != rebuilt_members.get(name))
    changed_entries = {}
    for name in changed_members:
        if name not in {"control.tar.gz", "data.tar.gz"}:
            continue
        old = entry_digests(original_members[name]) if name in original_members else {}
        new = entry_digests(rebuilt_members[name]) if name in rebuilt_members else {}
        changed_entries[name] = {}
        for path in sorted(old.keys() | new.keys()):
            if path not in old:
                changed_entries[name][path] = {"change": "added", "rebuilt_sha256": new[path]["sha256"]}
            elif path not in new:
                changed_entries[name][path] = {"change": "removed", "reference_sha256": old[path]["sha256"]}
            elif old[path] != new[path]:
                changed_entries[name][path] = {
                    "change": "modified",
                    "reference_sha256": old[path]["sha256"],
                    "rebuilt_sha256": new[path]["sha256"],
                    "metadata_changed": old[path]["metadata"] != new[path]["metadata"],
                }
    return {
        "reference_sha256": hashlib.sha256(reference).hexdigest(),
        "rebuilt_sha256": hashlib.sha256(rebuilt).hexdigest(),
        "changed_members": changed_members,
        "changed_entries": changed_entries,
    }
