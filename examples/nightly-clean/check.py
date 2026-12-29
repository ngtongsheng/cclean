# /// script
# requires-python = ">=3.12"
# dependencies = []
# ///
"""Looks at the disk: is the build output that the clean step reports as deleted really gone?

For each done item of cargo-target, next-build and node-modules, no file from before the run may
be left in its folder. Links stay and do not count, and neither do the files that the report names
as skipped. Caches are not checked, since programs fill them again at once. A folder that cannot be
read fails the check too, as nothing is known about what is in it.
"""

import json
import os
import stat
import sys

BUILD_FOLDERS = {"cargo-target", "next-build", "node-modules"}
LONG = "\\\\?\\"


def long_path(path):
    """The form in which Windows also finds paths longer than 260 characters."""
    if path.startswith(LONG):
        return os.path.normpath(path)
    path = os.path.abspath(path)
    if path.startswith("\\\\"):
        return LONG + "UNC" + path[1:]
    return LONG + path


def key(path):
    return os.path.normcase(long_path(path))


def is_link(found):
    """A junction is no symlink, so ask for what both are: a reparse point."""
    return bool(found.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT)


def is_old(found, started_ns):
    """A file that was copied keeps its old time of change, so the time of creation counts too."""
    return max(found.st_mtime_ns, found.st_birthtime_ns) < started_ns


def left_over(folder, started_ns, skipped):
    """One file below `folder` that the run should have deleted, or None."""
    try:
        found = os.lstat(folder)
    except FileNotFoundError:
        return None
    # A folder that was made again since holds a new build, which may well have old times.
    if is_link(found) or not stat.S_ISDIR(found.st_mode) or found.st_birthtime_ns >= started_ns:
        return None
    folders = [folder]
    while folders:
        current = folders.pop()
        if key(current) in skipped:
            continue
        try:
            with os.scandir(current) as entries:
                for entry in entries:
                    found = entry.stat(follow_symlinks=False)
                    if is_link(found):
                        continue
                    if stat.S_ISDIR(found.st_mode):
                        folders.append(entry.path)
                    elif (
                        stat.S_ISREG(found.st_mode)
                        and is_old(found, started_ns)
                        and key(entry.path) not in skipped
                    ):
                        return entry.path
        except FileNotFoundError:
            continue
    return None


def check(report):
    started_ns = report["started_at_ms"] * 1_000_000
    skipped = {key(item["path"]) for item in report["items"] if item["result"] == "skipped"}
    for item in report["items"]:
        if item["result"] != "done" or item["target"] not in BUILD_FOLDERS:
            continue
        folder = long_path(item["path"])
        try:
            left = left_over(folder, started_ns, skipped)
        except OSError as error:
            path = str(error.filename or folder).removeprefix(LONG)
            return {"ok": False, "text": f"Could not be looked at, so not known to be deleted: {path}"}
        if left is not None:
            return {"ok": False, "text": f"Reported as deleted, but still there: {left.removeprefix(LONG)}"}
    return {"ok": True}


print(json.dumps(check(json.load(sys.stdin)["steps"]["clean"])))
