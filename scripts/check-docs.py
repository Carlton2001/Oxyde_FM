#!/usr/bin/env python3
"""Check the documentation rules of docs/STYLE.md: links, anchors, paragraph length."""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIMIT = 400
# The shortcut pages are shown in the application and have their own test.
SKIPPED = "docs/guides/shortcuts"


def pages():
    yield from sorted((ROOT / "docs").rglob("*.md"))
    for name in ("README.md", "AGENTS.md", "PRIVACY.md", "packaging/README.md", "scripts/README.md"):
        yield ROOT / name


def prose(text):
    """Lines outside fenced code blocks, with their numbers."""
    fenced = False
    for number, line in enumerate(text.splitlines(), 1):
        if line.lstrip().startswith(("```", "~~~")):
            fenced = not fenced
        elif not fenced:
            yield number, line


def anchors(path):
    seen = {}
    for _, line in prose(path.read_text(encoding="utf-8")):
        if match := re.match(r"#{1,6} (.*)", line):
            title = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", match[1])
            slug = re.sub(r"[^\w\- ]", "", title.strip().lower()).replace(" ", "-")
            count = seen.get(slug, 0)
            seen[slug] = count + 1
            yield f"{slug}-{count}" if count else slug


def visible(line):
    """A line as read: link targets do not count."""
    return re.sub(r"\]\([^)]*\)", "]", line)


def main():
    errors = []
    for page in pages():
        name = page.relative_to(ROOT).as_posix()
        for number, line in prose(page.read_text(encoding="utf-8")):
            for target in re.findall(r"\]\(([^)\s]+)\)", line):
                if target.startswith(("http:", "https:", "mailto:")):
                    continue
                path, _, anchor = target.partition("#")
                linked = (page.parent / path).resolve() if path else page
                if not linked.exists():
                    errors.append(f"{name}:{number}: missing {target}")
                elif anchor and linked.suffix == ".md" and anchor not in anchors(linked):
                    errors.append(f"{name}:{number}: missing anchor {target}")
            long = len(visible(line)) > LIMIT and not line.startswith("|")
            if long and name.startswith("docs/") and not name.startswith(SKIPPED):
                errors.append(f"{name}:{number}: paragraph of {len(visible(line))} characters")
    print("\n".join(errors) if errors else "Documentation checks passed.")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
