# /// script
# requires-python = ">=3.12"
# dependencies = []
# ///
"""Says what the clean step freed, or ends the run quietly when it freed nothing."""

import json
import sys


def human_bytes(count):
    """The units as cclean shows them."""
    if count < 1024:
        return f"{count} B"
    value = count / 1024
    for unit in ("KB", "MB", "GB"):
        if value < 1024:
            return f"{value:.1f} {unit}"
        value /= 1024
    return f"{value:.1f} TB"


def stayed(skipped):
    if skipped == 0:
        return ""
    if skipped == 1:
        return " 1 file or folder stayed because it was in use or had changed."
    return f" {skipped} files or folders stayed because they were in use or had changed."


report = json.load(sys.stdin)["steps"]["clean"]
freed = report["freed_bytes"]
skipped = sum(item["result"] == "skipped" for item in report["items"])
if freed == 0:
    print(json.dumps({"stop": "Nothing to clean." + stayed(skipped)}))
else:
    print(json.dumps({"text": f"Freed {human_bytes(freed)}." + stayed(skipped)}))
